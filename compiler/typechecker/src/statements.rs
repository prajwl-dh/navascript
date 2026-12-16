//! Declaration checking, blocks and control-flow statements.

use navascript_ast::{
    Block, ForOfStmt, ForStmt, FunctionDecl, IfStmt, Stmt, StmtKind, SwitchStmt, VariableDecl,
    WhileStmt,
};
use navascript_symbol::{Symbol, SymbolKind, Type};

use super::checker::Checker;
use super::types::{
    Subst, async_return_type, awaited_return_type, is_assignable, resolve_named_type,
    union_layout_error,
};

use super::exceptions::ExceptionContext;

impl<'a> Checker<'a> {
    pub(super) fn check_variable(&mut self, decl: &VariableDecl, top_level: bool) {
        let declared = decl
            .ty
            .as_ref()
            .map(|annotation| self.resolve(&annotation.expr, &Subst::new(), decl.name.span));
        let inferred = decl.init.as_ref().map(|expr| self.infer_expr(expr));

        if let (Some(expected), Some(actual)) = (&declared, &inferred) {
            if !is_assignable(expected, actual, &self.aliases) {
                self.error(
                    format!(
                        "cannot assign '{}' to '{}'",
                        actual.display(),
                        expected.display()
                    ),
                    decl.init.as_ref().expect("actual exists").span,
                );
            }
        }

        if let Some(expected) = &declared {
            if let Some(message) = union_layout_error(expected, &self.aliases) {
                self.error(message, decl.name.span);
            }
        }
        let has_declared = declared.is_some();
        let final_ty = match (declared, inferred) {
            (Some(expected), _) => expected,
            (None, Some(actual)) => actual,
            (None, None) => Type::Unknown,
        };
        self.types.insert(decl.name.span, final_ty.clone());
        if let Some(init) = &decl.init {
            if has_declared {
                // Keep the initializer's stored type consistent with the
                // declared type so IR allocates the full object layout.
                self.types.insert(init.span, final_ty.clone());
            }
        }
        // Top-level declarations were inserted in the collection pass, where
        // duplicates were already reported. Locals are inserted here, so a
        // duplicate in the same scope is reported now.
        let previous = self.symbols.insert(Symbol {
            name: decl.name.name.clone(),
            kind: SymbolKind::Variable,
            ty: final_ty,
            span: decl.name.span,
        });
        if !top_level && previous.is_some() {
            self.error(
                format!("duplicate declaration '{}'", decl.name.name),
                decl.name.span,
            );
        }
    }

    pub(super) fn check_function(&mut self, decl: &FunctionDecl) {
        let Some(body) = &decl.body else {
            return; // overload signature: registered in collect_declarations
        };
        self.symbols.enter_scope();
        let outer_exceptions: ExceptionContext = self.suspend_exception_context();
        let outer_async = self.current_function_async.replace(decl.is_async);
        let subst = self.type_param_subst(&decl.type_params);
        for param in &decl.type_params {
            self.symbols.insert(Symbol {
                name: param.name.clone(),
                kind: SymbolKind::Parameter,
                ty: Type::TypeParam(param.name.clone()),
                span: param.span,
            });
        }
        for param in &decl.params {
            let ty = param
                .ty
                .as_ref()
                .map(|annotation| self.resolve(&annotation.expr, &subst, param.span))
                .unwrap_or(Type::Unknown);
            self.symbols.insert(Symbol {
                name: param.name.name.clone(),
                kind: SymbolKind::Parameter,
                ty,
                span: param.name.span,
            });
        }
        let declared_ret = decl
            .return_ty
            .as_ref()
            .map(|annotation| self.resolve(&annotation.expr, &subst, decl.name.span))
            .unwrap_or_else(|| self.infer_return_type(body));
        let expected_ret = awaited_return_type(&declared_ret, decl.is_async);

        self.check_block(body, Some(&expected_ret));
        self.restore_exception_context(outer_exceptions);
        self.current_function_async = outer_async;
        self.symbols.leave_scope();

        // Refresh the *global* signature so later functions and IR lowering
        // see the inferred return type, not the placeholder from pass one.
        // This must happen after leaving the parameter scope.
        if let Some(Type::Function { params, .. }) = self
            .symbols
            .lookup(&decl.name.name)
            .map(|symbol| symbol.ty.clone())
        {
            self.symbols.insert(Symbol {
                name: decl.name.name.clone(),
                kind: SymbolKind::Function,
                ty: Type::Function {
                    params,
                    ret: Box::new(async_return_type(declared_ret, decl.is_async)),
                },
                span: decl.name.span,
            });
        }
    }

    pub(super) fn check_block(&mut self, block: &Block, expected_ret: Option<&Type>) {
        self.symbols.enter_scope();
        for statement in &block.statements {
            self.check_stmt(statement, expected_ret);
        }
        self.symbols.leave_scope();
    }

    pub(super) fn check_stmt(&mut self, statement: &Stmt, expected_ret: Option<&Type>) {
        match &statement.kind {
            StmtKind::Return(value) => {
                self.reject_abrupt("return", statement.span);
                let actual = value
                    .as_ref()
                    .map(|expr| self.infer_expr(expr))
                    .unwrap_or(Type::Void);
                if let Some(expected) = expected_ret {
                    if !is_assignable(expected, &actual, &self.aliases) {
                        self.error(
                            format!(
                                "return type '{}' is not assignable to '{}'",
                                actual.display(),
                                expected.display()
                            ),
                            statement.span,
                        );
                    }
                }
            }
            StmtKind::Variable(decl) => self.check_variable(decl, false),
            StmtKind::If(if_stmt) => self.check_if(if_stmt, expected_ret),
            StmtKind::While(stmt) => self.check_while(stmt, expected_ret),
            StmtKind::DoWhile(stmt) => self.check_while(stmt, expected_ret),
            StmtKind::For(stmt) => self.check_for(stmt, expected_ret),
            StmtKind::ForOf(stmt) => self.check_for_of(stmt, expected_ret),
            StmtKind::Throw(expr) => self.check_throw(expr, statement.span),
            StmtKind::Try(try_stmt) => self.check_try(try_stmt),
            StmtKind::Switch(stmt) => self.check_switch(stmt, expected_ret),
            StmtKind::Break | StmtKind::Continue => {
                let word = if matches!(statement.kind, StmtKind::Break) {
                    "break"
                } else {
                    "continue"
                };
                self.reject_abrupt(word, statement.span);
                let valid = if word == "break" {
                    self.loop_depth > 0 || self.switch_depth > 0
                } else {
                    self.loop_depth > 0
                };
                if !valid {
                    self.error(
                        format!(
                            "{word} outside {}",
                            if word == "break" {
                                "a loop or switch"
                            } else {
                                "a loop"
                            }
                        ),
                        statement.span,
                    );
                }
            }
            StmtKind::Block(block) => self.check_block(block, expected_ret),
            StmtKind::Expr(expr) => {
                self.infer_expr(expr);
            }
            StmtKind::Empty => {}
        }
    }

    /// Check a `switch`: case tests must be comparable with the discriminant
    /// (strict equality), and all clause bodies share one lexical scope as
    /// in JavaScript. Equality narrowing of the discriminant inside a
    /// matched clause is not performed (documented limitation).
    pub(super) fn check_switch(&mut self, stmt: &SwitchStmt, expected_ret: Option<&Type>) {
        let disc_ty = resolve_named_type(&self.infer_expr(&stmt.discriminant), &self.aliases);
        self.symbols.enter_scope();
        self.switch_depth += 1;
        for case in &stmt.cases {
            if let Some(test) = &case.test {
                let test_ty = resolve_named_type(&self.infer_expr(test), &self.aliases);
                let comparable = matches!(disc_ty, Type::Error | Type::Unknown)
                    || matches!(test_ty, Type::Error | Type::Unknown)
                    || matches!(disc_ty, Type::Null | Type::Undefined)
                    || matches!(test_ty, Type::Null | Type::Undefined)
                    || is_assignable(&disc_ty, &test_ty, &self.aliases)
                    || is_assignable(&test_ty, &disc_ty, &self.aliases);
                if !comparable {
                    self.error(
                        format!(
                            "case type '{}' does not match switch type '{}'",
                            test_ty.display(),
                            disc_ty.display()
                        ),
                        test.span,
                    );
                }
            }
            for statement in &case.body {
                self.check_stmt(statement, expected_ret);
            }
        }
        self.switch_depth -= 1;
        self.symbols.leave_scope();
    }

    pub(super) fn check_if(&mut self, if_stmt: &IfStmt, expected_ret: Option<&Type>) {
        self.infer_expr(&if_stmt.condition);
        let narrowing = self.narrow_binding(&if_stmt.condition);
        if let Some(narrowing) = &narrowing {
            self.enter_narrowed(&narrowing.name, &narrowing.then_ty);
        }
        self.check_block(&if_stmt.then_branch, expected_ret);
        if narrowing.is_some() {
            self.leave_narrowed();
        }
        match &if_stmt.else_branch {
            Some(navascript_ast::ElseBranch::If(nested)) => {
                if let Some(narrowing) = &narrowing {
                    self.enter_narrowed(&narrowing.name, &narrowing.else_ty);
                }
                self.check_if(nested, expected_ret);
                if narrowing.is_some() {
                    self.leave_narrowed();
                }
            }
            Some(navascript_ast::ElseBranch::Block(block)) => {
                if let Some(narrowing) = &narrowing {
                    self.enter_narrowed(&narrowing.name, &narrowing.else_ty);
                }
                self.check_block(block, expected_ret);
                if narrowing.is_some() {
                    self.leave_narrowed();
                }
            }
            None => {}
        }
    }

    pub(super) fn check_while(&mut self, stmt: &WhileStmt, expected_ret: Option<&Type>) {
        self.infer_expr(&stmt.condition);
        let narrowing = self.narrow_binding(&stmt.condition);
        if let Some(narrowing) = &narrowing {
            self.enter_narrowed(&narrowing.name, &narrowing.then_ty);
        }
        self.loop_depth += 1;
        self.check_block(&stmt.body, expected_ret);
        self.loop_depth -= 1;
        if narrowing.is_some() {
            self.leave_narrowed();
        }
    }

    pub(super) fn check_for(&mut self, stmt: &ForStmt, expected_ret: Option<&Type>) {
        self.symbols.enter_scope();
        if let Some(init) = &stmt.init {
            self.check_stmt(init, expected_ret);
        }
        if let Some(condition) = &stmt.condition {
            self.infer_expr(condition);
        }
        if let Some(update) = &stmt.update {
            self.infer_expr(update);
        }
        self.loop_depth += 1;
        self.check_block(&stmt.body, expected_ret);
        self.loop_depth -= 1;
        self.symbols.leave_scope();
    }

    pub(super) fn check_for_of(&mut self, stmt: &ForOfStmt, expected_ret: Option<&Type>) {
        self.symbols.enter_scope();
        let iterable_ty = resolve_named_type(&self.infer_expr(&stmt.iterable), &self.aliases);
        let element_ty = match iterable_ty {
            Type::Array(inner) => *inner,
            Type::String => Type::String,
            Type::Error | Type::Unknown => Type::Unknown,
            other => {
                self.error(
                    format!(
                        "for-of requires an array or string, found '{}'",
                        other.display()
                    ),
                    stmt.iterable.span,
                );
                Type::Error
            }
        };
        if stmt.decl {
            self.symbols.insert(Symbol {
                name: stmt.binding.name.clone(),
                kind: SymbolKind::Variable,
                ty: element_ty,
                span: stmt.binding.span,
            });
        } else {
            match self
                .symbols
                .lookup(&stmt.binding.name)
                .map(|symbol| symbol.ty.clone())
            {
                Some(expected) => self.check_assignment(&expected, &element_ty, stmt.binding.span),
                None => self.error(
                    format!("unknown identifier '{}'", stmt.binding.name),
                    stmt.binding.span,
                ),
            }
        }
        self.loop_depth += 1;
        self.check_block(&stmt.body, expected_ret);
        self.loop_depth -= 1;
        self.symbols.leave_scope();
    }
}
