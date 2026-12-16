//! Alias collection, cycle detection and function signature registration.

use std::collections::BTreeMap;

use navascript_ast::{Block, FunctionDecl, Ident, ItemKind, Stmt, StmtKind, TypeField};
use navascript_symbol::{Symbol, SymbolKind, Type};

use super::checker::Checker;
use super::types::{
    Subst, async_return_type, is_assignable, is_tagged_union, resolve_named_type,
    union_layout_error,
};

impl<'a> Checker<'a> {
    pub(super) fn collect_aliases(&mut self) {
        for item in &self.program.items {
            match item.kind.unwrap_export() {
                ItemKind::TypeAlias(alias) => {
                    let ty = self.resolve(&alias.ty, &Subst::new(), alias.span);
                    self.aliases.insert(alias.name.name.clone(), ty);
                }
                ItemKind::Interface(interface) => {
                    let subst = self.type_param_subst(&interface.type_params);
                    self.generic_params.insert(
                        interface.name.name.clone(),
                        interface
                            .type_params
                            .iter()
                            .map(|param| param.name.clone())
                            .collect(),
                    );
                    let fields = self.resolve_fields(&interface.fields, &subst);
                    self.aliases
                        .insert(interface.name.name.clone(), Type::Object(fields));
                }
                _ => {}
            }
        }
    }

    pub(super) fn check_alias_cycles(&mut self) {
        for item in &self.program.items {
            if let ItemKind::TypeAlias(alias) = item.kind.unwrap_export() {
                let resolved =
                    resolve_named_type(&Type::Named(alias.name.name.clone()), &self.aliases);
                if resolved == Type::Error {
                    self.error(
                        format!("circular type alias '{}'", alias.name.name),
                        alias.span,
                    );
                }
            }
        }
    }

    pub(super) fn resolve_fields(
        &mut self,
        fields: &[TypeField],
        subst: &Subst,
    ) -> BTreeMap<String, Type> {
        let mut resolved = BTreeMap::new();
        for field in fields {
            resolved.insert(
                field.name.clone(),
                self.resolve(&field.ty, subst, field.span),
            );
        }
        resolved
    }

    pub(super) fn collect_declarations(&mut self) {
        for item in &self.program.items {
            match item.kind.unwrap_export() {
                ItemKind::Variable(decl) => {
                    let ty = decl
                        .ty
                        .as_ref()
                        .map(|annotation| {
                            self.resolve(&annotation.expr, &Subst::new(), decl.name.span)
                        })
                        .unwrap_or(Type::Unknown);
                    self.declare(&decl.name, ty, SymbolKind::Variable);
                }
                ItemKind::Function(decl) => {
                    if decl.body.is_none() {
                        self.declare_overload_signature(decl);
                    } else {
                        self.declare_function(decl);
                    }
                }
                _ => {}
            }
        }
        self.validate_overloads();
    }

    /// Register one overload signature (`function f(x: string): void;`). The
    /// implementation remains the symbol-table entry under the same name;
    /// calls resolve against these signatures first (see `infer_call`).
    fn declare_overload_signature(&mut self, decl: &FunctionDecl) {
        if !decl.type_params.is_empty() {
            self.error(
                "overload signatures cannot declare type parameters".to_owned(),
                decl.name.span,
            );
        }
        let subst = self.type_param_subst(&decl.type_params);
        let params: Vec<Type> = decl
            .params
            .iter()
            .map(|param| {
                param
                    .ty
                    .as_ref()
                    .map(|annotation| self.resolve(&annotation.expr, &subst, param.span))
                    .unwrap_or(Type::Unknown)
            })
            .collect();
        let ret = decl
            .return_ty
            .as_ref()
            .map(|annotation| self.resolve(&annotation.expr, &subst, decl.name.span))
            .unwrap_or(Type::Unknown);
        let ret = async_return_type(ret, decl.is_async);
        for ty in &params {
            if let Some(message) = union_layout_error(ty, &self.aliases) {
                self.error(message, decl.name.span);
            }
        }
        if let Some(message) = union_layout_error(&ret, &self.aliases) {
            self.error(message, decl.name.span);
        }
        self.overloads
            .entry(decl.name.name.clone())
            .or_default()
            .push((
                Type::Function {
                    params,
                    ret: Box::new(ret),
                },
                decl.name.span,
            ));
    }

    /// Every overload set needs an implementation whose signature accepts
    /// each overload's parameters and returns a compatible type.
    fn validate_overloads(&mut self) {
        let names: Vec<String> = self.overloads.keys().cloned().collect();
        for name in names {
            let signatures = self.overloads.get(&name).cloned().unwrap_or_default();
            let Some(impl_ty) = self.symbols.lookup(&name).map(|symbol| symbol.ty.clone()) else {
                for (_, span) in &signatures {
                    self.error(
                        format!("overload signatures of '{name}' require an implementation"),
                        *span,
                    );
                }
                continue;
            };
            let Type::Function {
                params: impl_params,
                ret: impl_ret,
            } = &impl_ty
            else {
                continue;
            };
            for (signature, span) in &signatures {
                let Type::Function { params, ret } = signature else {
                    continue;
                };
                if params.len() != impl_params.len() {
                    self.error(
                        format!(
                            "implementation of '{name}' must have {} parameter(s) to match its overloads",
                            params.len()
                        ),
                        *span,
                    );
                    continue;
                }
                for (expected, actual) in impl_params.iter().zip(params) {
                    // A tagged (any/union) implementation parameter accepts
                    // every overload parameter: call sites box into it.
                    let boxed_ok =
                        matches!(expected, Type::Any) || is_tagged_union(expected, &self.aliases);
                    if !boxed_ok && !is_assignable(expected, actual, &self.aliases) {
                        self.error(
                            format!(
                                "implementation of '{name}' cannot accept parameter of type '{}'",
                                actual.display()
                            ),
                            *span,
                        );
                    }
                }
                if !is_assignable(impl_ret, ret, &self.aliases) {
                    self.error(
                        format!(
                            "implementation of '{name}' returns '{}', incompatible with overload return '{}'",
                            impl_ret.display(),
                            ret.display()
                        ),
                        *span,
                    );
                }
            }
        }
    }

    pub(super) fn declare(&mut self, name: &Ident, ty: Type, kind: SymbolKind) {
        if name.name.starts_with(navascript_ast::RESERVED_NAME_PREFIX) || name.name.contains("__") {
            self.error(
                format!("'{}' uses a compiler-reserved name", name.name),
                name.span,
            );
            return;
        }
        if self
            .symbols
            .insert(Symbol {
                name: name.name.clone(),
                kind,
                ty,
                span: name.span,
            })
            .is_some()
        {
            self.error(format!("duplicate declaration '{}'", name.name), name.span);
        }
    }

    pub(super) fn declare_function(&mut self, decl: &FunctionDecl) {
        let subst = self.type_param_subst(&decl.type_params);
        self.generic_params.insert(
            decl.name.name.clone(),
            decl.type_params
                .iter()
                .map(|param| param.name.clone())
                .collect(),
        );
        let params: Vec<Type> = decl
            .params
            .iter()
            .map(|param| {
                param
                    .ty
                    .as_ref()
                    .map(|annotation| self.resolve(&annotation.expr, &subst, param.span))
                    .unwrap_or(Type::Unknown)
            })
            .collect();
        let placeholder = Type::Function {
            params: params.clone(),
            ret: Box::new(Type::Unknown),
        };
        self.declare(&decl.name, placeholder, SymbolKind::Function);

        // Return types are inferred later, in `check_function`, when parameters
        // and every top-level function are in scope. Registering every
        // signature first also lets later declarations call earlier ones.
        let ret = decl
            .return_ty
            .as_ref()
            .map(|annotation| self.resolve(&annotation.expr, &subst, decl.name.span))
            .unwrap_or(Type::Unknown);
        let ret = async_return_type(ret, decl.is_async);
        for ty in &params {
            if let Some(message) = union_layout_error(ty, &self.aliases) {
                self.error(message, decl.name.span);
            }
        }
        if let Some(message) = union_layout_error(&ret, &self.aliases) {
            self.error(message, decl.name.span);
        }
        self.symbols.insert(Symbol {
            name: decl.name.name.clone(),
            kind: SymbolKind::Function,
            ty: Type::Function {
                params,
                ret: Box::new(ret),
            },
            span: decl.name.span,
        });
    }

    pub(super) fn infer_return_type(&mut self, body: &Block) -> Type {
        let mut found: Option<Type> = None;
        self.collect_returns(&body.statements, &mut found);
        found.unwrap_or(Type::Void)
    }

    pub(super) fn collect_returns(&mut self, statements: &[Stmt], found: &mut Option<Type>) {
        for statement in statements {
            match &statement.kind {
                StmtKind::Return(Some(expr)) => {
                    let ty = self.infer_expr(expr);
                    match found {
                        None => *found = Some(ty),
                        Some(existing) if *existing != ty => *found = Some(Type::Error),
                        _ => {}
                    }
                }
                StmtKind::If(if_stmt) => {
                    self.collect_returns(&if_stmt.then_branch.statements, found);
                    if let Some(navascript_ast::ElseBranch::Block(block)) = &if_stmt.else_branch {
                        self.collect_returns(&block.statements, found);
                    }
                }
                StmtKind::While(stmt) | StmtKind::DoWhile(stmt) => {
                    self.collect_returns(&stmt.body.statements, found)
                }
                StmtKind::For(stmt) => self.collect_returns(&stmt.body.statements, found),
                StmtKind::ForOf(stmt) => self.collect_returns(&stmt.body.statements, found),
                StmtKind::Switch(stmt) => {
                    for case in &stmt.cases {
                        self.collect_returns(&case.body, found);
                    }
                }
                StmtKind::Block(block) => self.collect_returns(&block.statements, found),
                _ => {}
            }
        }
    }
}
