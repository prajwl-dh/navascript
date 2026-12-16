//! Expression type inference and assignment validation.

use navascript_ast::{BinaryOp, Expr, ExprKind, Span, UnaryOp};
use navascript_symbol::Type;
use std::collections::BTreeMap;

use super::checker::Checker;
use super::types::{is_assignable, object_field, resolve_named_type};

impl<'a> Checker<'a> {
    pub(super) fn infer_expr(&mut self, expr: &Expr) -> Type {
        let ty = match &expr.kind {
            ExprKind::Number(_) => Type::Number,
            ExprKind::BigInt(_) => Type::BigInt,
            ExprKind::String(_) => Type::String,
            ExprKind::Bool(_) => Type::Boolean,
            ExprKind::Null => Type::Null,
            ExprKind::Await(inner) => {
                if self.current_function_async == Some(false) {
                    self.error(
                        "await requires an async function (or program scope)",
                        expr.span,
                    );
                }
                let ty = resolve_named_type(&self.infer_expr(inner), &self.aliases);
                match ty {
                    Type::Promise(value) => *value,
                    other => {
                        self.error(
                            format!("await requires a Promise, found '{}'", other.display()),
                            expr.span,
                        );
                        Type::Error
                    }
                }
            }
            ExprKind::This | ExprKind::Super => {
                let name = if matches!(expr.kind, ExprKind::This) {
                    "this"
                } else {
                    "super"
                };
                match self.symbols.lookup(name) {
                    Some(symbol) => symbol.ty.clone(),
                    None => {
                        self.error(format!("'{name}' is only valid inside a class"), expr.span);
                        Type::Error
                    }
                }
            }
            ExprKind::New { class, args } => self.infer_new(class, args, expr.span),
            ExprKind::SuperCall { args } => self.infer_super_call(args, expr.span),
            ExprKind::Ident(name) => match self.symbols.lookup(name) {
                Some(symbol) => symbol.ty.clone(),
                // `undefined` is a language literal, shadowable like an
                // ordinary global: a user declaration wins via lookup above.
                None if name == "undefined" => Type::Undefined,
                None => {
                    self.error(format!("unknown identifier '{name}'"), expr.span);
                    Type::Error
                }
            },
            ExprKind::Binary { op, left, right } => {
                let lhs = self.infer_expr(left);
                let narrowing = self.narrow_binding(left);
                if let Some(narrowing) = &narrowing {
                    let ty = if *op == BinaryOp::And {
                        &narrowing.then_ty
                    } else {
                        &narrowing.else_ty
                    };
                    if matches!(op, BinaryOp::And | BinaryOp::Or) {
                        self.enter_narrowed(&narrowing.name, ty);
                    }
                }
                let rhs = self.infer_expr(right);
                if narrowing.is_some() && matches!(op, BinaryOp::And | BinaryOp::Or) {
                    self.leave_narrowed();
                }
                self.infer_binary(*op, &lhs, &rhs, expr.span)
            }
            ExprKind::Unary { op, operand } => {
                let ty = self.infer_expr(operand);
                match op {
                    UnaryOp::Not => Type::Boolean,
                    UnaryOp::Neg | UnaryOp::Pos if self.is_bigint(&ty) => Type::BigInt,
                    UnaryOp::Neg | UnaryOp::Pos if matches!(ty, Type::Number | Type::Unknown) => {
                        Type::Number
                    }
                    UnaryOp::Neg | UnaryOp::Pos => {
                        self.error("unary operator expects a number or bigint", expr.span);
                        Type::Error
                    }
                }
            }
            ExprKind::Assign { target, value } => {
                let actual = self.infer_expr(value);
                self.check_assign_target(target, &actual);
                actual
            }
            ExprKind::CompoundAssign { op, target, value } => {
                let current = self.infer_expr(target);
                let operand = self.infer_expr(value);
                let result = self.infer_binary(op.binary_op(), &current, &operand, expr.span);
                self.check_assign_target(target, &result);
                result
            }
            ExprKind::Update { op, operand, .. } => {
                self.infer_update(op.symbol(), operand, expr.span)
            }
            ExprKind::Ternary {
                condition,
                then_expr,
                else_expr,
            } => {
                self.infer_expr(condition);
                let then_ty = self.infer_expr(then_expr);
                let else_ty = self.infer_expr(else_expr);
                if then_ty != else_ty
                    && !matches!(then_ty, Type::Unknown | Type::Error)
                    && !matches!(else_ty, Type::Unknown | Type::Error)
                {
                    self.error(
                        format!(
                            "ternary branches have different types '{}' and '{}'",
                            then_ty.display(),
                            else_ty.display()
                        ),
                        expr.span,
                    );
                    Type::Error
                } else if matches!(then_ty, Type::Unknown | Type::Error) {
                    else_ty
                } else {
                    then_ty
                }
            }
            ExprKind::Arrow {
                params,
                return_ty,
                body,
                is_async,
            } => self.infer_arrow(params, return_ty, body, *is_async),
            ExprKind::Call {
                callee,
                args,
                type_args,
                ..
            } => {
                // `Math` object: intercepted like `Promise` below; user
                // bindings named `Math` win via the lookup check.
                if let ExprKind::Member {
                    object, property, ..
                } = &callee.kind
                {
                    if matches!(&object.kind, ExprKind::Ident(name) if name == "Math")
                        && self.symbols.lookup("Math").is_none()
                        && matches!(
                            property.as_str(),
                            "max" | "min" | "abs" | "floor" | "ceil" | "round" | "sqrt" | "pow"
                        )
                    {
                        let result = self.infer_math_call(property, args, expr.span);
                        self.types.insert(expr.span, result.clone());
                        return result;
                    }
                }
                // Synchronous promise combinators (ADR-0029 extension):
                // `Promise.resolve(v)`, `p.then(cb)` and `p.catch(cb)` get
                // precise Promise types that a seeded `Unknown` signature
                // cannot express. User bindings named `Promise` win.
                if let ExprKind::Member {
                    object, property, ..
                } = &callee.kind
                {
                    if property == "resolve"
                        && matches!(&object.kind, ExprKind::Ident(name) if name == "Promise")
                        && self.symbols.lookup("Promise").is_none()
                    {
                        let result = self.infer_promise_resolve(args, expr.span);
                        self.types.insert(expr.span, result.clone());
                        return result;
                    }
                    if property == "then" || property == "catch" {
                        let object_ty = resolve_named_type(&self.infer_expr(object), &self.aliases);
                        if let Type::Promise(inner) = object_ty {
                            let result =
                                self.infer_promise_method(property, &inner, args, expr.span);
                            self.types.insert(expr.span, result.clone());
                            return result;
                        }
                    }
                }
                let (name, callee_ty, method_target) = match &callee.kind {
                    ExprKind::Ident(name) => (Some(name.clone()), self.infer_expr(callee), None),
                    ExprKind::Member {
                        object,
                        property,
                        optional: false,
                    } => {
                        let object_ty = self.infer_expr(object);
                        let target = self
                            .class_of(&object_ty)
                            .and_then(|class| self.lookup_method(&class, property));
                        match target {
                            Some((mangled, fun_ty)) => (None, fun_ty, Some(mangled)),
                            None => (None, self.infer_expr(callee), None),
                        }
                    }
                    _ => (None, self.infer_expr(callee), None),
                };
                let result =
                    self.infer_call(name.as_deref(), &callee_ty, args, type_args, expr.span);
                if let Some(mangled) = method_target {
                    self.method_calls.insert(expr.span, mangled);
                }
                result
            }
            ExprKind::Index {
                object,
                index,
                optional,
            } => self.infer_index(object, index, *optional, expr.span),
            ExprKind::Member {
                object,
                property,
                optional,
            } => self.infer_member(object, property, *optional, expr.span),
            ExprKind::ArrayLit(items) => {
                let element_types: Vec<Type> =
                    items.iter().map(|item| self.infer_expr(item)).collect();
                let mut unified = Type::Unknown;
                for (index, ty) in element_types.iter().enumerate() {
                    if index == 0 {
                        unified = ty.clone();
                    } else if unified != *ty {
                        self.error("array elements must have the same type", items[index].span);
                        unified = Type::Error;
                    }
                }
                Type::Array(Box::new(unified))
            }
            ExprKind::ObjectLit(fields) => {
                let mut object = BTreeMap::new();
                for field in fields {
                    object.insert(field.name.clone(), self.infer_expr(&field.value));
                }
                Type::Object(object)
            }
            ExprKind::Paren(inner) => self.infer_expr(inner),
        };
        self.types.insert(expr.span, ty.clone());
        ty
    }

    /// Check identifier, property and element assignment targets alike.
    pub(super) fn check_assign_target(&mut self, target: &Expr, actual: &Type) {
        match &target.kind {
            ExprKind::Ident(name) => {
                match self.symbols.lookup(name).map(|symbol| symbol.ty.clone()) {
                    Some(expected) => self.check_assignment(&expected, actual, target.span),
                    None => self.error(format!("unknown identifier '{name}'"), target.span),
                }
            }
            ExprKind::Member {
                object,
                property,
                optional,
            } => {
                if self.reject_optional_target(*optional, target.span) {
                    return;
                }
                let object_ty = resolve_named_type(&self.infer_expr(object), &self.aliases);
                if let Some(expected) = object_field(&object_ty, property, &self.aliases) {
                    self.check_assignment(&expected, actual, target.span);
                    return;
                }
                match object_ty {
                    Type::Object(_) | Type::ClassInstance { .. } | Type::Intersection(_) => {
                        self.error(format!("property '{property}' does not exist"), target.span)
                    }
                    Type::Error | Type::Unknown => {}
                    other => self.error(
                        format!("assignment requires an object, found '{}'", other.display()),
                        target.span,
                    ),
                }
            }
            ExprKind::Index {
                object,
                index,
                optional,
            } => {
                if self.reject_optional_target(*optional, target.span) {
                    return;
                }
                let object_ty = resolve_named_type(&self.infer_expr(object), &self.aliases);
                let index_ty = self.infer_expr(index);
                if !matches!(index_ty, Type::Number | Type::Unknown | Type::Error) {
                    self.error("array index must be a number", index.span);
                }
                match object_ty {
                    Type::Array(element) => self.check_assignment(&element, actual, target.span),
                    Type::Error | Type::Unknown => {}
                    other => self.error(
                        format!("cannot index a value of type '{}'", other.display()),
                        target.span,
                    ),
                }
            }
            _ => self.error("invalid assignment target", target.span),
        }
    }

    pub(super) fn check_assignment(&mut self, expected: &Type, actual: &Type, span: Span) {
        if !is_assignable(expected, actual, &self.aliases) {
            let expected = resolve_named_type(expected, &self.aliases);
            self.error(
                format!(
                    "cannot assign '{}' to '{}'",
                    actual.display(),
                    expected.display()
                ),
                span,
            );
        }
    }

    pub(super) fn infer_binary(
        &mut self,
        op: BinaryOp,
        lhs: &Type,
        rhs: &Type,
        span: Span,
    ) -> Type {
        if let Some(ty) = self.infer_bigint_binary(op, lhs, rhs, span) {
            return ty;
        }
        match op {
            BinaryOp::Add if matches!(lhs, Type::String) || matches!(rhs, Type::String) => {
                let coercible = |ty: &Type| {
                    matches!(
                        ty,
                        Type::String | Type::Number | Type::BigInt | Type::Unknown | Type::Error
                    )
                };
                if !coercible(lhs) || !coercible(rhs) {
                    self.error(
                        "string concatenation requires a string, number or bigint",
                        span,
                    );
                    Type::Error
                } else {
                    Type::String
                }
            }
            BinaryOp::Add
            | BinaryOp::Sub
            | BinaryOp::Mul
            | BinaryOp::Div
            | BinaryOp::Mod
            | BinaryOp::Pow => {
                if !matches!(lhs, Type::Number | Type::Unknown | Type::Error)
                    || !matches!(rhs, Type::Number | Type::Unknown | Type::Error)
                {
                    self.error("arithmetic operator expects numbers", span);
                    Type::Error
                } else {
                    Type::Number
                }
            }
            BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
                let numeric = matches!(lhs, Type::Number | Type::Unknown | Type::Error)
                    && matches!(rhs, Type::Number | Type::Unknown | Type::Error);
                let strings = matches!(lhs, Type::String) && matches!(rhs, Type::String);
                if numeric || strings {
                    Type::Boolean
                } else {
                    self.error("comparison requires two numbers or two strings", span);
                    Type::Error
                }
            }
            BinaryOp::Eq
            | BinaryOp::StrictEq
            | BinaryOp::NotEq
            | BinaryOp::StrictNotEq
            | BinaryOp::And
            | BinaryOp::Or => Type::Boolean,
        }
    }
}

impl<'a> Checker<'a> {
    /// `Math.max/min/abs/floor/ceil/round/sqrt/pow`: all take numbers and
    /// return a number; `max`/`min` are variadic (including zero arguments).
    fn infer_math_call(&mut self, property: &str, args: &[Expr], span: Span) -> Type {
        let expected = if property == "pow" { 2 } else { 1 };
        let variadic = matches!(property, "max" | "min");
        if !variadic && args.len() != expected {
            self.error(
                format!("expected {expected} arguments, found {}", args.len()),
                span,
            );
        }
        for arg in args {
            let ty = self.infer_expr(arg);
            if !is_assignable(&Type::Number, &ty, &self.aliases) {
                self.error(
                    format!(
                        "Math.{property} arguments must be numbers, found '{}'",
                        ty.display()
                    ),
                    arg.span,
                );
            }
        }
        Type::Number
    }

    /// `Promise.resolve(v)` / `Promise.resolve()`: adopts `v`'s type (or
    /// flattens an existing promise, as in JavaScript).
    fn infer_promise_resolve(&mut self, args: &[Expr], span: Span) -> Type {
        if args.len() > 1 {
            self.error(
                format!("expected at most 1 arguments, found {}", args.len()),
                span,
            );
            for arg in args {
                self.infer_expr(arg);
            }
            return Type::Promise(Box::new(Type::Unknown));
        }
        match args.first() {
            None => Type::Promise(Box::new(Type::Undefined)),
            Some(arg) => {
                let ty = resolve_named_type(&self.infer_expr(arg), &self.aliases);
                match ty {
                    Type::Promise(_) => ty,
                    other => Type::Promise(Box::new(other)),
                }
            }
        }
    }

    /// `p.then(cb)` / `p.catch(cb)` on a promise of `inner`. Promises here
    /// never reject, so `catch` passes `p` through unchanged (the callback
    /// is type-checked but not called); `then` unwraps one promise level
    /// from the callback's return, matching JavaScript flattening.
    fn infer_promise_method(
        &mut self,
        property: &str,
        inner: &Type,
        args: &[Expr],
        span: Span,
    ) -> Type {
        if args.len() != 1 {
            self.error(format!("expected 1 arguments, found {}", args.len()), span);
            for arg in args {
                self.infer_expr(arg);
            }
            return Type::Promise(Box::new(Type::Unknown));
        }
        let arg = &args[0];
        let cb_ty = resolve_named_type(&self.infer_expr(arg), &self.aliases);
        let Type::Function { params, ret } = cb_ty.clone() else {
            if !matches!(cb_ty, Type::Error | Type::Unknown) {
                self.error(
                    format!(
                        "{property}() requires a function, found '{}'",
                        cb_ty.display()
                    ),
                    arg.span,
                );
            }
            return Type::Promise(Box::new(Type::Unknown));
        };
        if property == "catch" {
            return Type::Promise(Box::new(inner.clone()));
        }
        if let Some(first) = params.first() {
            if !is_assignable(first, inner, &self.aliases) {
                self.error(
                    format!(
                        "cannot assign '{}' to '{}'",
                        inner.display(),
                        first.display()
                    ),
                    arg.span,
                );
            }
        }
        match *ret {
            Type::Promise(flattened) => Type::Promise(flattened),
            other => Type::Promise(Box::new(other)),
        }
    }
}
