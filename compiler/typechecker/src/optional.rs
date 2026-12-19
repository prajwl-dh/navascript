//! Member/index inference and optional-chaining validation.

use navascript_ast::{Expr, Span};
use navascript_symbol::Type;

use super::checker::Checker;
use super::types::{object_field, resolve_named_type};

/// The non-null members of a nullable union (`T | null`), or `None` when the
/// type is not a nullable union.
fn nullable_inner(ty: &Type) -> Option<Type> {
    if let Type::Union(members) = ty {
        if members.iter().any(|member| matches!(member, Type::Null)) {
            let rest: Vec<Type> = members
                .iter()
                .filter(|member| !matches!(member, Type::Null))
                .cloned()
                .collect();
            return Some(match rest.len() {
                0 => Type::Null,
                1 => rest.into_iter().next().expect("one member"),
                _ => Type::Union(rest),
            });
        }
    }
    None
}

/// `T | undefined`: the result type of an optional access on a nullable
/// receiver (JavaScript yields `undefined` on the null path).
pub(super) fn with_undefined(ty: Type) -> Type {
    match ty {
        Type::Undefined => Type::Undefined,
        Type::Union(mut members) => {
            if !members.contains(&Type::Undefined) {
                members.push(Type::Undefined);
            }
            Type::Union(members)
        }
        other => Type::Union(vec![other, Type::Undefined]),
    }
}

impl Checker<'_> {
    pub(super) fn infer_index(
        &mut self,
        object: &Expr,
        index: &Expr,
        optional: bool,
        span: Span,
    ) -> Type {
        let resolved = resolve_named_type(&self.infer_expr(object), &self.aliases);
        // Optional access may observe a nullable receiver: unwrapping the
        // union here is what lets `?.` short-circuit instead of erroring.
        // Non-optional access on a nullable type keeps the diagnosed error.
        let nullable = optional && nullable_inner(&resolved).is_some();
        let object_ty = if nullable {
            nullable_inner(&resolved).expect("checked above")
        } else {
            resolved
        };
        let index_ty = self.infer_expr(index);
        if !matches!(index_ty, Type::Number | Type::Unknown | Type::Error) {
            self.error("array index must be a number", index.span);
        }
        let ty = match object_ty {
            Type::Array(inner) => *inner,
            Type::String => Type::String,
            Type::Error | Type::Unknown => Type::Unknown,
            other => {
                self.error(
                    format!("cannot index a value of type '{}'", other.display()),
                    span,
                );
                Type::Error
            }
        };
        if nullable {
            // Every result kind is boxable on the value path (see IR lowering).
            if matches!(ty, Type::Error | Type::Unknown) {
                ty
            } else {
                with_undefined(ty)
            }
        } else {
            self.validate_optional_result(&ty, optional, span);
            ty
        }
    }

    pub(super) fn infer_member(
        &mut self,
        object: &Expr,
        property: &str,
        optional: bool,
        span: Span,
    ) -> Type {
        let resolved = resolve_named_type(&self.infer_expr(object), &self.aliases);
        let nullable = optional && nullable_inner(&resolved).is_some();
        let object_ty = if nullable {
            nullable_inner(&resolved).expect("checked above")
        } else {
            resolved
        };
        let ty = if let Some(found) = object_field(&object_ty, property, &self.aliases) {
            found
        } else {
            match object_ty {
                Type::Object(_) | Type::ClassInstance { .. } | Type::Intersection(_) => {
                    self.error(format!("property '{property}' does not exist"), span);
                    Type::Error
                }
                Type::String | Type::Array(_) if property == "length" => Type::Number,
                Type::Error | Type::Unknown => Type::Unknown,
                other => {
                    self.error(
                        format!(
                            "property access requires an object, found '{}'",
                            other.display()
                        ),
                        span,
                    );
                    Type::Error
                }
            }
        };
        if nullable {
            if matches!(ty, Type::Error | Type::Unknown) {
                ty
            } else {
                with_undefined(ty)
            }
        } else {
            self.validate_optional_result(&ty, optional, span);
            ty
        }
    }

    pub(super) fn validate_optional_result(&mut self, ty: &Type, optional: bool, span: Span) {
        if optional
            && !matches!(
                ty,
                Type::String | Type::Array(_) | Type::Object(_) | Type::Unknown | Type::Error
            )
        {
            self.error("optional chaining requires a reference-typed result", span);
        }
    }

    pub(super) fn reject_optional_target(&mut self, optional: bool, span: Span) -> bool {
        if optional {
            self.error("cannot assign through optional chaining", span);
            true
        } else {
            false
        }
    }
}
