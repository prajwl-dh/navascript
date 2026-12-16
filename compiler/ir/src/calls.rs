//! Call lowering: direct named calls, static method dispatch and calls through
//! first-class function values (ADR-0027).

use navascript_ast::{Expr, ExprKind};
use navascript_symbol::Type;

use super::builder::FunctionBuilder;
use super::ir::{Instruction, IrType, Value};
use super::lower::{Lowerer, ir_type_from_symbol};

impl FunctionBuilder {
    /// Emit a call through a function value, passing the closure object as the
    /// hidden environment argument (ADR-0027).
    pub(super) fn emit_indirect_call(
        &mut self,
        callee: Value,
        fn_ty: IrType,
        result_ty: IrType,
        args: Vec<Value>,
        lowerer: &mut Lowerer,
        span: navascript_ast::Span,
    ) -> Value {
        if !matches!(fn_ty, IrType::Function { .. }) {
            lowerer.error(
                format!("cannot call a value of type '{}'", fn_ty.display()),
                span,
            );
            return Value::Null;
        }
        let result = if result_ty == IrType::Void {
            None
        } else {
            Some(self.fresh_value())
        };
        self.emit(Instruction::CallIndirect {
            result,
            result_ty,
            callee,
            args,
            fn_ty,
        });
        result.map_or(Value::Null, Value::Local)
    }

    /// Box arguments into an overloaded implementation's wider (tagged)
    /// parameters. Non-overloaded callees have concrete parameters matching
    /// their arguments, so this is a no-op for them.
    fn box_overload_args(
        &mut self,
        callee_name: &str,
        args: Vec<Value>,
        arg_tys: &[IrType],
        lowerer: &Lowerer,
    ) -> Vec<Value> {
        let Some(symbol) = lowerer.typed.symbols.lookup(callee_name) else {
            return args;
        };
        let Type::Function { params, .. } = &symbol.ty else {
            return args;
        };
        args.into_iter()
            .enumerate()
            .map(|(index, value)| {
                let Some(param_ty) = params
                    .get(index)
                    .map(|ty| ir_type_from_symbol(ty, &lowerer.current_subst))
                else {
                    return value;
                };
                let arg_ty = &arg_tys[index];
                if param_ty == IrType::Dynamic && *arg_ty != IrType::Dynamic {
                    self.box_to_dynamic(value, arg_ty)
                } else {
                    value
                }
            })
            .collect()
    }

    /// `Math.max/min/abs/floor/ceil/round/sqrt/pow(args)`: arguments evaluate
    /// left-to-right first, then fold (max/min) or call once (the rest).
    fn lower_math_call(
        &mut self,
        property: &str,
        args: &[Expr],
        span: navascript_ast::Span,
        lowerer: &mut Lowerer,
    ) -> Value {
        let values: Vec<Value> = args
            .iter()
            .map(|arg| self.lower_expr(arg, lowerer))
            .collect();
        if matches!(property, "max" | "min") {
            let is_max = property == "max";
            let mut acc = match values.first() {
                Some(first) => first.clone(),
                None => {
                    return Value::Number(if is_max {
                        f64::NEG_INFINITY
                    } else {
                        f64::INFINITY
                    });
                }
            };
            for value in &values[1..] {
                let result = self.fresh_value();
                self.emit(Instruction::Call {
                    result: Some(result),
                    result_ty: IrType::Number,
                    callee: if is_max {
                        "math_max".to_owned()
                    } else {
                        "math_min".to_owned()
                    },
                    args: vec![acc, value.clone()],
                });
                acc = Value::Local(result);
            }
            let _ = span;
            return acc;
        }
        let callee = format!("Math.{property}");
        let result = self.fresh_value();
        self.emit(Instruction::Call {
            result: Some(result),
            result_ty: IrType::Number,
            callee,
            args: values,
        });
        Value::Local(result)
    }

    /// `Promise.resolve(v)`: wrap `v` in a promise object, adopting an
    /// existing promise unchanged (JavaScript flattening).
    fn lower_promise_resolve(&mut self, args: &[Expr], lowerer: &mut Lowerer) -> Value {
        match args.first() {
            None => self.wrap_in_promise(Value::Undefined, IrType::Undefined),
            Some(arg) => {
                let value = self.lower_expr(arg, lowerer);
                if matches!(lowerer.typed.types.get(&arg.span), Some(Type::Promise(_))) {
                    value
                } else {
                    let inner = lowerer.expr_ty(arg);
                    self.wrap_in_promise(value, inner)
                }
            }
        }
    }

    /// `p.then(cb)` calls `cb` with the fulfilled value synchronously and
    /// wraps (or flattens) its result; `p.catch(cb)` evaluates `cb` but
    /// never calls it, since promises here never reject.
    fn lower_promise_method(
        &mut self,
        property: &str,
        object: &Expr,
        args: &[Expr],
        span: navascript_ast::Span,
        lowerer: &mut Lowerer,
    ) -> Value {
        let promise = self.lower_expr(object, lowerer);
        let Some(arg) = args.first() else {
            lowerer.error(format!("{property}() requires a callback argument"), span);
            return promise;
        };
        if property == "catch" {
            let _ = self.lower_expr(arg, lowerer);
            return promise;
        }
        let inner_ty = lowerer.promise_inner_type(object);
        let value = self.unwrap_promise(promise, inner_ty);
        let callee = self.lower_expr(arg, lowerer);
        let fn_ty = lowerer.expr_ty(arg);
        let ret_ty = match &fn_ty {
            IrType::Function { ret, .. } => (**ret).clone(),
            _ => IrType::Opaque,
        };
        let result =
            self.emit_indirect_call(callee, fn_ty, ret_ty.clone(), vec![value], lowerer, span);
        let callback_returns_promise = matches!(
            lowerer.typed.types.get(&arg.span),
            Some(Type::Function { ret, .. }) if matches!(**ret, Type::Promise(_))
        );
        if callback_returns_promise || ret_ty == IrType::Void {
            result
        } else {
            self.wrap_in_promise(result, ret_ty)
        }
    }

    /// Lower `f(args)`, `f?.(args)` and `(expr)(args)`.
    ///
    /// A named top-level function stays a direct call. A function-typed
    /// binding or an arbitrary callable expression becomes an indirect call
    /// through the closure object (the optional branch is still unobservable
    /// until nullable callables exist).
    pub(super) fn lower_call(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        _optional: bool,
        span: navascript_ast::Span,
        lowerer: &mut Lowerer,
    ) -> Value {
        // `Math` object calls: folded in IR (max/min pairwise over the
        // runtime helpers, the rest as single intrinsic/runtime calls).
        if let ExprKind::Member {
            object, property, ..
        } = &callee.kind
        {
            if matches!(&object.kind, ExprKind::Ident(name) if name == "Math")
                && self.lookup_binding("Math").is_none()
                && matches!(
                    property.as_str(),
                    "max" | "min" | "abs" | "floor" | "ceil" | "round" | "sqrt" | "pow"
                )
            {
                return self.lower_math_call(property, args, span, lowerer);
            }
        }
        // Synchronous promise combinators (ADR-0029 extension): the checker
        // typed these calls precisely; lowering executes them immediately.
        if let ExprKind::Member {
            object, property, ..
        } = &callee.kind
        {
            if property == "resolve"
                && matches!(&object.kind, ExprKind::Ident(name) if name == "Promise")
                && self.lookup_binding("Promise").is_none()
            {
                return self.lower_promise_resolve(args, lowerer);
            }
            if (property == "then" || property == "catch")
                && matches!(
                    lowerer.typed.types.get(&object.span),
                    Some(Type::Promise(_))
                )
            {
                return self.lower_promise_method(property, object, args, span, lowerer);
            }
        }
        if let Some(mangled) = lowerer.typed.method_calls.get(&span).cloned() {
            let object = match &callee.kind {
                ExprKind::Member { object, .. } => self.lower_expr(object, lowerer),
                _ => {
                    lowerer.error("method call requires a receiver", callee.span);
                    Value::Null
                }
            };
            let mut call_args = vec![object];
            for arg in args {
                call_args.push(self.lower_expr(arg, lowerer));
            }
            let result_ty = lowerer.call_result_type(span);
            let result = if result_ty == IrType::Void {
                None
            } else {
                Some(self.fresh_value())
            };
            self.emit(Instruction::Call {
                result,
                result_ty,
                callee: mangled,
                args: call_args,
            });
            return result.map_or(Value::Null, Value::Local);
        }

        // A local binding of function type: load the closure value and call it.
        if let ExprKind::Ident(name) = &callee.kind {
            if let Some(binding) = self.lookup_binding(name) {
                let ty = binding.value_type();
                if matches!(ty, IrType::Function { .. }) {
                    let callee_value = self.load_binding(&binding);
                    let call_args = args
                        .iter()
                        .map(|arg| self.lower_expr(arg, lowerer))
                        .collect();
                    return self.emit_indirect_call(
                        callee_value,
                        ty,
                        lowerer.call_result_type(span),
                        call_args,
                        lowerer,
                        span,
                    );
                }
            }
        }

        // Any other callee expression that the checker gave a function type
        // (an arrow literal, a returned closure, a call result, a callable
        // object field, ...) is called through its closure object. A member of
        // a local binding is such a value; `console.log` and module namespace
        // members are named functions and stay on the direct path below.
        let is_named_member = match &callee.kind {
            ExprKind::Member { object, .. } => match &object.kind {
                ExprKind::Ident(name) => self.lookup_binding(name).is_none(),
                _ => false,
            },
            _ => false,
        };
        if !matches!(callee.kind, ExprKind::Ident(_)) && !is_named_member {
            let callee_value = self.lower_expr(callee, lowerer);
            let fn_ty = lowerer.expr_ty(callee);
            let call_args = args
                .iter()
                .map(|arg| self.lower_expr(arg, lowerer))
                .collect();
            return self.emit_indirect_call(
                callee_value,
                fn_ty,
                lowerer.call_result_type(span),
                call_args,
                lowerer,
                span,
            );
        }

        // Ordinary named-call path, including generic specialization.
        let callee_name = match &callee.kind {
            ExprKind::Ident(name) => name.clone(),
            ExprKind::Member {
                object, property, ..
            } => match &object.kind {
                ExprKind::Ident(object) => format!("{object}.{property}"),
                _ => {
                    lowerer.error("unsupported call target in IR", callee.span);
                    "unknown".to_owned()
                }
            },
            _ => {
                lowerer.error("unsupported call target in IR", callee.span);
                "unknown".to_owned()
            }
        };
        let arg_tys: Vec<IrType> = args.iter().map(|arg| lowerer.expr_ty(arg)).collect();
        let args: Vec<Value> = args
            .iter()
            .map(|arg| self.lower_expr(arg, lowerer))
            .collect();
        let args = self.box_overload_args(&callee_name, args, &arg_tys, lowerer);
        if (callee_name.contains('.') || callee_name == "unknown")
            && !Lowerer::is_known_builtin(&callee_name)
        {
            lowerer.error(
                format!("unsupported call target '{callee_name}' in IR"),
                callee.span,
            );
        }

        let (emitted_name, result_ty) = lowerer.specialize_if_generic(&callee_name, span);
        let result = match result_ty {
            IrType::Void => None,
            _ => Some(self.fresh_value()),
        };
        self.emit(Instruction::Call {
            result,
            result_ty,
            callee: emitted_name,
            args,
        });
        result.map_or(Value::Null, Value::Local)
    }
}
