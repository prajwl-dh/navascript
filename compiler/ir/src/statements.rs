//! Statement and control-flow lowering into basic blocks.

use navascript_ast::{Block, Expr, ExprKind, Stmt, StmtKind, SwitchStmt};

use super::builder::FunctionBuilder;
use super::ir::{BlockId, Instruction, IrType, Terminator, Value};
use super::lower::{Lowerer, ir_type, ir_type_from_symbol};

impl FunctionBuilder {
    pub(super) fn lower_block(
        &mut self,
        block: &Block,
        lowerer: &mut Lowerer,
        start: BlockId,
    ) -> Option<BlockId> {
        self.enter_scope();
        let mut current = Some(start);
        for statement in &block.statements {
            let Some(block_id) = current else {
                break;
            };
            current = self.lower_stmt(statement, lowerer, block_id);
        }
        self.leave_scope();
        current
    }

    pub(super) fn lower_stmt(
        &mut self,
        statement: &Stmt,
        lowerer: &mut Lowerer,
        current: BlockId,
    ) -> Option<BlockId> {
        self.current = Some(current);
        match &statement.kind {
            StmtKind::Return(value) => {
                let value = value.as_ref().map(|expr| {
                    let inner = self.lower_expr(expr, lowerer);
                    match self.async_return.clone() {
                        None => inner,
                        Some(inner_ty) => self.wrap_in_promise(inner, inner_ty),
                    }
                });
                // Expression lowering may have created new blocks (e.g. a
                // ternary), so the return belongs to the current block.
                let end = self.current.unwrap_or(current);
                self.set_terminator(end, Terminator::Return(value));
                None
            }
            StmtKind::Variable(decl) => {
                self.lower_variable(decl, lowerer);
                Some(self.current.unwrap_or(current))
            }
            StmtKind::Expr(expr) => {
                self.lower_expr(expr, lowerer);
                Some(self.current.unwrap_or(current))
            }
            StmtKind::If(if_stmt) => self.lower_if(if_stmt, lowerer, current),
            StmtKind::While(stmt) => self.lower_while(stmt, lowerer, current),
            StmtKind::DoWhile(stmt) => self.lower_do_while(stmt, lowerer, current),
            StmtKind::For(stmt) => self.lower_for(stmt, lowerer, current),
            StmtKind::ForOf(stmt) => self.lower_for_of(stmt, lowerer, current),
            StmtKind::Break | StmtKind::Continue => {
                self.lower_break_or_continue(statement, lowerer, current)
            }
            StmtKind::Switch(stmt) => self.lower_switch(stmt, lowerer, current),
            StmtKind::Throw(expr) => self.lower_throw(expr, statement.span, lowerer),
            StmtKind::Try(try_stmt) => self.lower_try(try_stmt, lowerer, current),
            StmtKind::Block(block) => self.lower_block(block, lowerer, current),
            StmtKind::Empty => Some(current),
        }
    }

    /// Lower a `switch`: evaluate the discriminant once, dispatch through a
    /// chain of strict-equality checks (case expressions evaluate in source
    /// order until one matches), then run clause bodies with fallthrough in
    /// one shared scope. `break` targets the switch end via the loop stack.
    pub(super) fn lower_switch(
        &mut self,
        stmt: &SwitchStmt,
        lowerer: &mut Lowerer,
        current: BlockId,
    ) -> Option<BlockId> {
        let disc_ty = lowerer.expr_ty(&stmt.discriminant);
        let disc = self.lower_expr(&stmt.discriminant, lowerer);
        let entry = self.current.unwrap_or(current);
        let end = self.new_block("switch.end");
        let case_blocks: Vec<BlockId> = stmt
            .cases
            .iter()
            .map(|_| self.new_block("switch.case"))
            .collect();
        let fallback = stmt
            .cases
            .iter()
            .position(|case| case.test.is_none())
            .map(|index| case_blocks[index])
            .unwrap_or(end);

        self.enter_scope();
        let mut check_from = entry;
        for (index, case) in stmt.cases.iter().enumerate() {
            let Some(test) = &case.test else { continue };
            self.current = Some(check_from);
            let test_ty = lowerer.expr_ty(test);
            let test_value = self.lower_expr(test, lowerer);
            let cmp_block = self.current.unwrap_or(check_from);
            let cond = self.emit_switch_equal(disc.clone(), &disc_ty, test_value, &test_ty);
            let next_check = self.new_block("switch.check");
            self.set_terminator(
                cmp_block,
                Terminator::CondBr {
                    cond,
                    then_block: case_blocks[index],
                    else_block: next_check,
                },
            );
            check_from = next_check;
        }
        self.set_terminator(check_from, Terminator::Br(fallback));

        let continue_target = self
            .loops
            .last()
            .map(|ctx| ctx.continue_target)
            .unwrap_or(end);
        self.loops.push(super::builder::LoopContext {
            break_target: end,
            continue_target,
            has_jump: false,
        });
        let mut all_terminate = stmt.cases.iter().any(|case| case.test.is_none());
        for (index, case) in stmt.cases.iter().enumerate() {
            self.current = Some(case_blocks[index]);
            let mut case_current = Some(case_blocks[index]);
            for statement in &case.body {
                let Some(block_id) = case_current else { break };
                case_current = self.lower_stmt(statement, lowerer, block_id);
            }
            if case_current.is_some() {
                all_terminate = false;
            }
            let next = if index + 1 < case_blocks.len() {
                case_blocks[index + 1]
            } else {
                end
            };
            if let Some(end_block) = case_current {
                self.set_terminator(end_block, Terminator::Br(next));
            }
        }
        let ctx = self.loops.pop().expect("switch context pushed above");
        self.leave_scope();
        if all_terminate && !ctx.has_jump {
            // Exhaustive switch (has default, every clause returns/throws,
            // no break): control never reaches the end block, so the
            // enclosing function terminates here too.
            self.function.remove_block(end);
            return None;
        }
        self.current = Some(end);
        Some(end)
    }

    /// Strict equality for one switch test, emitting into the current block.
    /// Returns the boolean condition value.
    fn emit_switch_equal(
        &mut self,
        disc: Value,
        disc_ty: &IrType,
        test: Value,
        test_ty: &IrType,
    ) -> Value {
        let result = self.fresh_value();
        let disc_literal = matches!(disc, Value::Null | Value::Undefined);
        let test_literal = matches!(test, Value::Null | Value::Undefined);
        if test_literal && !disc_literal {
            self.emit(Instruction::IsNull {
                result,
                value: disc,
            });
            return Value::Local(result);
        }
        if disc_literal && !test_literal {
            self.emit(Instruction::IsNull {
                result,
                value: test,
            });
            return Value::Local(result);
        }
        if disc_literal && test_literal {
            let equal = matches!(disc, Value::Null) == matches!(test, Value::Null);
            self.emit(Instruction::Binary {
                result,
                op: super::ir::BinaryOp::Eq,
                lhs: Value::Bool(equal),
                rhs: Value::Bool(true),
            });
            return Value::Local(result);
        }
        if *disc_ty == IrType::Dynamic || *test_ty == IrType::Dynamic {
            self.emit_dynamic_equal(result, disc, disc_ty, test, test_ty);
        } else if *disc_ty == IrType::String && *test_ty == IrType::String {
            self.emit(Instruction::StringEquals {
                result,
                left: disc,
                right: test,
            });
        } else if *disc_ty == IrType::BigInt && *test_ty == IrType::BigInt {
            self.emit(Instruction::BigIntBinary {
                result,
                op: super::ir::BinaryOp::Eq,
                lhs: disc,
                rhs: test,
            });
        } else {
            self.emit(Instruction::Binary {
                result,
                op: super::ir::BinaryOp::Eq,
                lhs: disc,
                rhs: test,
            });
        }
        Value::Local(result)
    }

    pub(super) fn lower_variable(
        &mut self,
        decl: &navascript_ast::VariableDecl,
        lowerer: &mut Lowerer,
    ) {
        // Prefer the checker's final declared type: aliases and optional
        // properties may give the variable a wider layout than its initializer.
        let mut ty = lowerer
            .typed
            .types
            .get(&decl.name.span)
            .map(|ty| ir_type_from_symbol(ty, &lowerer.current_subst))
            .filter(|ty| *ty != IrType::Opaque)
            .unwrap_or_else(|| ir_type(&decl.ty));
        if ty == IrType::Opaque {
            if let Some(init) = &decl.init {
                ty = lowerer
                    .typed
                    .types
                    .get(&init.span)
                    .map(|ty| ir_type_from_symbol(ty, &lowerer.current_subst))
                    .unwrap_or(IrType::Opaque);
            }
        }
        let value = decl
            .init
            .as_ref()
            .map(|init| self.lower_expr(init, lowerer));
        if self.captured_names.contains(&decl.name.name) {
            let initial = value.unwrap_or_else(|| default_value(&ty));
            self.bind_cell(&decl.name, initial, ty);
            return;
        }
        let slot = self.alloc(ty.clone());
        self.declare(&decl.name, slot);
        if let Some(value) = value {
            self.store(slot, ty, value);
        }
    }

    pub(super) fn lower_if(
        &mut self,
        if_stmt: &navascript_ast::IfStmt,
        lowerer: &mut Lowerer,
        current: BlockId,
    ) -> Option<BlockId> {
        self.current = Some(current);
        let cond = self.condition_value(&if_stmt.condition, lowerer);
        let then_block = self.new_block("then");
        let else_block = self.new_block("else");
        let join_block = self.new_block("if.end");
        self.set_terminator(
            current,
            Terminator::CondBr {
                cond,
                then_block,
                else_block,
            },
        );

        let then_end = self.lower_block(&if_stmt.then_branch, lowerer, then_block);
        let else_end = match &if_stmt.else_branch {
            Some(navascript_ast::ElseBranch::If(nested)) => {
                self.lower_if(nested, lowerer, else_block)
            }
            Some(navascript_ast::ElseBranch::Block(block)) => {
                self.lower_block(block, lowerer, else_block)
            }
            None => Some(else_block),
        };

        match (then_end, else_end) {
            (None, None) => {
                self.function.remove_block(join_block);
                None
            }
            (Some(then_end), None) => {
                self.set_terminator(then_end, Terminator::Br(join_block));
                Some(join_block)
            }
            (None, Some(else_end)) => {
                self.set_terminator(else_end, Terminator::Br(join_block));
                Some(join_block)
            }
            (Some(then_end), Some(else_end)) => {
                self.set_terminator(then_end, Terminator::Br(join_block));
                self.set_terminator(else_end, Terminator::Br(join_block));
                Some(join_block)
            }
        }
    }

    /// Lower a condition, inserting a truthiness conversion for non-booleans.
    pub(super) fn condition_value(&mut self, expr: &Expr, lowerer: &mut Lowerer) -> Value {
        let value = self.lower_expr(expr, lowerer);
        let ty = lowerer.expr_ty(expr);
        if ty == IrType::Boolean || ty == IrType::Opaque {
            return value;
        }
        let result = self.fresh_value();
        self.emit(Instruction::ToBool { result, value });
        Value::Local(result)
    }

    pub(super) fn number_to_string(&mut self, value: Value) -> Value {
        let result = self.fresh_value();
        self.emit(Instruction::NumberToString { result, value });
        Value::Local(result)
    }

    pub(super) fn lower_assign(&mut self, target: &Expr, value: &Value, lowerer: &mut Lowerer) {
        match &target.kind {
            ExprKind::Ident(name) => match self.lookup_binding(name) {
                Some(binding) => self.store_binding(&binding, value.clone()),
                None => lowerer.error(format!("unknown value '{name}' in IR"), target.span),
            },
            ExprKind::Index {
                object,
                index,
                optional,
            } => {
                if *optional {
                    lowerer.error("cannot assign through optional chaining in IR", target.span);
                    return;
                }
                let array = self.lower_expr(object, lowerer);
                let index = self.lower_expr(index, lowerer);
                let element_ty = match lowerer.expr_ty(object) {
                    IrType::Array(inner) => *inner,
                    IrType::String => {
                        lowerer.error("cannot assign to a string index", target.span);
                        IrType::String
                    }
                    _ => {
                        lowerer.error("assignment requires an array", target.span);
                        IrType::Opaque
                    }
                };
                self.emit(Instruction::ArraySet {
                    array,
                    index,
                    value: value.clone(),
                    element_ty,
                });
            }
            ExprKind::Member {
                object, property, ..
            } => {
                let object_ty = lowerer.expr_ty(object);
                match object_ty {
                    IrType::Object(fields) => {
                        if let Some((field_index, (_, field_ty))) = fields
                            .iter()
                            .enumerate()
                            .find(|(_, (name, _))| name == property)
                        {
                            let object = self.lower_expr(object, lowerer);
                            self.emit(Instruction::ObjectSet {
                                object,
                                field_index: field_index as u32,
                                value: value.clone(),
                                field_ty: field_ty.clone(),
                            });
                        } else {
                            lowerer.error(format!("unknown field '{property}'"), target.span);
                        }
                    }
                    _ => lowerer.error("assignment requires an object", target.span),
                }
            }
            _ => lowerer.error("unsupported assignment target in IR", target.span),
        }
    }
}

/// Neutral initial value for a captured binding declared without an
/// initialiser; avoids leaving an arbitrary byte pattern in its cell.
fn default_value(ty: &IrType) -> Value {
    match ty {
        IrType::Number => Value::Number(0.0),
        IrType::BigInt => Value::BigInt(0),
        IrType::Boolean => Value::Bool(false),
        _ => Value::Null,
    }
}
