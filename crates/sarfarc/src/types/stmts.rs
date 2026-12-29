//! Statement checks: blocks, bindings, assignments, control flow, and the
//! `return` rules for borrows.

use std::collections::HashMap;

use super::currency::{Declared, Place};
use super::loop_vars::LoopHead;
use super::{Checker, Seed};
use crate::ast::*;
use crate::diagnostics::{ErrorId, MAX_DIAGNOSTICS};
use crate::pretty::expr_text;
use crate::span::Span;

/// Whether a value of type `ty` is a `Result` or has some in it: the
/// `[Result[...]]` that `map` gives for a closure that can fail, an
/// `Option` or a tuple with one (v0.92). What a struct has is not looked at.
fn holds_result(ty: &Type) -> bool {
    match ty {
        Type::Enum(name, args) => {
            name == "Result" || (name == "Option" && args.iter().any(holds_result))
        }
        Type::Tuple(types) => types.iter().any(holds_result),
        Type::Array(item) | Type::Map(_, item) => holds_result(item),
        _ => false,
    }
}

impl Checker {
    /// A statement that is a value which nothing uses (v0.92): one that does
    /// nothing at all, such as the second line of `x := a` and `- b`, or a
    /// `Result` whose `Err` would be lost without a sound.
    fn unused_value(&mut self, expr: &Expr, ty: &Type) {
        let called = matches!(
            expr,
            Expr::Call { .. }
                | Expr::Apply { .. }
                | Expr::Try { .. }
                | Expr::If { .. }
                | Expr::Match { .. }
        );
        // They are there for what they do to the map, and give what was in
        // it.
        let changes = matches!(expr, Expr::Call { callee, .. }
            if matches!(&**callee, Expr::Field { field, .. } if field == "remove" || field == "insert"));
        let dropped = holds_result(ty) && !changes;
        if (called && !dropped)
            || matches!(expr, Expr::Error { .. })
            || ty.contains_error()
            || crate::prelude::in_prelude(expr.span().start.line)
            || self.diagnostics.len() >= MAX_DIAGNOSTICS
        {
            return;
        }
        let text = |expr: &Expr| {
            let text = expr_text(expr);
            crate::db::shown(text.lines().next().unwrap_or_default(), 60)
        };
        let short = text(expr);
        let whole = matches!(ty, Type::Enum(name, _) if name == "Result");
        let (message, fix) = if called && !whole {
            (
                format!("`{short}` returns `{ty}`, and nothing looks at the `Result` in it: an `Err` would be lost"),
                "Look at each: `for x in xs { save(x)? }` in place of `map(xs, ...)` stops at the first `Err` and passes it on. Where an `Err` does not matter, say so: bind the value to a name, `ignored := ...`.".to_string(),
            )
        } else if called {
            (
                format!("`{short}` returns a `Result`, and nothing looks at it: an `Err` would be lost"),
                "Pass the error on with `?` after the call, or `match` on the `Result`. Where an `Err` does not matter, say so: bind it to a name, `ignored := ...`.".to_string(),
            )
        } else {
            let fix = match expr {
                Expr::Unary { op: UnaryOp::Neg, .. } => "If it belongs to the line before, put the whole expression in `(...)`, inside which it can go over several lines: `total := (net` and in the next line `- discount)`. If not, bind the value to a name or remove the line.".to_string(),
                Expr::Binary { op: BinOp::Eq, left, right, .. } if !short.ends_with('…') => format!("`==` compares. To give `{0}` a new value write `{0} = {1}`; to check that the two are equal, `assert_eq({0}, {1})`.", text(left), text(right)),
                // One that was cut is nothing to copy.
                _ => {
                    let value = if short.ends_with('…') { "value" } else { &short };
                    format!("Use it, or remove the line. A function gives back what `return` says: `return {value}`.")
                }
            };
            (
                format!("nothing uses the value of `{short}`, so this statement does nothing"),
                fix,
            )
        };
        self.emit(
            ErrorId::UnusedValue,
            expr.span(),
            message,
            Some(fix),
            None,
            Some(ty.to_string()),
        );
    }

    pub(super) fn check_block(
        &mut self,
        block: &Block,
        ret: Option<&Type>,
        seeds: Vec<Seed>,
    ) -> bool {
        self.check_block_impl(block, ret, seeds, None).0
    }

    /// Check a block. With `value` set, the block is a branch of an `if` or
    /// `match` used as a value (v0.22): its last statement must be an
    /// expression, checked against the type in `value`, and that type is
    /// returned. Otherwise the second field is `None`.
    pub(super) fn check_block_impl(
        &mut self,
        block: &Block,
        ret: Option<&Type>,
        seeds: Vec<Seed>,
        value: Option<Option<&Type>>,
    ) -> (bool, Option<Type>) {
        let lambda_top = std::mem::take(&mut self.lambda_top);
        let guard = self.arm_guard.take();
        let branch_hint = self.branch_hint.take();
        let branch_soft = std::mem::take(&mut self.branch_soft);
        let branch_place = self.branch_place.take();
        self.scopes.push(HashMap::new());
        for seed in seeds {
            self.define(&seed.name, seed.ty, seed.mutable, seed.span);
        }
        // A `match` guard sees the arm's bindings (v0.27).
        if let Some(guard) = guard {
            self.demand(&guard, &Type::Bool, ErrorId::ConditionNotBool, "guard");
        }
        let mut always = false;
        // After `return`, `break`, or `continue` the rest of the block never runs.
        let mut stopped = false;
        let mut tail: Option<Type> = None;
        let mut has_tail = false;
        for (i, stmt) in block.stmts.iter().enumerate() {
            // A `return` or a `panic(...)` written after every path has
            // already returned (v0.72) is accepted: it can never run, and
            // nothing it says is lost. Anything else there is dead code.
            let closing = always && !stopped && self.is_closing(stmt);
            if (always || stopped) && !closing {
                self.emit(
                    ErrorId::Unreachable,
                    stmt.span(),
                    "unreachable statement",
                    Some("Remove this statement, or move it ahead of the `return`, `break`, or `continue`.".into()),
                    None,
                    None,
                );
            }
            if let (Some(expected), true, Stmt::Expr { expr, .. }) =
                (value, i + 1 == block.stmts.len(), stmt)
            {
                has_tail = true;
                // The value of a closure body whose result type is inferred
                // (v0.45): it must agree with any `return` before it, or it
                // sets the type.
                let inferring = if lambda_top { self.inferring() } else { None };
                let (ty, diverged) = match inferring {
                    Some(learned) => {
                        if learned.is_none() {
                            self.result_hint = self.closure_hint();
                        }
                        let (ty, diverged) = self.check_tail(expr, learned.as_ref());
                        if !diverged && learned.is_none() {
                            self.learn_result(&ty, expr.span());
                        }
                        (ty, diverged)
                    }
                    None => {
                        if expected.is_none() {
                            self.result_hint = branch_hint.clone();
                        }
                        // v0.75: a branch that is joined with the others.
                        self.currency_soft = branch_soft;
                        if lambda_top {
                            self.place_hint = Some(self.result_place());
                        } else {
                            self.place_hint = branch_place.clone();
                        }
                        self.check_tail(expr, expected)
                    }
                };
                always |= diverged;
                tail = (!diverged).then_some(ty);
                continue;
            }
            if self.check_stmt(stmt, ret) {
                always = true;
            }
            if matches!(stmt, Stmt::Break { .. } | Stmt::Continue { .. }) {
                stopped = true;
            }
        }
        if value.is_some() && !has_tail && !always && !stopped {
            if lambda_top {
                self.closure_without_value(block, value.flatten());
            } else {
                self.no_branch_value(block);
            }
        }
        self.scopes.pop();
        (always, tail)
    }

    /// A closure body (v0.25) that neither ends in a value nor returns.
    fn closure_without_value(&mut self, block: &Block, ret: Option<&Type>) {
        let span = block.stmts.last().map_or(block.span, Stmt::span);
        // A result type left out and not yet inferred (v0.45) has no name.
        let fix = match ret {
            Some(ret) => format!("End the body with the value it returns, of type `{ret}`, or `return` on every path."),
            None => "End the body with the value it returns, or `return` on every path.".to_string(),
        };
        self.emit(
            ErrorId::MissingReturn,
            span,
            "this closure may finish without a value",
            Some(fix),
            ret.map(Type::to_string),
            None,
        );
    }

    fn no_branch_value(&mut self, block: &Block) {
        let span = block.stmts.last().map_or(block.span, Stmt::span);
        self.emit(
            ErrorId::NoArmValue,
            span,
            "this branch of an `if` or `match` used as a value ends without a value",
            Some("End the branch with the expression it should produce, for example `{ n * 2 }`. If you meant a statement, start the line with `if` or `match`.".into()),
            None,
            None,
        );
    }

    /// The last expression of a value branch. Returns its type, and whether
    /// it is itself an `if` / `match` whose every branch leaves the function.
    fn check_tail(&mut self, expr: &Expr, expected: Option<&Type>) -> (Type, bool) {
        self.tail_ok = matches!(expr, Expr::If { .. } | Expr::Match { .. });
        self.diverged_tail = false;
        let ty = self.check_expr(expr, expected);
        self.tail_ok = false;
        (ty, std::mem::take(&mut self.diverged_tail))
    }

    pub(super) fn check_stmt(&mut self, stmt: &Stmt, ret: Option<&Type>) -> bool {
        match stmt {
            Stmt::Let {
                name,
                name_span,
                ty,
                init,
                mutable,
                ..
            } => {
                // v0.7: a local may hold a borrow (`r := &xs`, `r := first(&xs)`)
                // for the rest of its block.
                let borrow_init = matches!(init, Expr::Borrow { .. } | Expr::Call { .. });
                let bound = if let Some(ann) = ty {
                    let nested = if ann.is_ref() {
                        ann.referent().contains_ref()
                    } else {
                        ann.contains_ref()
                    };
                    if nested {
                        self.ref_outside_param(*name_span, ann, "inside a local's type");
                    }
                    self.annotation = Some(Span::new(name_span.end, init.span().start));
                    let ann = self.resolve_type(ann, *name_span);
                    self.annotation = None;
                    self.allow_borrow = borrow_init;
                    self.place_hint = Some(Place::new(
                        format!("local `{name}`"),
                        Declared::Named(name.clone()),
                    ));
                    let _ = self.check_expr(init, Some(&ann));
                    self.allow_borrow = false;
                    ann
                } else {
                    self.allow_borrow = borrow_init;
                    self.division.let_init = None;
                    self.let_name = Some(name.clone());
                    let ty = self.check_expr(init, None);
                    self.let_name = None;
                    self.allow_borrow = false;
                    // v0.75: a `mut` local without a written type is a
                    // place for any currency.
                    if *mutable {
                        self.any_currency(ty)
                    } else {
                        ty
                    }
                };
                if *mutable && bound.is_ref() {
                    self.emit(
                        ErrorId::RefOutsideParam,
                        *name_span,
                        format!("a borrow local cannot be `mut`: `{name}` holds `{bound}`"),
                        Some(format!("Drop `mut`. To borrow something else, declare a new local, for example `{name}2 := &other`.")),
                        Some("immutable binding".into()),
                        Some(bound.to_string()),
                    );
                }
                self.define(name, bound, *mutable, *name_span);
                self.bound_quotient(name, *name_span, *mutable);
                false
            }
            // `(a, b) := t` (v0.32), `(a, (b, _)) := t` (v0.37).
            Stmt::LetTuple {
                mutable,
                pattern,
                init,
                ..
            } => {
                let ty = self.check_expr(init, None);
                let mut seeds = Vec::new();
                self.check_destructure(pattern, &ty, *mutable, &mut seeds);
                for seed in seeds {
                    let ty = if seed.mutable {
                        self.any_currency(seed.ty)
                    } else {
                        seed.ty
                    };
                    self.define(&seed.name, ty, seed.mutable, seed.span);
                }
                false
            }
            Stmt::Assign {
                name,
                name_span,
                value,
                ..
            } => {
                self.check_assign(name, *name_span, value);
                false
            }
            Stmt::PlaceAssign {
                name,
                name_span,
                path,
                value,
                ..
            } => {
                self.check_place_assign(name, *name_span, path, value);
                false
            }
            Stmt::Echo { value, .. } => {
                let ty = self.check_expr(value, None);
                // v0.76: `echo` shows no secret.
                self.secret_shown(value, &ty, "`echo`");
                false
            }
            Stmt::Return { value, span, .. } => {
                // A bare `return` (v0.72) belongs to a function that
                // returns nothing; anywhere else a value is missing.
                let bare = value.is_nothing();
                if bare && (self.inferring().is_some() || ret.is_some_and(|r| !r.is_nothing())) {
                    self.bare_return(ret, *span);
                    return true;
                }
                // Inside a closure whose result type is inferred (v0.45).
                if let Some(learned) = self.inferring() {
                    self.infer_return(value, learned);
                    return true;
                }
                match ret {
                    None => {
                        self.emit(
                            ErrorId::ReturnOutside,
                            *span,
                            "`return` is only valid inside a function",
                            Some("Remove the `return`, or move this code into a function.".into()),
                            None,
                            None,
                        );
                        if !bare {
                            let _ = self.check_expr(value, None);
                        }
                    }
                    Some(expected) if expected.is_nothing() => {
                        if !bare {
                            self.return_with_value(value, *span);
                        }
                    }
                    Some(expected) if expected.is_ref() => {
                        self.allow_borrow = true;
                        self.place_hint = Some(self.result_place());
                        let actual = self.check_expr(value, Some(expected));
                        self.allow_borrow = false;
                        let want_mut = matches!(expected, Type::RefMut(_));
                        if actual != Type::Error && !self.rooted_in_param(value, want_mut) {
                            self.emit(
                                ErrorId::ReturnedBorrowOrigin,
                                value.span(),
                                "a returned borrow must point into a borrowed parameter",
                                Some("Return `&param` or `&param[i]` for a `&` or `&mut` parameter. A borrow of a local would outlive it; return an owned value (`clone(...)`) instead.".into()),
                                Some("borrow of a parameter".into()),
                                None,
                            );
                        }
                    }
                    Some(expected) => {
                        self.place_hint = Some(self.result_place());
                        let _ = self.check_expr(value, Some(expected));
                    }
                }
                true
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.demand(cond, &Type::Bool, ErrorId::ConditionNotBool, "if");
                let then_returns = self.check_block(then_branch, ret, Vec::new());
                let else_returns = match else_branch {
                    None => false,
                    Some(ElseBranch::Block(block)) => self.check_block(block, ret, Vec::new()),
                    Some(ElseBranch::If(inner)) => self.check_stmt(inner, ret),
                };
                then_returns && else_returns
            }
            Stmt::Repeat { count, body, .. } => {
                self.demand(count, &Type::Int, ErrorId::RepeatNotInt, "repeat");
                self.loops += 1;
                let _ = self.check_block(body, ret, Vec::new());
                self.loops -= 1;
                false
            }
            // `for i in a..b` (v0.28): `int` bounds, an `int` variable.
            Stmt::For {
                name,
                name_span,
                pattern,
                iter: Expr::Range { start, end, .. },
                body,
                ..
            } => {
                let _ = self.check_expr(start, Some(&Type::Int));
                let _ = self.check_expr(end, Some(&Type::Int));
                let mut seeds = vec![Seed {
                    name: name.clone(),
                    ty: Type::Int,
                    mutable: false,
                    span: *name_span,
                }];
                // `for (a, b) in 0..n` (v0.37): an `int` is not a tuple.
                if let Some(pattern) = pattern {
                    self.check_destructure(pattern, &Type::Int, false, &mut seeds);
                }
                self.note_loop(LoopHead {
                    name,
                    name_span: *name_span,
                    index: None,
                    pattern: None,
                    iter: start,
                    over: None,
                    pattern_reported: false,
                });
                self.loops += 1;
                let _ = self.check_block(body, ret, seeds);
                self.loops -= 1;
                false
            }
            Stmt::For {
                name,
                name_span,
                index,
                pattern,
                iter,
                body,
                ..
            } => {
                let mut borrowed = match iter {
                    Expr::Borrow { mutable, .. } => Some(*mutable),
                    _ => None,
                };
                self.allow_borrow = borrowed.is_some();
                let iter_ty = self.check_expr(iter, None);
                self.allow_borrow = false;
                // `for x in xs` where `xs` is a borrow, or a place inside
                // one (v0.72): nothing can be moved out of it, so the loop
                // borrows it, exactly as `for x in &xs` does. A range is
                // copied, borrowed or not.
                if borrowed.is_none()
                    && matches!(iter_ty, Type::Array(_) | Type::Map(..) | Type::Set(_))
                    && self.rooted_in_borrow(iter)
                {
                    borrowed = Some(false);
                    self.lends.insert(iter.span());
                }
                // The place a `&mut` source lends, as written, for fixes.
                let place = match iter {
                    Expr::Borrow {
                        mutable: true,
                        expr,
                        ..
                    } => crate::pretty::expr_text(expr),
                    _ => String::new(),
                };
                // An error about the whole loop was reported: the pattern
                // is not checked again.
                let mut reported = false;
                // The type of the first name of `for i, x in ...`: a position.
                let mut index_ty = Type::Int;
                let elem = match iter_ty.referent().clone() {
                    Type::Array(inner) => match borrowed {
                        Some(true) => Type::RefMut(inner),
                        Some(false) => Type::Ref(inner),
                        None => *inner,
                    },
                    // A map (v0.33): `for key in &m`, or `for key, value in &m`
                    // with the value borrowed as the map is. Over `&mut m`
                    // (v0.51), each value is a `&mut` loan of its entry.
                    Type::Map(key, value) => {
                        index_ty = *key.clone();
                        match (index.is_some(), borrowed) {
                            (true, Some(true)) => Type::RefMut(value),
                            (true, Some(false)) => Type::Ref(value),
                            (true, None) => *value,
                            // One name gives the keys (v0.33), and a loan of
                            // keys alone could change nothing.
                            (false, Some(true)) => {
                                let shown = match pattern {
                                    Some(pattern) => crate::pretty::pattern_text(pattern),
                                    None => name.clone(),
                                };
                                let key_name = if pattern.is_some() {
                                    "key"
                                } else {
                                    name.as_str()
                                };
                                self.emit(
                                    ErrorId::NotIndexable,
                                    iter.span(),
                                    format!("`for {shown} in &mut {place}` would lend only the map's keys, which cannot be changed in place"),
                                    Some(format!("Name the value too, `for {key_name}, value in &mut {place}`, to change each value in place; to read the keys, loop over `&{place}`.")),
                                    Some("two names".into()),
                                    Some("one name".into()),
                                );
                                reported = true;
                                *key
                            }
                            (false, _) => *key,
                        }
                    }
                    // A set (v0.38): its values in order; a second name gets
                    // the position, as for an array.
                    Type::Set(elem) => {
                        if borrowed == Some(true) {
                            self.emit(
                                ErrorId::NotIndexable,
                                iter.span(),
                                "a `for` loop cannot change a set's values in place: the set keeps its values in order, and a changed value could break that order",
                                Some(format!("Build a new set instead: loop over `&{place}` and `insert` each changed value into a new `mut` set, then use that set.")),
                                Some("&set".into()),
                                Some("&mut set".into()),
                            );
                            reported = true;
                            // As the loop meant it, so writes in the body
                            // are not reported a second time.
                            Type::RefMut(elem)
                        } else {
                            *elem
                        }
                    }
                    // A `range` value (v0.58): its numbers, one name, no loan.
                    Type::Range => {
                        if let Some((_, index_span)) = index {
                            self.emit(
                                ErrorId::NotIndexable,
                                *index_span,
                                "a range has no index: its numbers are the index",
                                Some(format!("Write `for {name} in ...` with one name. To count the turns too, keep a counter in a `mut` local.")),
                                Some("one name".into()),
                                Some("two names".into()),
                            );
                            reported = true;
                        } else if borrowed == Some(true) {
                            self.emit(
                                ErrorId::NotIndexable,
                                iter.span(),
                                "a `for` loop cannot change the numbers of a range in place",
                                Some(format!("Loop over `{place}` itself. To change the range, assign a new one to `{place}`.")),
                                Some(Type::Range.to_string()),
                                Some(format!("&mut {}", Type::Range)),
                            );
                            reported = true;
                        }
                        Type::Int
                    }
                    Type::Error => Type::Error,
                    other => {
                        self.emit(
                            ErrorId::NotIndexable,
                            iter.span(),
                            format!("`for` expects an array, a map, a set, or a range, found `{other}`"),
                            Some(
                                "Iterate an array, for example `for x in [1, 2, 3] { ... }`, or a range, `for i in 0..n`."
                                    .into(),
                            ),
                            Some("array or map".into()),
                            Some(other.to_string()),
                        );
                        Type::Error
                    }
                };
                // `for i, x in xs` (v0.28): `i` is the position, an `int`;
                // for a map (v0.33), the key.
                let mut seeds = Vec::new();
                if let Some((index, index_span)) = index {
                    self.types_by_span.insert(*index_span, index_ty.clone());
                    seeds.push(Seed {
                        name: index.clone(),
                        ty: index_ty,
                        mutable: false,
                        span: *index_span,
                    });
                }
                // The move checker reads the element's type from here.
                self.types_by_span.insert(*name_span, elem.clone());
                seeds.push(Seed {
                    name: name.clone(),
                    ty: elem.clone(),
                    mutable: false,
                    span: *name_span,
                });
                // `for (a, b) in xs` (v0.37): the names are copies of the
                // element's parts, also when the loop borrows `xs`, so they
                // cannot write through a `&mut` loop.
                // An error about the whole pattern: writing its names is
                // not reported again (v0.54).
                let mut pattern_reported = reported;
                if let Some(pattern) = pattern {
                    let is_map = matches!(iter_ty.referent(), Type::Map(..));
                    if borrowed == Some(true) && !reported {
                        pattern_reported = true;
                        // `.0` of a tuple, `.x` of a struct (v0.66).
                        let part = match pattern {
                            Pattern::Fields { fields, .. } => fields
                                .first()
                                .map_or("field".to_string(), |b| b.field.clone()),
                            _ => "0".to_string(),
                        };
                        let fix = match index {
                            Some((key, _)) if is_map => format!("Name the value, `for {key}, value in &mut {place}`, and write its parts with `value.{part} = ...`; or loop over `&{place}` to read copies of them."),
                            _ => format!("Name the element, `for p in &mut {place}`, and write its parts with `p.{part} = ...`; or loop over `&{place}` to read copies of them."),
                        };
                        self.emit(
                            ErrorId::MatchPattern,
                            pattern.span(),
                            "a `for` loop over `&mut` cannot take its elements apart",
                            Some(fix),
                            None,
                            None,
                        );
                    }
                    // `for (k, v) in &m` loops over keys: entries are
                    // `for k, v in &m` (v0.33).
                    let map_keys =
                        is_map && index.is_none() && matches!(pattern, Pattern::Tuple { .. });
                    if reported || (map_keys && !matches!(elem, Type::Tuple(_) | Type::Error)) {
                        if !reported {
                            pattern_reported = true;
                            self.emit(
                                ErrorId::TypeMismatch,
                                pattern.span(),
                                format!("`for` over a map gives its keys, of type `{elem}`, which are not tuples"),
                                Some("To loop over the entries, write two names without parentheses: `for key, value in &m`.".into()),
                                Some("a tuple".into()),
                                Some(elem.to_string()),
                            );
                        }
                        seeds.extend(pattern.binds().into_iter().map(|(name, span)| Seed {
                            name: name.to_string(),
                            ty: Type::Error,
                            mutable: false,
                            span,
                        }));
                    } else {
                        self.check_destructure(pattern, elem.referent(), false, &mut seeds);
                    }
                }
                self.note_loop(LoopHead {
                    name,
                    name_span: *name_span,
                    index: index.as_ref(),
                    pattern: pattern.as_ref(),
                    iter,
                    over: Some(iter_ty.referent()),
                    pattern_reported,
                });
                self.loops += 1;
                let _ = self.check_block(body, ret, seeds);
                self.loops -= 1;
                false
            }
            // A call of `panic` never returns (v0.35): it ends the block
            // like `return`.
            Stmt::Expr { expr, .. } => {
                // The one place a call that returns nothing may be (v0.72).
                self.stmt_call = true;
                let ty = self.check_expr(expr, None);
                self.stmt_call = false;
                self.unused_value(expr, &ty);
                self.is_panic_call(expr)
            }
            Stmt::Block { body, .. } => self.check_block(body, ret, Vec::new()),
            Stmt::While { cond, body, .. } => {
                self.demand(cond, &Type::Bool, ErrorId::ConditionNotBool, "while");
                self.loops += 1;
                let _ = self.check_block(body, ret, Vec::new());
                self.loops -= 1;
                false
            }
            Stmt::Match {
                subject,
                arms,
                else_arm,
                ..
            } => self.check_match(subject, arms, else_arm, ret, None),
            Stmt::Break { span } | Stmt::Continue { span } => {
                if self.loops == 0 {
                    let word = if matches!(stmt, Stmt::Break { .. }) {
                        "break"
                    } else {
                        "continue"
                    };
                    let (message, fix) = if self.value_depth > 0 {
                        (
                            format!("`{word}` cannot leave an `if` or `match` that is used as a value"),
                            "Use `if` or `match` as a statement to branch around a loop, or do the `break` / `continue` after the value is bound.".to_string(),
                        )
                    } else {
                        (
                            format!("`{word}` is only valid inside a loop"),
                            "Use it inside `while`, `for`, or `repeat`. To leave a function early, use `return`.".to_string(),
                        )
                    };
                    self.emit(
                        ErrorId::LoopControlOutside,
                        *span,
                        message,
                        Some(fix),
                        None,
                        None,
                    );
                }
                false
            }
        }
    }

    pub(super) fn check_assign(&mut self, name: &str, name_span: Span, value: &Expr) {
        self.contract_write(name, name_span);
        if self.assign_to_constant(name, name_span) {
            let _ = self.check_expr(value, None);
            return;
        }
        if let Some(binding) = self.lookup(name) {
            let target = binding.ty.referent().clone();
            match binding.ty {
                Type::Ref(_) => {
                    self.shared_write(name, name_span, binding.span);
                    let _ = self.check_expr(value, Some(&target));
                    return;
                }
                Type::RefMut(_) => {
                    self.place_hint = Some(self.binding_place(name));
                    let _ = self.check_expr(value, Some(&target));
                    return;
                }
                _ => {}
            }
            if !binding.mutable && !self.change_capture(name) {
                self.immutable(name, name_span, binding.span);
                let _ = self.check_expr(value, Some(&binding.ty));
                return;
            }
            self.place_hint = Some(self.binding_place(name));
            let _ = self.check_expr(value, Some(&binding.ty));
            return;
        }
        if self.functions.contains_key(name) {
            self.emit(
                ErrorId::ImmutableAssign,
                name_span,
                format!("`{name}` is a function and cannot be assigned"),
                Some("Call the function, or choose a different name for a `mut` binding.".into()),
                None,
                None,
            );
            let _ = self.check_expr(value, None);
            return;
        }
        self.undefined(name, name_span);
        let _ = self.check_expr(value, None);
    }

    pub(super) fn check_place_assign(
        &mut self,
        name: &str,
        name_span: Span,
        path: &[Step],
        value: &Expr,
    ) {
        self.contract_write(name, name_span);
        let constant = self.assign_to_constant(name, name_span);
        let Some(binding) = self.lookup(name) else {
            if !constant {
                self.undefined(name, name_span);
            }
            for step in path {
                if let Step::Index(index) = step {
                    let _ = self.check_expr(index, Some(&Type::Int));
                }
            }
            let _ = self.check_expr(value, None);
            return;
        };
        match binding.ty {
            Type::Ref(_) => self.shared_write(name, name_span, binding.span),
            Type::RefMut(_) => {}
            _ if !binding.mutable && !self.change_capture(name) => {
                self.immutable(name, name_span, binding.span)
            }
            _ => {}
        }
        // Walk one level per step; the value must have the innermost type.
        let mut target = binding.ty.referent().clone();
        for (depth, step) in path.iter().enumerate() {
            target = match step {
                Step::Index(index) => {
                    let _ = self.check_expr(index, Some(&Type::Int));
                    match target {
                        Type::Array(inner) => *inner,
                        Type::Error => Type::Error,
                        other => {
                            let shown = if depth == 0 {
                                format!("`{name}`")
                            } else {
                                format!("`{name}` at depth {depth}")
                            };
                            self.emit(
                                ErrorId::NotIndexable,
                                name_span,
                                format!("cannot index {shown} because it has type `{other}`"),
                                Some(
                                    "Each index in an assignment needs an array at that level."
                                        .into(),
                                ),
                                Some("array".into()),
                                Some(other.to_string()),
                            );
                            Type::Error
                        }
                    }
                }
                // A range's fields are read-only (v0.58).
                Step::Field { name: field, span }
                    if target == Type::Range && RANGE_FIELDS.contains(&field.as_str()) =>
                {
                    self.range_field_write(name, &path[..depth], field, value, *span);
                    Type::Error
                }
                Step::Field { name: field, span } => self.field_type(&target, field, *span),
            };
        }
        let expected = (target != Type::Error).then_some(target);
        // v0.75: the place as it is written, for a wrong currency.
        let mut place = name.to_string();
        for step in path {
            match step {
                Step::Index(index) => {
                    place.push_str(&format!("[{}]", crate::pretty::expr_text(index)))
                }
                Step::Field { name, .. } => place.push_str(&format!(".{name}")),
            }
        }
        self.place_hint = Some(Place::other(format!("`{place}`")));
        let _ = self.check_expr(value, expected.as_ref());
    }

    /// The type of a `mut` local declared without one, whose first value
    /// has the type `ty` (v0.75): `ty` with plain `money` for every
    /// currency it names. The local is assigned again later, and what it
    /// is first given, often a zero in some currency, says nothing about
    /// what it will hold; a program that means euros writes
    /// `mut total: money[EUR] := ...`. A type whose values do not all go
    /// freely into the plain one (it holds a function type) is kept as it
    /// is.
    fn any_currency(&self, ty: Type) -> Type {
        if !ty.has_currency() {
            return ty;
        }
        let plain = ty.without_currency();
        if self.flow(&ty, &plain) == super::currency::Flow::Free {
            plain
        } else {
            ty
        }
    }

    /// The local or the parameter `name`, as the place an assignment
    /// writes (v0.75).
    fn binding_place(&self, name: &str) -> Place {
        let is_param = self.param_scope.is_some_and(|scope| {
            (0..self.scopes.len())
                .rev()
                .find(|&i| self.scopes[i].contains_key(name))
                == Some(scope)
        });
        if is_param {
            Place::new(
                format!("parameter `{name}`"),
                Declared::Named(name.to_string()),
            )
        } else {
            Place::new(format!("local `{name}`"), Declared::Named(name.to_string()))
        }
    }

    /// What the function or the closure being checked returns, as a place
    /// (v0.75).
    pub(super) fn result_place(&self) -> Place {
        if !self.lambdas.borrow().is_empty() {
            return Place::other("the result of this closure");
        }
        match &self.current_fn {
            Some(name) => Place::new(
                format!("the result of `{}`", declared_name(name)),
                Declared::Result,
            ),
            None => Place::other("the result"),
        }
    }

    /// `SFR-E0012` for `r.start = v` (v0.58): a range does not change in
    /// place, so the fix assigns a new one to `r`, the place `name` and
    /// `steps` spell.
    fn range_field_write(
        &mut self,
        name: &str,
        steps: &[Step],
        field: &str,
        value: &Expr,
        span: Span,
    ) {
        let mut place = name.to_string();
        for step in steps {
            match step {
                Step::Index(index) => {
                    place.push_str(&format!("[{}]", crate::pretty::expr_text(index)))
                }
                Step::Field { name, .. } => place.push_str(&format!(".{name}")),
            }
        }
        let value = crate::pretty::expr_text(value);
        let new = match field {
            "start" => format!("{value}..{place}.end"),
            "end" => format!("{place}.start..{value}"),
            _ => format!("step({place}, {value})"),
        };
        self.emit(
            ErrorId::ImmutableAssign,
            span,
            format!("cannot assign to `{place}.{field}`: a range does not change in place"),
            Some(format!(
                "Assign a new range to `{place}` instead, such as `{place} = {new}`."
            )),
            None,
            None,
        );
    }

    /// `SFR-E0012` for writing `name`, declared at `declared`.
    pub(super) fn immutable(&mut self, name: &str, span: Span, declared: Span) {
        // A closure may change a `mut` local around it (v0.62), so here the
        // local itself is not `mut`.
        if self.is_capture(name) {
            self.emit(
                ErrorId::ImmutableAssign,
                span,
                format!("cannot assign to `{name}` inside this closure because `{name}` is not mutable"),
                Some(format!("Declare it with `mut {name} := ...` where it is declared. A closure passed straight to a call may then change it; one that is kept cannot (`SFR-E0088`).")),
                None,
                None,
            );
            return;
        }
        // A loop variable cannot be declared `mut` (v0.54).
        let fix = match self.loop_var_fix(name, declared) {
            Some(fix) if fix.is_empty() => return,
            Some(fix) => fix,
            None => self.declare_mut(name, declared),
        };
        self.emit(
            ErrorId::ImmutableAssign,
            span,
            format!("cannot assign to `{name}` because it is not mutable"),
            Some(fix),
            None,
            None,
        );
    }

    /// How to make `name`, bound at `declared`, one that can change (v0.81
    ///): the edit, and where it goes. A parameter and a name that
    /// a pattern binds are never `mut`: they are copied into a local.
    pub(super) fn declare_mut(&self, name: &str, declared: Span) -> String {
        // Past the cap nothing is reported, and the source is not read
        // again for each.
        if self.diagnostics.len() >= MAX_DIAGNOSTICS {
            return String::new();
        }
        match self.copied_name(name, declared) {
            // At the start of its block, not here: in a loop inside it, a
            // copy made here would start again on every round.
            Some(fresh) => format!(
                "Copy it into a `mut` local: write `mut {fresh} := clone({name})` as the first line of the block that binds `{name}`, which line {} opens, and use `{fresh}` in place of `{name}` in all of it.",
                crate::sources::local_line(declared.start.line)
            ),
            None => self.declared_mut_or_param(name, declared),
        }
    }

    /// A name for a `mut` copy of `name`, when only a copy can change: one
    /// that a pattern or a closure's parameters bind. `None` for a local
    /// that can be declared `mut`, a parameter, and a name of another file.
    pub(super) fn copied_name(&self, name: &str, declared: Span) -> Option<String> {
        let (line, column) = (declared.start.line, declared.start.column);
        let local = !crate::sources::in_main_file(line)
            || crate::declared::declaration(&self.source, line, column).is_some()
            || self.own_param(name, declared).is_some();
        (!local).then(|| self.fresh_name(name))
    }

    /// The type of `name` when it is a parameter of the function being
    /// checked, outside closures.
    fn own_param(&self, name: &str, declared: Span) -> Option<&Type> {
        self.param_scope
            .filter(|_| self.lambdas.borrow().is_empty())
            .and_then(|scope| self.scopes[scope].get(name))
            .filter(|binding| binding.span == declared)
            .map(|binding| &binding.ty)
    }

    fn declared_mut_or_param(&self, name: &str, declared: Span) -> String {
        if let Some(ty) = self.own_param(name, declared) {
            // What moves may have been meant to change for the caller.
            let caller = if ty.is_copy() || name == "self" {
                String::new()
            } else {
                format!(
                    " To change the caller's value instead, declare the parameter `{name}: &mut {ty}` and pass it as `&mut`."
                )
            };
            return format!(
                "`{name}` is a parameter, which cannot be declared `mut`. Write `mut {name} := {name}` as the first line of the function's body: it then changes a value of its own.{caller}"
            );
        }
        if !crate::sources::in_main_file(declared.start.line) {
            return format!("Declare it with `mut {name} := ...`.");
        }
        let (line, column) = (declared.start.line, declared.start.column);
        format!(
            "Declare it with `mut`: {}.",
            crate::declared::add_mut(&self.source, line, column, name)
        )
    }

    /// `SFR-E0033` for writing through `name`, declared at `declared`.
    pub(super) fn shared_write(&mut self, name: &str, span: Span, declared: Span) {
        let fix = self.loop_borrow_fix(name, declared).unwrap_or_else(|| format!(
            "Take the parameter as `&mut ...` and pass `&mut ...` at the call, or work on `clone({name})`."
        ));
        self.emit(
            ErrorId::BorrowMutability,
            span,
            format!("cannot assign through `{name}` because it is a shared borrow"),
            Some(fix),
            Some("&mut".into()),
            Some("&".into()),
        );
    }

    /// A statement that only leaves the function: a `return`, or a call
    /// of `panic` (v0.72).
    fn is_closing(&self, stmt: &Stmt) -> bool {
        match stmt {
            Stmt::Return { .. } => true,
            Stmt::Expr { expr, .. } => self.is_panic_call(expr),
            _ => false,
        }
    }

    /// `SFR-E0102` (v0.72): a `return` without a value where the function,
    /// or the closure, returns one.
    fn bare_return(&mut self, ret: Option<&Type>, span: Span) {
        let in_closure = !self.lambdas.borrow().is_empty();
        let (what, fix) = match ret.filter(|_| !in_closure) {
            Some(ty) => {
                let name = self.current_fn.clone().unwrap_or_default();
                (
                    format!("`{name}` returns `{ty}`, so `return` needs a value"),
                    format!("Write `return <value>` with a value of type `{ty}`. Only a function declared without `-> {ty}` returns nothing."),
                )
            }
            None => (
                "a closure always has a value, so `return` needs one".to_string(),
                "Write `return <value>`, or end the closure's body with the value. To do something for each element without a result, use a `for` loop.".to_string(),
            ),
        };
        self.emit(
            ErrorId::ReturnValue,
            span,
            what,
            Some(fix),
            ret.map(Type::to_string),
            Some("nothing".into()),
        );
    }

    /// `SFR-E0102` (v0.72): `return value` in a function that returns
    /// nothing. The fix names the declaration that would return it.
    fn return_with_value(&mut self, value: &Expr, span: Span) {
        let ty = self.check_expr(value, None);
        let name = self.current_fn.clone().unwrap_or_default();
        let ret = if ty == Type::Error || ty.is_ref() {
            "type".to_string()
        } else {
            ty.to_string()
        };
        let declared = match self.headers.get(&name) {
            Some(header) => format!("`{header} -> {ret} {{ ... }}`"),
            None => format!("`-> {ret}` after its parameters"),
        };
        self.emit(
            ErrorId::ReturnValue,
            span,
            format!("`{name}` is declared without `->`, so it returns nothing and `return` takes no value"),
            Some(format!("Declare what it returns, {declared}, or write a bare `return`.")),
            Some("nothing".into()),
            (ty != Type::Error).then(|| ty.to_string()),
        );
    }

    /// `if` conditions and `repeat` counts use their own ids. Other mismatches
    /// stay `SFR-E0008` so existing codes are not renumbered.
    /// A call of the built-in `panic`, not a function of that name (v0.35).
    fn is_panic_call(&self, expr: &Expr) -> bool {
        let Expr::Call { callee, .. } = expr else {
            return false;
        };
        let Expr::Name { name, span } = callee.as_ref() else {
            return false;
        };
        name == "panic"
            && (crate::prelude::in_prelude(span.start.line)
                || (!self.functions.contains_key(name)
                    && !self.structs.contains_key(name)
                    && !self.enums.contains_key(name)
                    && self.lookup(name).is_none()))
    }

    pub(super) fn demand(&mut self, expr: &Expr, expected: &Type, id: ErrorId, kind: &str) {
        let actual = self.check_expr(expr, None);
        if actual == Type::Error || actual == *expected {
            return;
        }
        let place = match kind {
            "if" => "`if` condition must be `bool`",
            "while" => "`while` condition must be `bool`",
            "guard" => "a `match` guard must be `bool`",
            _ => "`repeat` count must be `int`",
        };
        self.emit(
            id,
            expr.span(),
            format!("{place}, found `{actual}`"),
            Some(format!(
                "Change this expression so it has type `{expected}`."
            )),
            Some(expected.to_string()),
            Some(actual.to_string()),
        );
    }
}
