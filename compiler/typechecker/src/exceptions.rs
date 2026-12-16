//! Exception checking: throw targets, catch bindings and protected regions
//! (ADR-0028). Kept private behind the `check` seam.

use navascript_ast::{Block, Expr, Span, TryStmt};
use navascript_symbol::{Symbol, SymbolKind, Type};

use super::checker::Checker;
use super::types::Subst;

/// One enclosing `try` while its body is checked: either an annotated catch
/// type that constrains throws, or a collector for an unannotated binding
/// whose type is the union of everything thrown.
pub(super) enum CatchFrame {
    Typed(Type),
    Collecting(Vec<Type>),
}

/// Exception state saved when entering a new function (a named function or an
/// arrow). A handler in an enclosing function cannot catch a throw here.
pub(super) struct ExceptionContext {
    catches: Vec<CatchFrame>,
    protected: u32,
    forbidden: u32,
}

impl Checker<'_> {
    pub(super) fn suspend_exception_context(&mut self) -> ExceptionContext {
        ExceptionContext {
            catches: std::mem::take(&mut self.catch_types),
            protected: std::mem::take(&mut self.protected_depth),
            forbidden: std::mem::take(&mut self.throw_forbidden),
        }
    }

    pub(super) fn restore_exception_context(&mut self, context: ExceptionContext) {
        self.catch_types = context.catches;
        self.protected_depth = context.protected;
        self.throw_forbidden = context.forbidden;
    }

    /// `return`, `break` and `continue` cannot cross a protected region in the
    /// current lowering, so they are diagnosed rather than silently skipped.
    pub(super) fn reject_abrupt(&mut self, word: &str, span: Span) {
        if self.protected_depth > 0 {
            self.error(
                format!("{word} inside try/catch/finally is not supported"),
                span,
            );
        }
    }

    pub(super) fn check_throw(&mut self, expr: &Expr, span: Span) {
        let actual = self.infer_expr(expr);
        if self.throw_forbidden > 0 {
            self.error("throw inside catch/finally is not supported", span);
            return;
        }
        match self.catch_types.last_mut() {
            Some(CatchFrame::Typed(expected)) => {
                let expected = expected.clone();
                self.check_assignment(&expected, &actual, span);
            }
            Some(CatchFrame::Collecting(collected)) => collected.push(actual),
            None => {
                self.error(
                    "throw requires an enclosing try in the same function (cross-function unwinding is not supported)",
                    span,
                );
            }
        }
    }

    /// Check a `try`: an annotated catch type constrains every throw in the
    /// body; an unannotated (or omitted) binding instead collects the thrown
    /// types and binds their union. The resolved catch type is recorded on
    /// the statement span for IR lowering (so type aliases resolve to a
    /// concrete IR type, and the no-binding form still has a slot type).
    pub(super) fn check_try(&mut self, stmt: &TryStmt) {
        let annotated = stmt
            .catch_param
            .as_ref()
            .and_then(|param| param.ty.as_ref());
        let catch_ty = if let Some(annotation) = annotated {
            let catch_ty = self.resolve(&annotation.expr, &Subst::new(), annotation.span);
            self.catch_types.push(CatchFrame::Typed(catch_ty.clone()));
            self.check_protected_block(&stmt.body, false);
            self.catch_types.pop();
            catch_ty
        } else {
            self.catch_types.push(CatchFrame::Collecting(Vec::new()));
            self.check_protected_block(&stmt.body, false);
            let collected = match self.catch_types.pop() {
                Some(CatchFrame::Collecting(collected)) => collected,
                _ => Vec::new(),
            };
            unify_thrown(collected)
        };
        self.types.insert(stmt.span, catch_ty.clone());
        if let Some(param) = &stmt.catch_param {
            self.types.insert(param.name.span, catch_ty.clone());
        }

        self.symbols.enter_scope();
        if let Some(param) = &stmt.catch_param {
            self.symbols.insert(Symbol {
                name: param.name.name.clone(),
                kind: SymbolKind::Variable,
                ty: catch_ty,
                span: param.name.span,
            });
        }
        self.check_protected_block(&stmt.catch_body, true);
        self.symbols.leave_scope();

        if let Some(finally) = &stmt.finally_body {
            self.check_protected_block(finally, true);
        }
    }

    fn check_protected_block(&mut self, block: &Block, forbid_throw: bool) {
        if forbid_throw {
            self.throw_forbidden += 1;
        }
        self.protected_depth += 1;
        self.check_block(block, None);
        self.protected_depth -= 1;
        if forbid_throw {
            self.throw_forbidden -= 1;
        }
    }
}

/// The binding type of an unannotated catch: the deduplicated union of thrown
/// types (flattened), or `any` when nothing is thrown (the catch body is
/// then unreachable through a throw, and the slot is a tagged pointer).
fn unify_thrown(collected: Vec<Type>) -> Type {
    let mut members: Vec<Type> = Vec::new();
    for ty in collected {
        match ty {
            Type::Union(inner) => {
                for member in inner {
                    if !members.contains(&member) && member != Type::Error {
                        members.push(member);
                    }
                }
            }
            Type::Error => {}
            other => {
                if !members.contains(&other) {
                    members.push(other);
                }
            }
        }
    }
    match members.len() {
        0 => Type::Any,
        1 => members.into_iter().next().expect("one member"),
        _ => Type::Union(members),
    }
}
