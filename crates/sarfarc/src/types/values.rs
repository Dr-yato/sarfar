//! `if` and `match` used as values (v0.22).
//!
//! Each branch is a block whose last statement is an expression; that
//! expression is the branch's value. All branches have one type: the
//! annotation or argument type when there is one, otherwise the type of the
//! first branch that yields a value. A branch that ends in `return` yields
//! nothing and fits any type. `break` and `continue` cannot leave the value.

use super::{Checker, Seed};
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

/// What the branches of one `if` / `match` used as a value have agreed on.
pub(super) struct ValueCx {
    /// The type every branch must have, once known.
    pub want: Option<Type>,
    /// Branches checked so far.
    pub branches: usize,
    /// True until a branch yields a value.
    pub all_diverge: bool,
    /// A partly known type for the branches while `want` is unknown: the
    /// result hint of a closure being inferred (v0.45).
    pub hint: Option<Type>,
    /// The branches are joined (v0.75): no type was asked of them, so
    /// `want` is what the branches so far agree on, and a branch in
    /// another currency makes it plain `money`, not an error.
    pub joined: bool,
    /// Where the value of the whole expression goes (v0.75), for a
    /// diagnostic about the currency of a branch.
    pub place: Option<super::currency::Place>,
}

impl ValueCx {
    fn new(
        expected: Option<&Type>,
        hint: Option<Type>,
        soft: bool,
        place: Option<super::currency::Place>,
    ) -> Self {
        // A borrow parameter takes the value of its referent; the call
        // check then explains a missing `&`.
        let want = expected
            .map(|ty| ty.referent().clone())
            .filter(|ty| *ty != Type::Error);
        ValueCx {
            hint: if want.is_none() { hint } else { None },
            joined: soft || want.is_none(),
            place,
            want,
            branches: 0,
            all_diverge: true,
        }
    }
}

impl Checker {
    /// Check one branch. Without `value` it is a plain block. Returns true
    /// when the branch always returns.
    pub(super) fn check_branch(
        &mut self,
        block: &Block,
        ret: Option<&Type>,
        seeds: Vec<Seed>,
        value: Option<&mut ValueCx>,
    ) -> bool {
        let Some(cx) = value else {
            return self.check_block(block, ret, seeds);
        };
        // `break` / `continue` would leave values half-built on the stack.
        let outer_loops = std::mem::replace(&mut self.loops, 0);
        self.value_depth += 1;
        let want = cx.want.clone();
        if want.is_none() {
            self.branch_hint = cx.hint.clone();
        }
        self.branch_soft = cx.joined && want.is_some();
        self.branch_place = cx.place.clone();
        let (always, ty) = self.check_block_impl(block, ret, seeds, Some(want.as_ref()));
        self.branch_soft = false;
        self.branch_place = None;
        self.value_depth -= 1;
        self.loops = outer_loops;
        cx.branches += 1;
        if let Some(ty) = ty {
            cx.all_diverge = false;
            match &cx.want {
                None if ty != Type::Error => cx.want = Some(ty),
                // v0.75: a branch whose type differs in currencies only.
                Some(want) if cx.joined && ty != Type::Error && ty != *want => {
                    match self.join(want, &ty) {
                        Some(joined) => cx.want = Some(joined),
                        None => {
                            let want = want.clone();
                            let at = block.stmts.last().map_or(block.span, Stmt::span);
                            self.type_mismatch(at, &want, &ty);
                        }
                    }
                }
                _ => {}
            }
        }
        always
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn synth_if_expr(
        &mut self,
        cond: &Expr,
        then_branch: &Block,
        else_branch: &Option<Block>,
        span: Span,
        expected: Option<&Type>,
        hint: Option<Type>,
        tail_ok: bool,
        soft: bool,
        place: Option<super::currency::Place>,
    ) -> Type {
        self.demand(cond, &Type::Bool, ErrorId::ConditionNotBool, "if");
        let ret = self.current_ret.clone();
        let mut cx = ValueCx::new(expected, hint, soft, place);
        self.check_branch(then_branch, ret.as_ref(), Vec::new(), Some(&mut cx));
        match else_branch {
            Some(block) => {
                self.check_branch(block, ret.as_ref(), Vec::new(), Some(&mut cx));
            }
            None => {
                self.emit(
                    ErrorId::NoArmValue,
                    span,
                    "an `if` used as a value needs an `else` branch",
                    Some("Add `else { ... }` that produces a value of the same type. To run code only sometimes, use `if` as a statement.".into()),
                    None,
                    None,
                );
                return Type::Error;
            }
        }
        self.finish_value(cx, span, "if", tail_ok)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn synth_match_expr(
        &mut self,
        subject: &Expr,
        arms: &[MatchArm],
        else_arm: &Option<Block>,
        span: Span,
        expected: Option<&Type>,
        hint: Option<Type>,
        tail_ok: bool,
        soft: bool,
        place: Option<super::currency::Place>,
    ) -> Type {
        let ret = self.current_ret.clone();
        let mut cx = ValueCx::new(expected, hint, soft, place);
        self.check_match(subject, arms, else_arm, ret.as_ref(), Some(&mut cx));
        self.finish_value(cx, span, "match", tail_ok)
    }

    /// The type of the whole expression once every branch is checked.
    fn finish_value(&mut self, cx: ValueCx, span: Span, what: &str, tail_ok: bool) -> Type {
        if cx.branches == 0 {
            return Type::Error;
        }
        if cx.all_diverge {
            if tail_ok {
                self.diverged_tail = true;
            } else if cx.want.is_none() {
                self.emit(
                    ErrorId::NoArmValue,
                    span,
                    format!("no branch of this `{what}` produces a value; every one leaves with `return`"),
                    Some(format!("Make at least one branch end in a value, or use `{what}` as a statement.")),
                    None,
                    None,
                );
            }
        }
        cx.want.unwrap_or(Type::Error)
    }
}
