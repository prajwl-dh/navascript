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
                    UnaryOp::Typeof => Type::String,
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
                // Stdlib member methods and Object/JSON statics: precise
                // signatures from the receiver type (see helpers below).
                // User bindings named JSON/Object win via the lookup checks.
                if let ExprKind::Member {
                    object, property, ..
                } = &callee.kind
                {
                    let object_name = match &object.kind {
                        ExprKind::Ident(name) => Some(name.as_str()),
                        _ => None,
                    };
                    if object_name == Some("JSON")
                        && self.symbols.lookup("JSON").is_none()
                        && matches!(property.as_str(), "stringify" | "parse")
                    {
                        let result = self.infer_json_method(property, args, expr.span);
                        self.types.insert(expr.span, result.clone());
                        return result;
                    }
                    if object_name == Some("Object")
                        && self.symbols.lookup("Object").is_none()
                        && matches!(property.as_str(), "keys" | "values" | "entries")
                    {
                        let result = self.infer_object_util(property, args, expr.span);
                        self.types.insert(expr.span, result.clone());
                        return result;
                    }
                    if object_name == Some("Object")
                        && self.symbols.lookup("Object").is_none()
                        && property == "assign"
                    {
                        let result = self.infer_object_assign(args, expr.span);
                        self.types.insert(expr.span, result.clone());
                        return result;
                    }
                    if object_name == Some("Date")
                        && self.symbols.lookup("Date").is_none()
                        && property == "now"
                    {
                        self.method_arity(args, 0, 0, expr.span, "Date.now");
                        for arg in args {
                            self.infer_expr(arg);
                        }
                        self.types.insert(expr.span, Type::Number);
                        return Type::Number;
                    }
                    if object_name == Some("Array")
                        && self.symbols.lookup("Array").is_none()
                        && property == "isArray"
                    {
                        self.method_arity(args, 1, 1, expr.span, "Array.isArray");
                        for arg in args {
                            self.infer_expr(arg);
                        }
                        self.types.insert(expr.span, Type::Boolean);
                        return Type::Boolean;
                    }
                    // `String` is seeded as the conversion global; its seed
                    // span (0..0 in file 0) distinguishes it from a user
                    // binding, which keeps the statics interception.
                    let string_is_seed = match self.symbols.lookup("String") {
                        None => true,
                        Some(symbol) => {
                            symbol.span.start == 0
                                && symbol.span.end == 0
                                && symbol.span.file == navascript_ast::FileId(0)
                        }
                    };
                    if object_name == Some("String")
                        && string_is_seed
                        && matches!(property.as_str(), "fromCharCode" | "fromCodePoint")
                    {
                        for arg in args {
                            self.expect_number_arg(arg, property);
                        }
                        self.types.insert(expr.span, Type::String);
                        return Type::String;
                    }
                }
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
                            "max"
                                | "min"
                                | "abs"
                                | "floor"
                                | "ceil"
                                | "round"
                                | "sqrt"
                                | "pow"
                                | "random"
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
                // String/Array member methods: receiver-type dispatch happens
                // after the Ident-based Math/Promise intercepts above, whose
                // receivers must not be pre-inferred.
                if let ExprKind::Member {
                    object, property, ..
                } = &callee.kind
                {
                    let object_ty = resolve_named_type(&self.infer_expr(object), &self.aliases);
                    match &object_ty {
                        Type::String if is_string_method(property) => {
                            let result = self.infer_string_method(property, args, expr.span);
                            self.types.insert(expr.span, result.clone());
                            return result;
                        }
                        Type::Array(inner) if is_array_method(property) => {
                            let inner = (**inner).clone();
                            let result = self.infer_array_method(property, &inner, args, expr.span);
                            self.types.insert(expr.span, result.clone());
                            return result;
                        }
                        _ => {}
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

/// Field map for object-like types (object literals, class instances,
/// intersections of those), or `None` for non-object types.
fn object_field_map(ty: &Type) -> Option<std::collections::BTreeMap<String, Type>> {
    match ty {
        Type::Object(fields) => Some(fields.clone()),
        Type::ClassInstance { fields, .. } => Some(fields.iter().cloned().collect()),
        Type::Intersection(members) => {
            let mut merged = std::collections::BTreeMap::new();
            for member in members {
                let part = object_field_map(member)?;
                merged.extend(part);
            }
            Some(merged)
        }
        _ => None,
    }
}

impl<'a> Checker<'a> {
    /// `Math.max/min/abs/floor/ceil/round/sqrt/pow`: all take numbers and
    /// return a number; `max`/`min` are variadic (including zero arguments).
    fn infer_math_call(&mut self, property: &str, args: &[Expr], span: Span) -> Type {
        if property == "random" {
            self.method_arity(args, 0, 0, span, property);
            for arg in args {
                self.infer_expr(arg);
            }
            return Type::Number;
        }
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

pub(super) fn is_string_method(property: &str) -> bool {
    matches!(
        property,
        "toUpperCase"
            | "toLowerCase"
            | "trim"
            | "trimStart"
            | "trimEnd"
            | "includes"
            | "startsWith"
            | "endsWith"
            | "indexOf"
            | "slice"
            | "substring"
            | "repeat"
            | "padStart"
            | "padEnd"
            | "split"
            | "replace"
            | "replaceAll"
            | "charAt"
            | "concat"
    )
}

pub(super) fn is_array_method(property: &str) -> bool {
    matches!(
        property,
        "includes"
            | "indexOf"
            | "join"
            | "slice"
            | "concat"
            | "push"
            | "reverse"
            | "at"
            | "map"
            | "filter"
            | "forEach"
            | "some"
            | "every"
            | "find"
            | "reduce"
    )
}

impl<'a> Checker<'a> {
    fn method_arity(&mut self, args: &[Expr], min: usize, max: usize, span: Span, what: &str) {
        if args.len() < min || args.len() > max {
            let expected = if min == max {
                format!("expected {min} arguments")
            } else {
                format!("expected between {min} and {max} arguments")
            };
            self.error(format!("{what}: {expected}, found {}", args.len()), span);
        }
    }

    fn expect_number_arg(&mut self, arg: &Expr, what: &str) {
        let ty = self.infer_expr(arg);
        if !is_assignable(&Type::Number, &ty, &self.aliases) {
            self.error(
                format!("{what} argument must be a number, found '{}'", ty.display()),
                arg.span,
            );
        }
    }

    fn expect_string_arg(&mut self, arg: &Expr, what: &str) {
        let ty = self.infer_expr(arg);
        if !is_assignable(&Type::String, &ty, &self.aliases) {
            self.error(
                format!("{what} argument must be a string, found '{}'", ty.display()),
                arg.span,
            );
        }
    }

    /// Validate a callback argument: must be a function declaring exactly
    /// `expected` parameters. Returns (params, ret) when usable.
    fn callback_sig(
        &mut self,
        arg: &Expr,
        expected: usize,
        what: &str,
    ) -> Option<(Vec<Type>, Type)> {
        let ty = resolve_named_type(&self.infer_expr(arg), &self.aliases);
        match ty {
            Type::Function { params, ret } => {
                if params.len() != expected {
                    self.error(
                        format!(
                            "{what} callback must declare exactly {expected} parameter(s), found {}",
                            params.len()
                        ),
                        arg.span,
                    );
                }
                Some((params, *ret))
            }
            Type::Error | Type::Unknown => None,
            other => {
                self.error(
                    format!(
                        "{what} requires a function callback, found '{}'",
                        other.display()
                    ),
                    arg.span,
                );
                None
            }
        }
    }

    fn check_callback_param(&mut self, arg: &Expr, param: &Type, actual: &Type, what: &str) {
        if !is_assignable(param, actual, &self.aliases) {
            self.error(
                format!(
                    "{what} callback parameter has type '{}', cannot accept '{}'",
                    param.display(),
                    actual.display()
                ),
                arg.span,
            );
        }
    }

    fn infer_string_method(&mut self, property: &str, args: &[Expr], span: Span) -> Type {
        let what = property;
        match property {
            "toUpperCase" | "toLowerCase" | "trim" | "trimStart" | "trimEnd" => {
                self.method_arity(args, 0, 0, span, what);
                for arg in args {
                    self.infer_expr(arg);
                }
                Type::String
            }
            "includes" | "startsWith" | "endsWith" | "indexOf" => {
                self.method_arity(args, 1, 2, span, what);
                if let Some(arg) = args.first() {
                    self.expect_string_arg(arg, what);
                }
                if let Some(arg) = args.get(1) {
                    self.expect_number_arg(arg, what);
                }
                for arg in &args[2.min(args.len())..] {
                    self.infer_expr(arg);
                }
                if property == "indexOf" {
                    Type::Number
                } else {
                    Type::Boolean
                }
            }
            "slice" | "substring" => {
                self.method_arity(args, 0, 2, span, what);
                for arg in args {
                    self.expect_number_arg(arg, what);
                }
                Type::String
            }
            "repeat" | "charAt" => {
                self.method_arity(args, 1, 1, span, what);
                if let Some(arg) = args.first() {
                    self.expect_number_arg(arg, what);
                }
                Type::String
            }
            "padStart" | "padEnd" => {
                self.method_arity(args, 1, 2, span, what);
                if let Some(arg) = args.first() {
                    self.expect_number_arg(arg, what);
                }
                if let Some(arg) = args.get(1) {
                    self.expect_string_arg(arg, what);
                }
                Type::String
            }
            "split" => {
                self.method_arity(args, 1, 1, span, what);
                if let Some(arg) = args.first() {
                    self.expect_string_arg(arg, what);
                }
                Type::Array(Box::new(Type::String))
            }
            "replace" | "replaceAll" => {
                self.method_arity(args, 2, 2, span, what);
                for arg in args {
                    self.expect_string_arg(arg, what);
                }
                Type::String
            }
            "concat" => {
                for arg in args {
                    let ty = self.infer_expr(arg);
                    if !is_assignable(&Type::String, &ty, &self.aliases)
                        && !is_assignable(&Type::Number, &ty, &self.aliases)
                    {
                        self.error(
                            format!(
                                "concat arguments must be strings or numbers, found '{}'",
                                ty.display()
                            ),
                            arg.span,
                        );
                    }
                }
                Type::String
            }
            _ => Type::Error,
        }
    }

    fn infer_array_method(
        &mut self,
        property: &str,
        inner: &Type,
        args: &[Expr],
        span: Span,
    ) -> Type {
        let array_of = |ty: Type| Type::Array(Box::new(ty));
        match property {
            "includes" | "indexOf" => {
                self.method_arity(args, 1, 1, span, property);
                if let Some(arg) = args.first() {
                    let ty = self.infer_expr(arg);
                    if !is_assignable(inner, &ty, &self.aliases) {
                        self.error(
                            format!(
                                "{property} argument has type '{}', expected '{}'",
                                ty.display(),
                                inner.display()
                            ),
                            arg.span,
                        );
                    }
                }
                if property == "includes" {
                    Type::Boolean
                } else {
                    Type::Number
                }
            }
            "join" => {
                self.method_arity(args, 0, 1, span, property);
                if let Some(arg) = args.first() {
                    self.expect_string_arg(arg, property);
                }
                if matches!(
                    inner,
                    Type::Array(_) | Type::Object(_) | Type::ClassInstance { .. }
                ) {
                    self.error("join requires scalar or string elements".to_owned(), span);
                }
                Type::String
            }
            "slice" => {
                self.method_arity(args, 0, 2, span, property);
                for arg in args {
                    self.expect_number_arg(arg, property);
                }
                array_of(inner.clone())
            }
            "concat" => {
                for arg in args {
                    let ty = resolve_named_type(&self.infer_expr(arg), &self.aliases);
                    if !is_assignable(&array_of(inner.clone()), &ty, &self.aliases) {
                        self.error(
                            format!(
                                "concat argument has type '{}', expected '{}'",
                                ty.display(),
                                array_of(inner.clone()).display()
                            ),
                            arg.span,
                        );
                    }
                }
                array_of(inner.clone())
            }
            "push" => {
                self.method_arity(args, 1, 1, span, property);
                if let Some(arg) = args.first() {
                    let ty = self.infer_expr(arg);
                    if !is_assignable(inner, &ty, &self.aliases) {
                        self.error(
                            format!(
                                "push argument has type '{}', expected '{}'",
                                ty.display(),
                                inner.display()
                            ),
                            arg.span,
                        );
                    }
                }
                array_of(inner.clone())
            }
            "reverse" => {
                self.method_arity(args, 0, 0, span, property);
                for arg in args {
                    self.infer_expr(arg);
                }
                array_of(inner.clone())
            }
            "at" => {
                self.method_arity(args, 1, 1, span, property);
                if let Some(arg) = args.first() {
                    self.expect_number_arg(arg, property);
                }
                super::optional::with_undefined(inner.clone())
            }
            "map" => {
                self.method_arity(args, 1, 1, span, property);
                let Some(arg) = args.first() else {
                    return Type::Error;
                };
                match self.callback_sig(arg, 1, property) {
                    Some((params, ret)) => {
                        if let Some(first) = params.first() {
                            self.check_callback_param(arg, first, inner, property);
                        }
                        array_of(ret)
                    }
                    None => Type::Error,
                }
            }
            "filter" | "forEach" | "some" | "every" | "find" => {
                self.method_arity(args, 1, 1, span, property);
                let Some(arg) = args.first() else {
                    return Type::Error;
                };
                match self.callback_sig(arg, 1, property) {
                    Some((params, _)) => {
                        if let Some(first) = params.first() {
                            self.check_callback_param(arg, first, inner, property);
                        }
                        match property {
                            "filter" => array_of(inner.clone()),
                            "forEach" => Type::Void,
                            "find" => super::optional::with_undefined(inner.clone()),
                            _ => Type::Boolean,
                        }
                    }
                    None => Type::Error,
                }
            }
            "reduce" => {
                self.method_arity(args, 2, 2, span, property);
                let (Some(callback), Some(init)) = (args.first(), args.get(1)) else {
                    return Type::Error;
                };
                let init_ty = self.infer_expr(init);
                match self.callback_sig(callback, 2, property) {
                    Some((params, ret)) => {
                        if let Some(acc) = params.first() {
                            self.check_callback_param(callback, acc, &init_ty, property);
                        }
                        if let Some(elem) = params.get(1) {
                            self.check_callback_param(callback, elem, inner, property);
                        }
                        if !is_assignable(&init_ty, &ret, &self.aliases) {
                            self.error(
                                format!(
                                    "reduce callback returns '{}', expected '{}' (the accumulator type)",
                                    ret.display(),
                                    init_ty.display()
                                ),
                                callback.span,
                            );
                        }
                        init_ty
                    }
                    None => Type::Error,
                }
            }
            _ => Type::Error,
        }
    }

    fn infer_json_method(&mut self, property: &str, args: &[Expr], span: Span) -> Type {
        self.method_arity(args, 1, 1, span, property);
        match property {
            "stringify" => {
                for arg in args {
                    self.infer_expr(arg);
                }
                Type::String
            }
            _ => {
                if let Some(arg) = args.first() {
                    self.expect_string_arg(arg, property);
                }
                for arg in &args[1.min(args.len())..] {
                    self.infer_expr(arg);
                }
                Type::Any
            }
        }
    }

    /// `Object.assign(target, ...sources)`: sources must be assignable to
    /// the target type; the result has the target's type (a new object).
    fn infer_object_assign(&mut self, args: &[Expr], span: Span) -> Type {
        if args.is_empty() {
            self.error(
                "Object.assign: expected at least 1 arguments, found 0",
                span,
            );
            return Type::Error;
        }
        let target_ty = resolve_named_type(&self.infer_expr(&args[0]), &self.aliases);
        let object_like = matches!(
            target_ty,
            Type::Object(_)
                | Type::ClassInstance { .. }
                | Type::Intersection(_)
                | Type::Any
                | Type::Unknown
                | Type::Error
        );
        if !object_like {
            self.error(
                format!(
                    "Object.assign requires an object, found '{}'",
                    target_ty.display()
                ),
                args[0].span,
            );
            return Type::Error;
        }
        for source in &args[1..] {
            let source_ty = resolve_named_type(&self.infer_expr(source), &self.aliases);
            // Sources contribute only their overlapping fields (extra fields
            // are ignored, missing ones keep the target's values), so only
            // overlapping field types must be compatible.
            let target_fields = object_field_map(&target_ty);
            let source_fields = object_field_map(&source_ty);
            let mut compatible = true;
            if let (Some(target_fields), Some(source_fields)) = (target_fields, source_fields) {
                for (name, target_field_ty) in &target_fields {
                    if let Some(source_field_ty) = source_fields.get(name) {
                        if !is_assignable(target_field_ty, source_field_ty, &self.aliases) {
                            compatible = false;
                        }
                    }
                }
            } else if !matches!(source_ty, Type::Any | Type::Unknown | Type::Error) {
                compatible = false;
            }
            if !compatible {
                self.error(
                    format!(
                        "Object.assign source has type '{}', expected '{}'",
                        source_ty.display(),
                        target_ty.display()
                    ),
                    source.span,
                );
            }
        }
        target_ty
    }

    fn infer_object_util(&mut self, property: &str, args: &[Expr], span: Span) -> Type {
        self.method_arity(args, 1, 1, span, property);
        if let Some(arg) = args.first() {
            let ty = resolve_named_type(&self.infer_expr(arg), &self.aliases);
            let object_like = matches!(
                ty,
                Type::Object(_)
                    | Type::ClassInstance { .. }
                    | Type::Intersection(_)
                    | Type::Any
                    | Type::Unknown
                    | Type::Error
            );
            if !object_like {
                self.error(
                    format!(
                        "Object.{property} requires an object, found '{}'",
                        ty.display()
                    ),
                    arg.span,
                );
            }
        }
        match property {
            "keys" => Type::Array(Box::new(Type::String)),
            "values" => Type::Array(Box::new(Type::Any)),
            _ => Type::Array(Box::new(Type::Array(Box::new(Type::Any)))),
        }
    }
}
