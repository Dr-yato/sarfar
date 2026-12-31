//! Loans: who holds a borrow of a binding, and conflicts between the
//! arguments of one call.

use super::{Checker, Mention, Mode, Taken, Taker, Touch, Want};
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
        // For each call around this point: is one of the calls nested in
        // its argument one that returns an owned value (v0.72)?
        let mut ended = vec![false; self.calls.len()];
        let mut owned_inside = false;
        for (i, cx) in self.calls.iter().enumerate().rev() {
            ended[i] = owned_inside;
            owned_inside |= !cx.returns_borrow;
        }
        for (cx, ended) in self.calls.iter_mut().zip(ended) {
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
                ended,
                to: if touch == Touch::Move {
                    self.into.clone()
                } else {
                    Taker::Other
                },
            });
        }
    }

    /// Two arguments of one call conflict when one lends `x` exclusively and the
    /// other mentions `x` at all, or one lends `x` and the other moves it.
    /// `callee` names the declared function called.
    pub(super) fn call_conflicts(
        &mut self,
        mentions: &[Mention],
        args: &[Expr],
        callee: Option<&str>,
    ) {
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
                // An assignment inside one argument while another holds a
                // loan that is still alive (v0.72): the loan was made for
                // the value as it was, an element or a field of it perhaps.
                let lent_and_written =
                    (a.touch == Touch::Write && b.touch == Touch::Shared && !b.ended)
                        || (b.touch == Touch::Write && a.touch == Touch::Shared && !a.ended);
                // The other arguments are evaluated to values of their
                // own before the callee uses its `&mut` first argument
                // (v0.72), so a read there does not overlap the loan.
                if exclusive && (taken_last(a, b) || taken_last(b, a)) {
                    continue;
                }
                if !(exclusive || lent_and_moved || lent_and_written)
                    || reported.contains(&(a.scope, a.name.as_str()))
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
                let written = a.touch == Touch::Write || b.touch == Touch::Write;
                let (message, fix) = if a.by_closure || b.by_closure {
                    (
                        format!("`{name}` is changed by a closure in this call and used again by another argument"),
                        format!("A closure that changes `{name}` must be the only use of `{name}` in the call. Copy what you need into a local first, for example `before := clone({name})`."),
                    )
                } else if written {
                    (
                        format!("`{name}` is assigned inside an argument of the call that borrows it"),
                        format!("Assign `{name}` in a statement of its own before the call, then pass the borrow."),
                    )
                } else if exclusive {
                    let fix = self.exclusive_fix(a, b, args);
                    (
                        format!(
                            "`{name}` is lent as `&mut {name}` and used again in the same call"
                        ),
                        fix,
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
                for mention in [a, b] {
                    if let Some(func) = callee {
                        self.blocked.push(Want {
                            at: b.span,
                            call: mention.span,
                            func: func.to_string(),
                            index: mention.arg,
                        });
                    }
                }
                if lent_and_moved {
                    let moved = if a.touch == Touch::Move { a } else { b };
                    let (span, to) = (moved.span, moved.to.clone());
                    self.want(b.span, &[Taken { span, to }]);
                }
            }
        }
    }

    /// The fix of `SFR-E0035` for a `&mut` loan of a binding next to
    /// another use of it in the same call: what to write, chosen so that
    /// it compiles (v0.72). When one of the two arguments is not itself a
    /// borrow of the binding, that argument is taken out of the call: a
    /// change or a read is done first in a statement of its own, with the
    /// argument as it is written; a move, or a borrow a call returns, is
    /// replaced by a copy. Two borrows written side by side keep the fix
    /// of v0.4: copy what the callee needs first.
    fn exclusive_fix(&self, a: &Mention, b: &Mention, args: &[Expr]) -> String {
        let name = &a.name;
        // Whether the mention is the argument `&name...` / `&mut name...`.
        let direct = |m: &Mention| {
            matches!(m.touch, Touch::Shared | Touch::Exclusive)
                && matches!(
                    args.get(m.arg),
                    Some(Expr::Borrow { expr, .. })
                        if place_parts(expr).is_some_and(|(root, _, _)| root == m.name)
                )
        };
        let out = match (direct(a), direct(b)) {
            (true, true) => None,
            (true, false) => Some(b),
            (false, true) => Some(a),
            // Neither is: the one that changes the value goes first.
            (false, false) if a.touch == Touch::Exclusive && b.touch != Touch::Exclusive => Some(a),
            (false, false) => Some(b),
        };
        let copy = || {
            let ty = self
                .scopes
                .get(a.scope)
                .and_then(|scope| scope.get(name.as_str()))
                .map(|slot| slot.ty.referent().clone());
            match ty {
                Some(Type::Array(elem)) if elem.is_copy() => {
                    format!("for example `first := {name}[0]`")
                }
                _ => format!("for example `before := clone({name})`, and use `before` there"),
            }
        };
        let Some(out) = out else {
            return format!("A `&mut` borrow must be the only use of `{name}` in a call. Copy what you need into a local first, {}.", copy());
        };
        let arg = args.get(out.arg);
        // A copy is what compiles where the argument moves the value,
        // passes on a borrow a call returned, or is a closure, which
        // cannot be bound without its type.
        let keeps_loan = arg.is_some_and(|arg| self.returns_borrow(arg));
        if out.touch == Touch::Move || keeps_loan || matches!(arg, Some(Expr::Lambda { .. })) {
            return format!("Next to a `&mut` borrow of `{name}`, another argument may not move `{name}` or hold a borrow of it. Copy what that argument needs into a local before the call, {}.", copy());
        }
        // A borrow has no text of its own to bind: its span may be that
        // of a method call's receiver.
        let written = arg
            .filter(|arg| !matches!(arg, Expr::Borrow { .. }))
            .and_then(|arg| self.written(arg.span()));
        let other = if std::ptr::eq(out, a) { b } else { a };
        let (local, why) = if out.touch == Touch::Exclusive && other.touch == Touch::Exclusive {
            (
                "changed",
                format!("Only one argument of a call may change `{name}`"),
            )
        } else if out.touch == Touch::Exclusive {
            (
                "changed",
                format!("Arguments are evaluated one by one before the call runs, and another argument of this call uses `{name}` next to the one that changes it"),
            )
        } else {
            (
                "value",
                format!("Next to a `&mut` borrow of `{name}`, another argument may only read `{name}` when the `&mut` borrow is the first argument or the receiver"),
            )
        };
        match written {
            Some(text) => format!("{why}. Evaluate that argument first, in a statement of its own, `{local} := {text}`, then pass `{local}`."),
            None => format!("{why}. Evaluate that argument first, in a statement of its own before the call, bind its result to a local, and pass the local."),
        }
    }

    /// The text of `span` as the program writes it, when it is on one line
    /// of the file being checked: an argument to quote in a fix. A span of
    /// an imported file, or of the prelude, has no text here.
    fn written(&self, span: Span) -> Option<String> {
        if !crate::sources::in_main_file(span.start.line) || span.start.line != span.end.line {
            return None;
        }
        let index = crate::lines::LineIndex::new(&self.source);
        let (start, end) = (index.offset(span.start)?, index.offset(span.end)?);
        let text = self.source.get(start..end)?.trim();
        (!text.is_empty() && !text.contains('\n')).then(|| text.to_string())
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

/// Whether `first` is a `&mut` loan in the first argument of a call, or
/// its receiver, and `other` only reads the same binding in a later
/// argument (v0.72): a plain read, which copies, or a shared loan that
/// ended inside a nested call that returned an owned value. The arguments
/// are all evaluated before the callee runs, so the callee's `&mut` is the
/// only way to the binding while it is used. A move, a second `&mut`, an
/// assignment, a closure that changes the binding, and a borrow that is
/// itself passed to the call are not reads of this kind.
fn taken_last(first: &Mention, other: &Mention) -> bool {
    first.touch == Touch::Exclusive
        && first.arg == 0
        && !first.by_closure
        && other.arg > 0
        && (other.touch == Touch::Read || (other.touch == Touch::Shared && other.ended))
}
