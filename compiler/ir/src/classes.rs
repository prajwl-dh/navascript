//! Class lowering: methods become named functions with `this` as their first
//! parameter. Dispatch stays static — no vtables are needed yet.

use navascript_ast::{Block, ClassDecl, ClassMember, Expr, ExprKind, Ident, Param, Span, StmtKind};
use navascript_symbol::Type;

use super::builder::FunctionBuilder;
use super::ir::{Instruction, IrParam, IrType, Terminator, Value};
use super::lower::{Lowerer, ir_type, ir_type_from_symbol};

/// Constructor initialization extras: field initializers to run (in
/// declaration order, after any `super(...)` call) and, for synthetic
/// default constructors of derived classes, the base constructor symbol to
/// forward to first.
struct CtorInit<'a> {
    inits: &'a [(usize, IrType, &'a Expr)],
    super_ctor: Option<String>,
}

/// IR parameters for a class function: `this` first, then declared params.
/// Checker-resolved types win per position; raw annotations are the fallback
/// (aliases and unions only resolve correctly through the checker).
fn class_ir_params(object_ty: &IrType, params: &[Param], resolved: &[IrType]) -> Vec<IrParam> {
    let mut ir_params = vec![IrParam {
        name: "this".to_owned(),
        ty: object_ty.clone(),
    }];
    for (index, param) in params.iter().enumerate() {
        let ty = resolved
            .get(index)
            .cloned()
            .filter(|ty| *ty != IrType::Opaque)
            .unwrap_or_else(|| ir_type(&param.ty));
        ir_params.push(IrParam {
            name: param.name.name.clone(),
            ty,
        });
    }
    ir_params
}

impl Lowerer<'_> {
    /// Emit one IR function per constructor and method of a class.
    pub(super) fn lower_class(&mut self, decl: &ClassDecl) {
        let Some(info) = self.typed.classes.get(&decl.name.name).cloned() else {
            self.error(
                format!("missing checked info for class '{}'", decl.name.name),
                decl.name.span,
            );
            return;
        };
        let object_ty = IrType::Object(
            info.fields
                .iter()
                .map(|(name, ty)| (name.clone(), ir_type_from_symbol(ty, &self.current_subst)))
                .collect(),
        );
        // Field initializers of this class (not inherited ones: those run in
        // the base constructor, which `super(...)` invokes).
        let field_inits: Vec<(usize, IrType, &Expr)> = decl
            .members
            .iter()
            .filter_map(|member| {
                if let ClassMember::Field {
                    name,
                    init: Some(init),
                    ..
                } = member
                {
                    info.fields
                        .iter()
                        .enumerate()
                        .find(|(_, (field_name, _))| field_name == &name.name)
                        .map(|(index, (_, ty))| {
                            (index, ir_type_from_symbol(ty, &self.current_subst), init)
                        })
                } else {
                    None
                }
            })
            .collect();
        let mut has_explicit_ctor = false;
        for member in &decl.members {
            match member {
                ClassMember::Field { .. } => {}
                ClassMember::Constructor { params, body } => {
                    has_explicit_ctor = true;
                    let resolved: Vec<IrType> = info
                        .ctor_params
                        .iter()
                        .map(|ty| ir_type_from_symbol(ty, &self.current_subst))
                        .collect();
                    self.lower_class_function(
                        &format!("{}__ctor", decl.name.name),
                        object_ty.clone(),
                        class_ir_params(&object_ty, params, &resolved),
                        IrType::Void,
                        body,
                        &CtorInit {
                            inits: &field_inits,
                            super_ctor: None,
                        },
                    );
                }
                ClassMember::Method {
                    name,
                    params,
                    return_ty,
                    body,
                } => {
                    let ret_ty = info
                        .methods
                        .get(&name.name)
                        .and_then(|ty| match ty {
                            Type::Function { ret, .. } => {
                                Some(ir_type_from_symbol(ret, &self.current_subst))
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| {
                            return_ty
                                .as_ref()
                                .map(|annotation| ir_type(&Some(annotation.clone())))
                                .unwrap_or(IrType::Opaque)
                        });
                    let resolved: Vec<IrType> = match info.methods.get(&name.name) {
                        Some(Type::Function { params: tys, .. }) => tys
                            .iter()
                            .map(|ty| ir_type_from_symbol(ty, &self.current_subst))
                            .collect(),
                        _ => Vec::new(),
                    };
                    self.lower_class_function(
                        &format!("{}_{}", decl.name.name, name.name),
                        object_ty.clone(),
                        class_ir_params(&object_ty, params, &resolved),
                        ret_ty,
                        body,
                        &CtorInit {
                            inits: &[],
                            super_ctor: None,
                        },
                    );
                }
            }
        }
        if !has_explicit_ctor && !field_inits.is_empty() {
            // Synthetic default constructor: forwards arguments to the base
            // constructor (derived classes), then runs field initializers.
            let mut ir_params = vec![IrParam {
                name: "this".to_owned(),
                ty: object_ty.clone(),
            }];
            for (index, ty) in info.ctor_params.iter().enumerate() {
                ir_params.push(IrParam {
                    name: format!("arg{index}"),
                    ty: ir_type_from_symbol(ty, &self.current_subst),
                });
            }
            let super_ctor = decl
                .base
                .as_ref()
                .and_then(|base| self.typed.classes.get(&base.name))
                .and_then(|base_info| base_info.ctor_owner.clone())
                .map(|owner| format!("{owner}__ctor"));
            let empty_body = Block {
                statements: Vec::new(),
                span: decl.span,
            };
            self.lower_class_function(
                &format!("{}__ctor", decl.name.name),
                object_ty.clone(),
                ir_params,
                IrType::Void,
                &empty_body,
                &CtorInit {
                    inits: &field_inits,
                    super_ctor,
                },
            );
        }
    }

    fn lower_class_function(
        &mut self,
        name: &str,
        object_ty: IrType,
        ir_params: Vec<IrParam>,
        return_ty: IrType,
        body: &Block,
        init: &CtorInit<'_>,
    ) {
        let field_inits = init.inits;
        let super_ctor = &init.super_ctor;
        let extra_params = ir_params.len() - 1;
        let this_param_ty = ir_params[0].ty.clone();
        let mut builder =
            FunctionBuilder::new(name.to_owned(), ir_params.clone(), return_ty.clone());
        let this_slot = builder.alloc(object_ty.clone());
        builder.store(this_slot, object_ty, Value::Param(0));
        builder.this_slot = Some(this_slot);
        builder.this_ty = Some(this_param_ty);
        for (index, param) in ir_params.iter().enumerate().skip(1) {
            let slot = builder.alloc(param.ty.clone());
            builder.store(slot, param.ty.clone(), Value::Param(index as u32));
            builder.declare(
                &Ident {
                    name: param.name.clone(),
                    span: body.span,
                },
                slot,
            );
        }
        let entry = builder.function.entry;
        if let Some(target) = &super_ctor {
            // Synthetic default constructor: forward to the base constructor
            // before running this class's field initializers.
            let this_expr = Expr {
                kind: ExprKind::This,
                span: body.span,
            };
            let mut args = vec![builder.lower_self(&this_expr, self)];
            for index in 0..extra_params {
                args.push(Value::Param((index + 1) as u32));
            }
            builder.emit(Instruction::Call {
                result: None,
                result_ty: IrType::Void,
                callee: target.clone(),
                args,
            });
        }
        let super_at = if super_ctor.is_none() {
            body.statements.iter().position(|stmt| {
                matches!(
                    stmt.kind,
                    StmtKind::Expr(ref expr) if matches!(expr.kind, ExprKind::SuperCall { .. })
                )
            })
        } else {
            None
        };
        let end = match super_at {
            Some(index) if !field_inits.is_empty() => {
                let first = Block {
                    statements: body.statements[..=index].to_vec(),
                    span: body.span,
                };
                match builder.lower_block(&first, self, entry) {
                    Some(mid) => {
                        builder.current = Some(mid);
                        builder.emit_field_inits(field_inits, body.span, self);
                        let rest = Block {
                            statements: body.statements[index + 1..].to_vec(),
                            span: body.span,
                        };
                        builder.lower_block(&rest, self, mid)
                    }
                    None => None,
                }
            }
            _ => {
                if !field_inits.is_empty() {
                    builder.current = Some(entry);
                    builder.emit_field_inits(field_inits, body.span, self);
                }
                builder.lower_block(body, self, entry)
            }
        };
        if let Some(end) = end {
            let value = if return_ty == IrType::Void {
                None
            } else {
                self.error(
                    format!("function '{name}' may fall through without returning"),
                    body.span,
                );
                Some(Value::Null)
            };
            builder.set_terminator(end, Terminator::Return(value));
        }
        self.module.functions.push(builder.finish());
    }
}

impl FunctionBuilder {
    /// Evaluate field initializers in declaration order and store each into
    /// its slot on `this`.
    fn emit_field_inits(
        &mut self,
        inits: &[(usize, IrType, &Expr)],
        span: Span,
        lowerer: &mut Lowerer,
    ) {
        let this_expr = Expr {
            kind: ExprKind::This,
            span,
        };
        let this_value = self.lower_self(&this_expr, lowerer);
        for (index, ty, init) in inits {
            let value = self.lower_expr(init, lowerer);
            self.emit(Instruction::ObjectSet {
                object: this_value.clone(),
                field_index: *index as u32,
                value,
                field_ty: ty.clone(),
            });
        }
    }

    /// Allocate an instance and invoke its constructor, if it has one.
    pub(super) fn lower_new(
        &mut self,
        class: &Ident,
        args: &[Expr],
        lowerer: &mut Lowerer,
    ) -> Value {
        let Some(info) = lowerer.typed.classes.get(&class.name).cloned() else {
            lowerer.error(format!("unknown class '{}'", class.name), class.span);
            return Value::Null;
        };
        let fields: Vec<(String, IrType)> = info
            .fields
            .iter()
            .map(|(name, ty)| {
                (
                    name.clone(),
                    ir_type_from_symbol(ty, &lowerer.current_subst),
                )
            })
            .collect();
        let object = self.fresh_value();
        self.emit(Instruction::ObjectNew {
            result: object,
            fields,
        });
        if info.has_ctor {
            let mut call_args = vec![Value::Local(object)];
            for arg in args {
                call_args.push(self.lower_expr(arg, lowerer));
            }
            self.emit(Instruction::Call {
                result: None,
                result_ty: IrType::Void,
                callee: format!(
                    "{}__ctor",
                    info.ctor_owner.as_deref().unwrap_or(&class.name)
                ),
                args: call_args,
            });
        }
        Value::Local(object)
    }

    /// Emit a `super(args)` constructor call on the current `this`.
    pub(super) fn lower_super_call(
        &mut self,
        expr: &Expr,
        args: &[Expr],
        lowerer: &mut Lowerer,
    ) -> Value {
        let Some(target) = lowerer.typed.super_calls.get(&expr.span).cloned() else {
            lowerer.error("missing base constructor for 'super(...)'", expr.span);
            return Value::Null;
        };
        let mut call_args = vec![self.lower_self(expr, lowerer)];
        for arg in args {
            call_args.push(self.lower_expr(arg, lowerer));
        }
        self.emit(Instruction::Call {
            result: None,
            result_ty: IrType::Void,
            callee: format!("{target}__ctor"),
            args: call_args,
        });
        Value::Null
    }

    /// Load `this` (or `super`, which shares the same slot).
    pub(super) fn lower_self(&mut self, expr: &Expr, lowerer: &mut Lowerer) -> Value {
        if let Some((index, ty)) = self.this_capture.clone() {
            let result = self.fresh_value();
            self.emit(Instruction::ObjectGet {
                result,
                object: Value::Param(0),
                field_index: index,
                field_ty: ty,
            });
            return Value::Local(result);
        }
        match (self.this_slot, self.this_ty.clone()) {
            (Some(slot), Some(ty)) => self.load(slot, ty),
            _ => {
                lowerer.error("'this' is only valid inside a class", expr.span);
                Value::Null
            }
        }
    }
}
