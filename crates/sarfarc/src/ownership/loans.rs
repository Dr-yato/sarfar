//! Loans: who holds a borrow of a binding, and conflicts between the
//! arguments of one call.

use super::{Checker, Mention, Mode, Touch};
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

impl Checker<'_> {
    /// Record how the current call arguments touch `name`.
    pub(super) fn mention(&mut self, name: &str, touch: Touch, span: Span) {
        if self.calls.is_empty() {
            return;
        }
        let Some(scope) = self.resolve(name) else {
            return;
        };
        for cx in &mut self.calls {
            if scope >= cx.floor {
                continue;
            }
            cx.mentions.push(Mention {
                scope,
                name: name.to_string(),
                arg: cx.arg,
                touch,
                span,
                by_closure: self.closure_loan,
            });
        }
    }

    /// Two arguments of one call conflict when one lends `x` exclusively and the
    /// other mentions `x` at all, or one lends `x` and the other moves it.
    pub(super) fn call_conflicts(&mut self, mentions: &[Mention]) {
        let mut reported: Vec<(usize, &str)> = Vec::new();
        for (i, a) in mentions.iter().enumerate() {
            for b in &mentions[i + 1..] {
                if a.scope != b.scope || a.name != b.name || a.arg == b.arg {
                    continue;
                }
                let exclusive = a.touch == Touch::Exclusive || b.touch == Touch::Exclusive;
                let lent_and_moved = matches!(
                    (a.touch, b.touch),
                    (Touch::Shared, Touch::Move) | (Touch::Move, Touch::Shared)
                );
                if !(exclusive || lent_and_moved) || reported.contains(&(a.scope, a.name.as_str()))
                {
                    continue;
                }
                reported.push((a.scope, a.name.as_str()));
                let name = &a.name;
                // Two closures that both change `name` (v0.62).
                if a.by_closure && b.by_closure {
                    self.emit(
                        ErrorId::TwoClosuresChange,
                        b.span,
                        format!("two closures in this call both change `{name}`"),
                        Some(format!("Only one argument of a call may change `{name}`. Let one closure do both changes, or make two calls.")),
                        None,
                        Some("changed by two closures".into()),
                    );
                    continue;
                }
                let (message, fix) = if a.by_closure || b.by_closure {
                    (
                        format!("`{name}` is changed by a closure in this call and used again by another argument"),
                        format!("A closure that changes `{name}` must be the only use of `{name}` in the call. Copy what you need into a local first, for example `before := clone({name})`."),
                    )
                } else if exclusive {
                    (
                        format!("`{name}` is lent as `&mut {name}` and used again in the same call"),
                        format!("A `&mut` borrow must be the only use of `{name}` in a call. Copy what you need into a local first, for example `first := {name}[0]`."),
                    )
                } else {
                    (
                        format!("`{name}` is moved in the same call that borrows it"),
                        format!("Pass `clone({name})` instead of moving it, or make the call in two steps."),
                    )
                };
                self.emit(
                    ErrorId::BorrowConflict,
                    b.span,
                    message,
                    Some(fix),
                    None,
                    Some("borrowed".into()),
                );
            }
        }
    }

    pub(super) fn forbid_loop_borrowed(&mut self, name: &str, span: Span, action: &str) {
        let Some(holder) = self.loan_on(name, false) else {
            return;
        };
        self.emit(
            ErrorId::BorrowConflict,
            span,
            format!("cannot {action} `{name}` while {holder} borrows it"),
            Some(format!(
                "Change `{name}` after the loan ends, or work on `clone({name})` while it is borrowed."
            )),
            None,
            Some("borrowed".into()),
        );
    }

    /// Who holds a live loan of `name` (only `&mut` loans when `exclusive_only`).
    pub(super) fn loan_on(&self, name: &str, exclusive_only: bool) -> Option<String> {
        let scope = self.resolve(name)?;
        self.loop_borrows
            .iter()
            .rev()
            .find(|loan| {
                loan.scope == scope && loan.name == name && (loan.exclusive || !exclusive_only)
            })
            .map(|loan| loan.holder.clone())
    }

    /// The bindings a borrow expression lends, with whether the loan is `&mut`:
    /// the root of `&place`, or every loan passed into a borrow-returning call.
    pub(super) fn loan_roots(&self, expr: &Expr) -> Vec<(String, bool)> {
        match expr {
            Expr::Borrow { mutable, expr, .. } => place_parts(expr)
                .map(|(name, _, _)| vec![(name.to_string(), *mutable)])
                .unwrap_or_default(),
            Expr::Call { callee, args, .. } => match callee.as_ref() {
                Expr::Name { name, .. } if self.borrow_fns.contains(name) => {
                    args.iter().flat_map(|arg| self.loan_roots(arg)).collect()
                }
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// A call that returns a borrow may be read or passed on to a borrow
    /// parameter, but a non-copy result cannot be moved out of it.
    pub(super) fn borrowed_result(&mut self, callee: &Expr, span: Span, mode: Mode) {
        let Expr::Name { name, .. } = callee else {
            return;
        };
        if mode != Mode::Move || !self.borrow_fns.contains(name) {
            return;
        }
        let ty = self.ty(span);
        if ty.is_ref() || ty.is_copy() || ty == Type::Error {
            return;
        }
        self.emit(
            ErrorId::MoveOutOfBorrow,
            span,
            format!("cannot move the value that `{name}` returns, because it is borrowed"),
            Some("Read it in place, pass it straight to a `&` parameter, or wrap the call in `clone(...)` for an owned copy.".into()),
            Some(ty.to_string()),
            Some(format!("&{ty}")),
        );
    }

    pub(super) fn returns_borrow(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Call { callee, .. } => match callee.as_ref() {
                Expr::Name { name, .. } => self.borrow_fns.contains(name),
                _ => false,
            },
            _ => false,
        }
    }
}
