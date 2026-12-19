//! Expression lowering into IR instructions.

use navascript_ast::{BinaryOp as AstBinaryOp, Expr, ExprKind, UnaryOp as AstUnaryOp};

use super::builder::FunctionBuilder;
use super::ir::{Instruction, IrType, UnaryOp, Value};
use super::lower::Lowerer;

impl FunctionBuilder {
    pub(super) fn lower_expr(&mut self, expr: &Expr, lowerer: &mut Lowerer) -> Value {
        match &expr.kind {
            ExprKind::Number(value) => Value::Number(*value),
            ExprKind::BigInt(value) => Value::BigInt(*value),
            ExprKind::Bool(value) => Value::Bool(*value),
            ExprKind::Null => Value::Null,
            ExprKind::Await(inner) => {
                let inner_ty = lowerer.promise_inner_type(inner);
                let promise = self.lower_expr(inner, lowerer);
                self.unwrap_promise(promise, inner_ty)
            }
            ExprKind::This | ExprKind::Super => self.lower_self(expr, lowerer),
            ExprKind::New { class, args } => self.lower_new(class, args, lowerer),
            ExprKind::SuperCall { args } => self.lower_super_call(expr, args, lowerer),
            ExprKind::String(value) => {
                let global = lowerer.string_global(value);
                Value::String(global)
            }
            ExprKind::Ident(name) => match self.lookup_binding(name) {
                Some(binding) => self.load_binding(&binding),
                // Unbound `undefined` (the checker resolved it to the
                // undefined type) lowers to the undefined literal; a user
                // binding named `undefined` wins via lookup above.
                None if matches!(lowerer.expr_ty(expr), IrType::Undefined) => Value::Undefined,
                None => self.named_function_value(name, expr.span, lowerer),
            },
            ExprKind::Binary { op, left, right } => {
                let lhs_ty = lowerer.expr_ty(left);
                let rhs_ty = lowerer.expr_ty(right);
                let lhs = self.lower_expr(left, lowerer);
                let rhs = self.lower_expr(right, lowerer);
                let result = self.fresh_value();
                let null_comparison = matches!(
                    op,
                    AstBinaryOp::Eq
                        | AstBinaryOp::StrictEq
                        | AstBinaryOp::NotEq
                        | AstBinaryOp::StrictNotEq
                ) && (matches!(lhs, Value::Null | Value::Undefined)
                    || matches!(rhs, Value::Null | Value::Undefined));
                if null_comparison {
                    let target = if matches!(lhs, Value::Null | Value::Undefined) {
                        rhs.clone()
                    } else {
                        lhs.clone()
                    };
                    self.emit(Instruction::IsNull {
                        result,
                        value: target,
                    });
                    if matches!(op, AstBinaryOp::NotEq | AstBinaryOp::StrictNotEq) {
                        let negated = self.fresh_value();
                        self.emit(Instruction::Unary {
                            result: negated,
                            op: UnaryOp::Not,
                            operand: Value::Local(result),
                        });
                        return Value::Local(negated);
                    }
                } else if *op == AstBinaryOp::Add {
                    self.emit_add(lhs, rhs, lhs_ty, rhs_ty, result);
                } else if (lhs_ty == IrType::Dynamic || rhs_ty == IrType::Dynamic)
                    && matches!(
                        op,
                        AstBinaryOp::Eq
                            | AstBinaryOp::StrictEq
                            | AstBinaryOp::NotEq
                            | AstBinaryOp::StrictNotEq
                    )
                {
                    self.emit_dynamic_equal(result, lhs, &lhs_ty, rhs, &rhs_ty);
                    if matches!(op, AstBinaryOp::NotEq | AstBinaryOp::StrictNotEq) {
                        let negated = self.fresh_value();
                        self.emit(Instruction::Unary {
                            result: negated,
                            op: UnaryOp::Not,
                            operand: Value::Local(result),
                        });
                        return Value::Local(negated);
                    }
                } else if lhs_ty == IrType::BigInt {
                    self.emit(Instruction::BigIntBinary {
                        result,
                        op: super::operators::to_ir_binary(*op),
                        lhs,
                        rhs,
                    });
                } else if lhs_ty == IrType::String || rhs_ty == IrType::String {
                    // Equality on strings needs `ptr` operands.
                    let lhs = if lhs_ty == IrType::String {
                        lhs
                    } else {
                        self.number_to_string(lhs)
                    };
                    let rhs = if rhs_ty == IrType::String {
                        rhs
                    } else {
                        self.number_to_string(rhs)
                    };
                    match op {
                        AstBinaryOp::Eq
                        | AstBinaryOp::StrictEq
                        | AstBinaryOp::NotEq
                        | AstBinaryOp::StrictNotEq => {
                            self.emit(Instruction::StringEquals {
                                result,
                                left: lhs,
                                right: rhs,
                            });
                            if matches!(op, AstBinaryOp::NotEq | AstBinaryOp::StrictNotEq) {
                                let negated = self.fresh_value();
                                self.emit(Instruction::Unary {
                                    result: negated,
                                    op: UnaryOp::Not,
                                    operand: Value::Local(result),
                                });
                                return Value::Local(negated);
                            }
                        }
                        AstBinaryOp::Lt | AstBinaryOp::Le | AstBinaryOp::Gt | AstBinaryOp::Ge => {
                            // Lexicographic comparison via the runtime helper;
                            // a raw pointer fcmp would be meaningless.
                            let comparison = self.fresh_value();
                            self.emit(Instruction::Call {
                                result: Some(comparison),
                                result_ty: IrType::Number,
                                callee: "str_compare".to_owned(),
                                args: vec![lhs.clone(), rhs.clone()],
                            });
                            self.emit(Instruction::Binary {
                                result,
                                op: super::operators::to_ir_binary(*op),
                                lhs: Value::Local(comparison),
                                rhs: Value::Number(0.0),
                            });
                        }
                        _ => {
                            lowerer.error("unsupported string operator", expr.span);
                        }
                    }
                } else {
                    self.emit(Instruction::Binary {
                        result,
                        op: super::operators::to_ir_binary(*op),
                        lhs,
                        rhs,
                    });
                }
                Value::Local(result)
            }
            ExprKind::Unary { op, operand } => {
                if *op == AstUnaryOp::Typeof {
                    return self.lower_typeof(operand, lowerer);
                }
                let operand_ty = lowerer.expr_ty(operand);
                let operand = self.lower_expr(operand, lowerer);
                match op {
                    AstUnaryOp::Pos => operand,
                    // Handled by the early return above; kept for exhaustiveness.
                    AstUnaryOp::Typeof => operand,
                    AstUnaryOp::Neg | AstUnaryOp::Not => {
                        let result = self.fresh_value();
                        self.emit(Instruction::Unary {
                            result,
                            op: match op {
                                AstUnaryOp::Neg if operand_ty == IrType::BigInt => {
                                    UnaryOp::NegBigInt
                                }
                                AstUnaryOp::Neg => UnaryOp::Neg,
                                _ => UnaryOp::Not,
                            },
                            operand,
                        });
                        Value::Local(result)
                    }
                }
            }
            ExprKind::Assign { target, value } => {
                let value = self.lower_expr(value, lowerer);
                self.lower_assign(target, &value, lowerer);
                value
            }
            ExprKind::CompoundAssign { op, target, value } => {
                self.lower_compound_assign(*op, target, value, lowerer)
            }
            ExprKind::Update {
                op,
                operand,
                prefix,
            } => self.lower_update(*op, operand, *prefix, lowerer),
            ExprKind::Ternary {
                condition,
                then_expr,
                else_expr,
            } => {
                let ty = lowerer.expr_ty(expr);
                self.lower_ternary(condition, then_expr, else_expr, ty, lowerer)
            }
            ExprKind::Arrow {
                params,
                body,
                is_async,
                ..
            } => self.lower_arrow(expr, params, body, *is_async, lowerer),
            ExprKind::Call {
                callee,
                args,
                optional,
                ..
            } => self.lower_call(callee, args, *optional, expr.span, lowerer),
            ExprKind::Index {
                object,
                index,
                optional,
            } => {
                let object_ty = lowerer.expr_ty(object);
                if *optional {
                    let result_ty = lowerer.expr_ty(expr);
                    return self.lower_optional_access(
                        super::operators::OptionalAccess {
                            object,
                            target: super::operators::OptionalTarget::Index(index),
                            object_ty,
                            result_ty: result_ty.clone(),
                            nullable: lowerer.expr_is_nullable(object),
                            inner_ty: lowerer.optional_inner_ty(expr, result_ty),
                            span: expr.span,
                        },
                        lowerer,
                    );
                }
                let object = self.lower_expr(object, lowerer);
                let index = self.lower_expr(index, lowerer);
                let result = self.fresh_value();
                match object_ty {
                    IrType::Array(element_ty) => {
                        self.emit(Instruction::ArrayGet {
                            result,
                            array: object,
                            index,
                            element_ty: *element_ty,
                        });
                    }
                    IrType::String => {
                        self.emit(Instruction::StringCharAt {
                            result,
                            value: object,
                            index,
                        });
                    }
                    _ => {
                        lowerer.error("indexing requires an array or string", expr.span);
                    }
                }
                Value::Local(result)
            }
            ExprKind::Member {
                object,
                property,
                optional,
            } => {
                let object_ty = lowerer.expr_ty(object);
                if *optional {
                    let result_ty = lowerer.expr_ty(expr);
                    return self.lower_optional_access(
                        super::operators::OptionalAccess {
                            object,
                            target: super::operators::OptionalTarget::Member(property),
                            object_ty,
                            result_ty: result_ty.clone(),
                            nullable: lowerer.expr_is_nullable(object),
                            inner_ty: lowerer.optional_inner_ty(expr, result_ty),
                            span: expr.span,
                        },
                        lowerer,
                    );
                }
                let object = self.lower_expr(object, lowerer);
                let result = self.fresh_value();
                match object_ty {
                    IrType::String if property == "length" => {
                        self.emit(Instruction::StringLength {
                            result,
                            value: object,
                        });
                    }
                    IrType::Array(_) if property == "length" => {
                        self.emit(Instruction::ArrayLength {
                            result,
                            array: object,
                        });
                    }
                    IrType::Object(fields) => {
                        if let Some((field_index, (_, field_ty))) = fields
                            .iter()
                            .enumerate()
                            .find(|(_, (name, _))| name == property)
                        {
                            self.emit(Instruction::ObjectGet {
                                result,
                                object,
                                field_index: field_index as u32,
                                field_ty: field_ty.clone(),
                            });
                        } else {
                            lowerer.error(format!("unknown field '{property}'"), expr.span);
                        }
                    }
                    _ => lowerer.error("member access requires an object", expr.span),
                }
                Value::Local(result)
            }
            ExprKind::ArrayLit(items) => {
                let element_ty = match lowerer.expr_ty(expr) {
                    IrType::Array(inner) => *inner,
                    _ => IrType::Opaque,
                };
                let array = self.fresh_value();
                self.emit(Instruction::ArrayNew {
                    result: array,
                    element_ty: element_ty.clone(),
                    length: items.len() as u32,
                });
                for (index, item) in items.iter().enumerate() {
                    let value = self.lower_expr(item, lowerer);
                    self.emit(Instruction::ArraySet {
                        array: Value::Local(array),
                        index: Value::Number(index as f64),
                        value,
                        element_ty: element_ty.clone(),
                    });
                }
                Value::Local(array)
            }
            ExprKind::ObjectLit(fields) => {
                let field_types = match lowerer.expr_ty(expr) {
                    IrType::Object(fields) => fields,
                    _ => Vec::new(),
                };
                let object = self.fresh_value();
                self.emit(Instruction::ObjectNew {
                    result: object,
                    fields: field_types.clone(),
                });
                // Field order comes from the inferred object type (a sorted
                // map), not from source order; find each field's real index.
                for field in fields {
                    let value = self.lower_expr(&field.value, lowerer);
                    if let Some((index, (_, field_ty))) = field_types
                        .iter()
                        .enumerate()
                        .find(|(_, (name, _))| name == &field.name)
                    {
                        self.emit(Instruction::ObjectSet {
                            object: Value::Local(object),
                            field_index: index as u32,
                            value,
                            field_ty: field_ty.clone(),
                        });
                    } else {
                        lowerer.error(format!("unknown field '{}'", field.name), field.span);
                    }
                }
                // Omitted optional properties get an explicit neutral value
                // instead of relying on zero-initialized GC slots.
                for (index, (name, field_ty)) in field_types.iter().enumerate() {
                    if fields.iter().any(|field| &field.name == name) {
                        continue;
                    }
                    let initial = match field_ty {
                        IrType::Number => Value::Number(0.0),
                        IrType::BigInt => Value::BigInt(0),
                        IrType::Boolean => Value::Bool(false),
                        _ => Value::Null,
                    };
                    self.emit(Instruction::ObjectSet {
                        object: Value::Local(object),
                        field_index: index as u32,
                        value: initial,
                        field_ty: field_ty.clone(),
                    });
                }
                Value::Local(object)
            }
            ExprKind::Paren(inner) => self.lower_expr(inner, lowerer),
        }
    }
}
