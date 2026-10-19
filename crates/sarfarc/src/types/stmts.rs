//! Statement checks: blocks, bindings, assignments, control flow, and the
//! `return` rules for borrows.

use std::collections::HashMap;

use super::{Checker, Seed};
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

impl Checker {
    pub(super) fn check_block(
        &mut self,
        block: &Block,
        ret: Option<&Type>,
        seeds: Vec<Seed>,
    ) -> bool {
        self.scopes.push(HashMap::new());
        for seed in seeds {
            self.define(&seed.name, seed.ty, seed.mutable, seed.span);
        }
        let mut always = false;
        // After `return`, `break`, or `continue` the rest of the block never runs.
        let mut stopped = false;
        for stmt in &block.stmts {
            if always || stopped {
                self.emit(
                    ErrorId::Unreachable,
                    stmt.span(),
                    "unreachable statement",
                    Some("Remove this statement, or move it ahead of the `return`, `break`, or `continue`.".into()),
                    None,
                    None,
                );
            }
            if self.check_stmt(stmt, ret) {
                always = true;
            }
            if matches!(stmt, Stmt::Break { .. } | Stmt::Continue { .. }) {
                stopped = true;
            }
        }
        self.scopes.pop();
        always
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
                    let ann = self.resolve_type(ann, *name_span);
                    self.allow_borrow = borrow_init;
                    let _ = self.check_expr(init, Some(&ann));
                    self.allow_borrow = false;
                    ann
                } else {
                    self.allow_borrow = borrow_init;
                    let ty = self.check_expr(init, None);
                    self.allow_borrow = false;
                    ty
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
                let _ = self.check_expr(value, None);
                false
            }
            Stmt::Return { value, span, .. } => {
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
                        let _ = self.check_expr(value, None);
                    }
                    Some(expected) if expected.is_ref() => {
                        self.allow_borrow = true;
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
            Stmt::For {
                name,
                name_span,
                iter,
                body,
                ..
            } => {
                let borrowed = match iter {
                    Expr::Borrow { mutable, .. } => Some(*mutable),
                    _ => None,
                };
                self.allow_borrow = borrowed.is_some();
                let iter_ty = self.check_expr(iter, None);
                self.allow_borrow = false;
                let elem = match iter_ty.referent().clone() {
                    Type::Array(inner) => match borrowed {
                        Some(true) => Type::RefMut(inner),
                        Some(false) => Type::Ref(inner),
                        None => *inner,
                    },
                    Type::Error => Type::Error,
                    other => {
                        self.emit(
                            ErrorId::NotIndexable,
                            iter.span(),
                            format!("`for` expects an array, found `{other}`"),
                            Some(
                                "Iterate an array, for example `for x in [1, 2, 3] { ... }`."
                                    .into(),
                            ),
                            Some("array".into()),
                            Some(other.to_string()),
                        );
                        Type::Error
                    }
                };
                self.loops += 1;
                let _ = self.check_block(
                    body,
                    ret,
                    vec![Seed {
                        name: name.clone(),
                        ty: elem,
                        mutable: false,
                        span: *name_span,
                    }],
                );
                self.loops -= 1;
                false
            }
            Stmt::Expr { expr, .. } => {
                let _ = self.check_expr(expr, None);
                false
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
            } => self.check_match(subject, arms, else_arm, ret),
            Stmt::Break { span } | Stmt::Continue { span } => {
                if self.loops == 0 {
                    let word = if matches!(stmt, Stmt::Break { .. }) {
                        "break"
                    } else {
                        "continue"
                    };
                    self.emit(
                        ErrorId::LoopControlOutside,
                        *span,
                        format!("`{word}` is only valid inside a loop"),
                        Some("Use it inside `while`, `for`, or `repeat`. To leave a function early, use `return`.".into()),
                        None,
                        None,
                    );
                }
                false
            }
        }
    }

    pub(super) fn check_assign(&mut self, name: &str, name_span: Span, value: &Expr) {
        if let Some(binding) = self.lookup(name) {
            let target = binding.ty.referent().clone();
            match binding.ty {
                Type::Ref(_) => {
                    self.shared_write(name, name_span);
                    let _ = self.check_expr(value, Some(&target));
                    return;
                }
                Type::RefMut(_) => {
                    let _ = self.check_expr(value, Some(&target));
                    return;
                }
                _ => {}
            }
            if !binding.mutable {
                self.immutable(name, name_span);
                let _ = self.check_expr(value, Some(&binding.ty));
                return;
            }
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
        let Some(binding) = self.lookup(name) else {
            self.undefined(name, name_span);
            for step in path {
                if let Step::Index(index) = step {
                    let _ = self.check_expr(index, Some(&Type::Int));
                }
            }
            let _ = self.check_expr(value, None);
            return;
        };
        match binding.ty {
            Type::Ref(_) => self.shared_write(name, name_span),
            Type::RefMut(_) => {}
            _ if !binding.mutable => self.immutable(name, name_span),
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
                Step::Field { name: field, span } => self.field_type(&target, field, *span),
            };
        }
        let expected = (target != Type::Error).then_some(target);
        let _ = self.check_expr(value, expected.as_ref());
    }

    pub(super) fn immutable(&mut self, name: &str, span: Span) {
        self.emit(
            ErrorId::ImmutableAssign,
            span,
            format!("cannot assign to `{name}` because it is not mutable"),
            Some(format!(
                "Declare it with `mut`, for example `mut {name} := ...`, then assign with `=`."
            )),
            None,
            None,
        );
    }

    pub(super) fn shared_write(&mut self, name: &str, span: Span) {
        self.emit(
            ErrorId::BorrowMutability,
            span,
            format!("cannot assign through `{name}` because it is a shared borrow"),
            Some(format!(
                "Take the parameter as `&mut ...` and pass `&mut ...` at the call, or work on `clone({name})`."
            )),
            Some("&mut".into()),
            Some("&".into()),
        );
    }

    /// `if` conditions and `repeat` counts use their own ids. Other mismatches
    /// stay `SFR-E0008` so existing codes are not renumbered.
    pub(super) fn demand(&mut self, expr: &Expr, expected: &Type, id: ErrorId, kind: &str) {
        let actual = self.check_expr(expr, None);
        if actual == Type::Error || actual == *expected {
            return;
        }
        let place = match kind {
            "if" => "`if` condition must be `bool`",
            "while" => "`while` condition must be `bool`",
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
