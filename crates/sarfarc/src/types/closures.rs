//! Function values (v0.25): closures, calls of function values, and
//! declared functions used as values.
//!
//! A closure `fn(params) -> type { body }` is checked like a function body
//! nested in the code around it. Names it uses from outside are its
//! captures: [`Checker::lookup`] records every binding found below the
//! closure's own scopes. A capture is copied or moved into the closure when
//! it is made, and each call starts from a fresh copy, so inside the body a
//! capture is an immutable local that may be read or moved. A borrow cannot
//! be captured (`SFR-E0060`): the closure could outlive the loan.
//! The closure a bound method stands for (v0.65, `bound_methods.rs`)
//! copies a `&self` method's receiver instead ([`Capture::copied`]), which
//! may then be a borrow.
//!
//! Since v0.62 the body may also change a capture whose outer binding is
//! `mut`: assign it, assign a part of it, or lend it as `&mut`
//! ([`Checker::change_capture`]). The capture is then marked `changed` in
//! the rewrite, and the move checker requires the closure to be passed
//! straight to a call that only calls it (`SFR-E0088`), since the closure
//! holds a `&mut` loan of the local for that call.
//!
//! The checker records each closure with its captures, each call of a
//! function value as [`Expr::Apply`], and each function used as a value as
//! [`Expr::FuncRef`] (see `method_values.rs`), in `rewrites`, so later
//! passes see them directly.
//!
//! A closure may leave out its parameter types and its result type (v0.45).
//! A left-out parameter type comes from the function type expected where
//! the closure is written ([`LambdaWant`]): a declared type, a parameter of
//! a called function, a field, a returned value. For a generic function,
//! what the other arguments have fixed so far is used, and a closure that
//! needs a type parameter nothing has fixed yet waits for the rest of the
//! arguments. A left-out result type is the expected one when that is
//! known, and otherwise inferred from the body: the first `return` value or
//! the body's value sets it, and every other one must agree. A parameter
//! type nothing gives is `SFR-E0069`. The rewrite of the closure carries
//! every type, so later passes see the inferred ones.

use std::collections::{HashMap, HashSet};

use super::generics::{substitute, unify, vars_of, Subst};
use super::results::Failure;
use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

/// A closure being checked: the index of its parameter scope, and the outer
/// bindings its body has used so far.
pub(super) struct LambdaCx {
    pub(super) floor: usize,
    pub(super) captures: Vec<(Capture, bool)>,
    /// `Some` while the result type is inferred from the body (v0.45):
    /// `Some(None)` until a `return` or the body's value sets it.
    pub(super) infer: Option<Option<Type>>,
    /// `?` operators met before the result type was known (v0.45).
    pub(super) tries: Vec<(Span, Failure)>,
    /// What the expected type knows of an inferred result type, with
    /// unknown type parameters as `Error` (v0.45).
    pub(super) hint: Option<Type>,
}

/// The function type a closure with a type left out is expected to have
/// (v0.45), as far as it is known.
pub(super) enum LambdaWant {
    /// No expected type: nothing gives a left-out parameter type.
    Nothing,
    /// A function type. A parameter or the result is `None` while it names
    /// a type parameter that is not known yet.
    Fn(FnWant),
    /// A type parameter not known yet, by name.
    Unknown(String),
    /// After a diagnostic: left-out types are the poison `Error`.
    Poison,
}

pub(super) struct FnWant {
    pub(super) params: Vec<Option<Type>>,
    pub(super) ret: Option<Type>,
    /// While `ret` is unknown: the parts of it that are known, with the
    /// type parameters that are not as `Error`, such as `Result[Error,
    /// string]` for `Result[U, E]` once `E` is known. `None` when nothing
    /// of it is known.
    pub(super) hint: Option<Type>,
    /// The expected type as shown in messages, such as `fn(int) -> U`.
    pub(super) shown: String,
}

/// `ty` with the type arguments `subst` knows, when it knows all of them.
fn known(ty: &Type, subst: &Subst) -> Option<Type> {
    vars_of(ty)
        .iter()
        .all(|v| subst.contains_key(v))
        .then(|| substitute(ty, subst))
}

/// `ty` with what `subst` knows and every other type parameter as `Error`,
/// when some part of it is known and some is not.
fn partly_known(ty: &Type, subst: &Subst) -> Option<Type> {
    let vars = vars_of(ty);
    if vars.iter().all(|v| subst.contains_key(v)) {
        return None;
    }
    let mut holes = subst.clone();
    for var in vars {
        holes.entry(var).or_insert(Type::Error);
    }
    Some(substitute(ty, &holes)).filter(|hint| *hint != Type::Error)
}

/// True for a closure with a parameter type or its result type left out.
pub(super) fn infers(expr: &Expr) -> bool {
    matches!(expr, Expr::Lambda { params, ret, .. }
        if ret.is_none() || params.iter().any(|p| p.ty.is_none()))
}

impl Checker {
    /// Record `name`, found in scope `depth` with type `ty`, as a capture of
    /// every closure being checked whose own scopes start above `depth`.
    /// Returns true when the innermost closure captures it.
    pub(super) fn note_capture(&self, name: &str, depth: usize, ty: &Type) -> bool {
        let mut lambdas = self.lambdas.borrow_mut();
        let mut captured = false;
        for cx in lambdas.iter_mut().rev() {
            if depth >= cx.floor {
                break;
            }
            captured = true;
            if !cx.captures.iter().any(|(c, _)| c.name == name) {
                cx.captures.push((
                    Capture {
                        name: name.to_string(),
                        ty: ty.clone(),
                        changed: false,
                        copied: false,
                        bound: None,
                    },
                    ty.is_ref(),
                ));
            }
        }
        captured
    }

    /// A write to `name` inside a closure that captured it (v0.62): an
    /// assignment, of the whole or a part, or a `&mut` loan. When the outer
    /// binding is `mut` (and owned: a borrow cannot be captured at all,
    /// `SFR-E0060`), the capture is marked changed in every closure that
    /// captured it, and the write is allowed: the closure will hold a `&mut`
    /// loan of the local, which the move checker confines to one call.
    /// Returns false when `name` is not a capture or the binding is not `mut`.
    pub(super) fn change_capture(&self, name: &str) -> bool {
        let Some(floor) = self.lambdas.borrow().last().map(|cx| cx.floor) else {
            return false;
        };
        let Some(depth) = (0..self.scopes.len())
            .rev()
            .find(|&i| self.scopes[i].contains_key(name))
        else {
            return false;
        };
        if depth >= floor {
            return false;
        }
        let binding = &self.scopes[depth][name];
        if !binding.mutable || binding.ty.is_ref() {
            return false;
        }
        for cx in self.lambdas.borrow_mut().iter_mut().rev() {
            if depth >= cx.floor {
                break;
            }
            for (capture, _) in &mut cx.captures {
                if capture.name == name {
                    capture.changed = true;
                }
            }
        }
        true
    }

    /// True when `name` is a capture of the closure being checked.
    pub(super) fn is_capture(&self, name: &str) -> bool {
        let Some(floor) = self.lambdas.borrow().last().map(|cx| cx.floor) else {
            return false;
        };
        (0..self.scopes.len())
            .rev()
            .find(|&i| self.scopes[i].contains_key(name))
            .is_some_and(|depth| depth < floor)
    }

    /// `fn(params) -> ret { body }`. A parameter type or the result type
    /// left out (v0.45) comes from `want`, the function type the closure is
    /// expected to have; a result type nothing gives is inferred from the
    /// body. A closure with every type written ignores `want`: the caller
    /// compares the whole type, as before v0.45.
    pub(super) fn synth_lambda(
        &mut self,
        params: &[ClosureParam],
        ret: &Option<Type>,
        body: &Block,
        span: Span,
        want: LambdaWant,
    ) -> Type {
        // The receiver of a bound method (v0.65), for this closure only.
        let bound = self.bound_capture.take();
        let mut want = want;
        if let LambdaWant::Fn(fw) = &want {
            if fw.params.len() != params.len() {
                self.closure_arity(params.len(), fw, span);
                want = LambdaWant::Poison;
            }
        }
        let mut conflict = false;
        let mut missing: Vec<&ClosureParam> = Vec::new();
        let mut param_tys = Vec::with_capacity(params.len());
        for (i, param) in params.iter().enumerate() {
            let expected = match &want {
                LambdaWant::Fn(fw) => fw.params[i].clone(),
                LambdaWant::Poison => Some(Type::Error),
                LambdaWant::Nothing | LambdaWant::Unknown(_) => None,
            };
            let ty = match &param.ty {
                Some(written) => {
                    let nested = if written.is_ref() {
                        written.referent().contains_ref()
                    } else {
                        written.contains_ref()
                    };
                    if nested {
                        self.ref_outside_param(param.span, written, "inside another type");
                    }
                    let ty = self.resolve_type(written, param.span);
                    if let (LambdaWant::Fn(fw), Some(exp)) = (&want, &expected) {
                        // v0.75: a parameter written `money` takes every
                        // amount a `money[EUR]` parameter is given.
                        let takes = self.flow(exp, &ty) == super::currency::Flow::Free
                            // A closure the checker wrote for a bound
                            // method has names no program can write: a
                            // difference in currencies is reported for
                            // the whole value, where it is passed.
                            || (param.name.starts_with('$')
                                && exp.without_currency() == ty.without_currency());
                        if *exp != Type::Error && ty != Type::Error && ty != *exp && !takes {
                            self.param_conflict(param, &ty, exp, &fw.shown);
                            conflict = true;
                        }
                    }
                    ty
                }
                None => expected.unwrap_or_else(|| {
                    missing.push(param);
                    Type::Error
                }),
            };
            param_tys.push(ty);
        }
        if !missing.is_empty() {
            self.closure_param_unknown(params, &missing, &want);
        }
        // The result type: written, given by `want`, or inferred below.
        let known_ret = match ret {
            Some(written) => {
                if written.contains_ref() {
                    self.ref_outside_param(span, written, "as the result of a closure");
                }
                let ty = self.resolve_type(written, span);
                if let LambdaWant::Fn(FnWant {
                    ret: Some(exp),
                    shown,
                    ..
                }) = &want
                {
                    // v0.75: a result written `money[EUR]` is every
                    // amount a `money` result may be.
                    let gives = self.flow(&ty, exp) == super::currency::Flow::Free;
                    if *exp != Type::Error && ty != Type::Error && ty != *exp && !gives {
                        self.emit(
                            ErrorId::TypeMismatch,
                            span,
                            format!("this closure's result is written `{ty}`, but the expected `{shown}` returns `{exp}`"),
                            Some(format!("Write `-> {exp}`, or leave the result type out to take it from `{shown}`.")),
                            Some(exp.to_string()),
                            Some(ty.to_string()),
                        );
                        conflict = true;
                    }
                }
                Some(ty)
            }
            None => match &want {
                LambdaWant::Fn(fw) => fw.ret.clone(),
                LambdaWant::Poison => Some(Type::Error),
                LambdaWant::Nothing | LambdaWant::Unknown(_) => None,
            },
        };

        // The body is its own function: `return` and `?` leave the closure,
        // and `break` / `continue` cannot reach a loop outside it. While the
        // result type is inferred, `current_ret` holds a placeholder that
        // `return` and `?` never read: they ask the closure (v0.45).
        let placeholder = known_ret.clone().unwrap_or(Type::Error);
        let outer_ret = self.current_ret.replace(placeholder.clone());
        let outer_params = self.param_scope.take();
        let outer_loops = std::mem::take(&mut self.loops);
        let outer_values = std::mem::take(&mut self.value_depth);
        self.scopes.push(HashMap::new());
        let floor = self.scopes.len() - 1;
        self.lambdas.borrow_mut().push(LambdaCx {
            floor,
            captures: Vec::new(),
            infer: known_ret.is_none().then_some(None),
            tries: Vec::new(),
            hint: match &want {
                LambdaWant::Fn(fw) if known_ret.is_none() => fw.hint.clone(),
                _ => None,
            },
        });
        for (param, ty) in params.iter().zip(&param_tys) {
            self.define(&param.name, ty.clone(), false, param.name_span);
            // Hover shows a parameter's type, inferred or written.
            if *ty != Type::Error {
                self.types_by_span.insert(param.name_span, ty.clone());
            }
        }
        self.param_scope = Some(floor);
        self.lambda_top = true;
        let _ = self.check_block_impl(
            body,
            Some(&placeholder),
            Vec::new(),
            Some(known_ret.as_ref()),
        );
        self.lambda_top = false;
        let cx = self.lambdas.borrow_mut().pop();
        self.scopes.pop();
        self.param_scope = outer_params;
        self.loops = outer_loops;
        self.value_depth = outer_values;
        self.current_ret = outer_ret;

        let (captured, inferred, tries) = match cx {
            Some(cx) => (cx.captures, cx.infer.flatten(), cx.tries),
            None => (Vec::new(), None, Vec::new()),
        };
        let ret_ty = known_ret.or(inferred).unwrap_or(Type::Error);
        // `?` inside a closure whose result type was still unknown there.
        if ret_ty != Type::Error {
            for (at, failure) in &tries {
                self.check_try_fit(*at, failure, &ret_ty);
            }
        }
        let mut captures = Vec::new();
        for (mut capture, is_ref) in captured {
            if let Some(bound) = bound.as_ref().filter(|b| b.root == capture.name) {
                capture.copied = bound.copied;
                capture.bound = Some((bound.text.clone(), bound.call.clone()));
                // A `&self` method's receiver is copied, so it may be a
                // borrow; by value or `&mut`, a borrow cannot be held.
                if is_ref && !bound.copied {
                    self.emit(
                        ErrorId::InvalidCapture,
                        span,
                        format!(
                            "the bound method `{}` would hold `{}`, a borrow (`{}`), which it cannot keep",
                            bound.text, capture.name, capture.ty
                        ),
                        Some(format!(
                            "Its `self` is not `&`, so the value would move or change what `{}` lends, and could outlive the loan. Call the method where it is needed instead: `{}`.",
                            capture.name, bound.call
                        )),
                        Some("owned value".into()),
                        Some(capture.ty.to_string()),
                    );
                }
                captures.push(capture);
                continue;
            }
            if is_ref {
                self.emit(
                    ErrorId::InvalidCapture,
                    span,
                    format!(
                        "this closure uses `{}`, a borrow (`{}`), which it cannot keep",
                        capture.name, capture.ty
                    ),
                    Some(if self.contract.is_some() {
                        // A clause has no statement to copy it in (v0.74).
                        format!(
                            "A closure may outlive the loan, and a contract clause cannot declare a local to copy `{0}` into. Declare a function that takes `&{0}` and makes this check, and call it in the clause with `&{0}`.",
                            capture.name
                        )
                    } else if capture.ty.referent().is_copy() {
                        // A `string` (v0.68) or `int` is copied out of
                        // its borrow without `clone`.
                        format!(
                            "A closure may outlive the loan. Copy what it needs into a local first, for example `copy := {}`, and use that.",
                            capture.name
                        )
                    } else {
                        format!(
                            "A closure may outlive the loan. Copy what it needs into a local first, for example `copy := clone({})`, and use that.",
                            capture.name
                        )
                    }),
                    Some("owned value".into()),
                    Some(capture.ty.to_string()),
                );
            }
            captures.push(capture);
        }
        // Later passes see every type: written ones as written, inferred
        // ones as the checker found them (v0.45).
        let filled: Vec<ClosureParam> = params
            .iter()
            .zip(&param_tys)
            .map(|(param, ty)| ClosureParam {
                ty: Some(param.ty.clone().unwrap_or_else(|| ty.clone())),
                ..param.clone()
            })
            .collect();
        let keep_body = self.lambda_written;
        self.rewrites.insert(
            span,
            Expr::Lambda {
                params: filled,
                ret: Some(ret.clone().unwrap_or_else(|| ret_ty.clone())),
                // The body of a closure of the source is the one written:
                // the rewriter keeps it (limits), so none is copied here.
                // One the checker wrote itself has no other place.
                body: if keep_body {
                    body.clone()
                } else {
                    Block {
                        stmts: Vec::new(),
                        span: body.span,
                    }
                },
                captures,
                span,
            },
        );
        if conflict || param_tys.contains(&Type::Error) || ret_ty == Type::Error {
            return Type::Error;
        }
        Type::Fn(param_tys, Box::new(ret_ty))
    }

    /// What a closure with a type left out is expected to be, from the
    /// expected type of the place it is in (v0.45). A type that is not a
    /// function type is `SFR-E0008` here, since the closure's own type is
    /// not known yet to compare.
    pub(super) fn lambda_want(&mut self, expected: Option<&Type>, span: Span) -> LambdaWant {
        match expected.map(Type::referent) {
            None => LambdaWant::Nothing,
            Some(Type::Error) => LambdaWant::Poison,
            Some(Type::Fn(params, ret)) => LambdaWant::Fn(FnWant {
                params: params.iter().cloned().map(Some).collect(),
                ret: Some((**ret).clone()),
                hint: None,
                shown: Type::Fn(params.clone(), ret.clone()).to_string(),
            }),
            Some(other) => {
                let other = other.clone();
                self.emit(
                    ErrorId::TypeMismatch,
                    span,
                    format!("type mismatch: expected `{other}`, found a closure"),
                    Some(format!(
                        "A closure is a function value. Use a value of type `{other}` here."
                    )),
                    Some(other.to_string()),
                    Some("closure".into()),
                );
                LambdaWant::Poison
            }
        }
    }

    /// A closure with a type left out, checked against `pattern`, a
    /// parameter type of a generic function or struct that may still name
    /// type parameters `subst` does not know (v0.45). Written parameter and
    /// result types are learned first, so `fn(a: int, b)` against
    /// `fn(T, T) -> bool` gives `b` the type `int`. A result type that
    /// names an unknown type parameter is inferred from the body, then
    /// learned. Returns false after a mismatch, which has been reported.
    pub(super) fn check_lambda_against(
        &mut self,
        value: &Expr,
        pattern: &Type,
        subst: &mut Subst,
    ) -> bool {
        let Expr::Lambda {
            params,
            ret,
            body,
            span,
            ..
        } = value
        else {
            return false;
        };
        // `synth` would have consumed these; this path does not go through it.
        self.allow_borrow = false;
        self.tail_ok = false;
        let pending = std::mem::take(&mut self.pending);
        let before: HashSet<String> = subst.keys().cloned().collect();
        if let Type::Fn(pattern_params, pattern_ret) = pattern {
            if pattern_params.len() == params.len() {
                for (param, p) in params.iter().zip(pattern_params) {
                    if let Some(written) = &param.ty {
                        self.learn_from_annotation(p, written, subst);
                    }
                }
            }
            if let Some(written) = ret {
                self.learn_from_annotation(pattern_ret, written, subst);
            }
        }
        let want = match pattern {
            Type::Fn(pattern_params, pattern_ret) => LambdaWant::Fn(FnWant {
                params: pattern_params.iter().map(|p| known(p, subst)).collect(),
                ret: known(pattern_ret, subst),
                hint: partly_known(pattern_ret, subst),
                shown: substitute(pattern, subst).to_string(),
            }),
            Type::Param(name) => match subst.get(name) {
                Some(ty) => {
                    let ty = ty.clone();
                    self.lambda_want(Some(&ty), *span)
                }
                None => LambdaWant::Unknown(name.clone()),
            },
            other => {
                let shown = substitute(other, subst);
                self.lambda_want(Some(&shown), *span)
            }
        };
        let actual = self.synth_lambda(params, ret, body, *span, want);
        if actual == Type::Error {
            self.record_type(value, &actual);
            return true;
        }
        if unify(pattern, &actual, subst) {
            self.record_type(value, &actual);
            return self.no_borrow_arguments(value, subst, &before);
        }
        // v0.75: a parameter written `money` where the pattern has
        // `money[EUR]` by now.
        self.pending = pending;
        if let Some(done) = self.check_against_currencies(value, pattern, &actual, subst, &before) {
            self.record_type(value, if done { &actual } else { &Type::Error });
            return done;
        }
        let shown = substitute(pattern, subst);
        self.type_mismatch(*span, &shown, &actual);
        self.record_type(value, &Type::Error);
        false
    }

    /// Learn type parameters from a written closure parameter or result
    /// type, when the part of the pattern it stands for still names some.
    /// A written type that does not fit learns nothing; the check of the
    /// whole closure reports it.
    fn learn_from_annotation(&mut self, pattern: &Type, written: &Type, subst: &mut Subst) {
        if vars_of(pattern).iter().all(|v| subst.contains_key(v)) {
            return;
        }
        let ty = self.resolve_type_quiet(written);
        if ty == Type::Error {
            return;
        }
        let mut trial = subst.clone();
        if unify(pattern, &ty, &mut trial) {
            *subst = trial;
        }
    }

    /// True when `arg` is a closure with a parameter type left out that
    /// `pattern` cannot give yet, because it names a type parameter no
    /// argument so far has fixed. Such a closure is checked after the other
    /// arguments (v0.45).
    pub(super) fn lambda_waits(&self, arg: &Expr, pattern: &Type, subst: &Subst) -> bool {
        let Expr::Lambda { params, .. } = arg else {
            return false;
        };
        match pattern {
            Type::Fn(pattern_params, _) => {
                pattern_params.len() == params.len()
                    && params
                        .iter()
                        .zip(pattern_params)
                        .any(|(param, p)| param.ty.is_none() && known(p, subst).is_none())
            }
            Type::Param(name) => {
                !subst.contains_key(name) && params.iter().any(|param| param.ty.is_none())
            }
            _ => false,
        }
    }

    /// Check the closures that waited for the other arguments or fields
    /// (v0.45): each as soon as `subst` fixes the parameter types it needs,
    /// since one closure's inferred result can fix another's parameters,
    /// and then any still waiting in the order written, which reports them.
    pub(super) fn check_waiting(&mut self, mut waiting: Vec<(&Expr, Type)>, subst: &mut Subst) {
        while !waiting.is_empty() {
            let next = waiting
                .iter()
                .position(|(arg, pattern)| !self.lambda_waits(arg, pattern, subst))
                .unwrap_or(0);
            let (arg, pattern) = waiting.remove(next);
            let _ = self.check_against(arg, &pattern, subst);
        }
    }

    /// The result type learned so far when the innermost closure infers its
    /// own (v0.45); `None` anywhere else.
    pub(super) fn inferring(&self) -> Option<Option<Type>> {
        self.lambdas.borrow().last().and_then(|cx| cx.infer.clone())
    }

    /// `ty`, the value of a `return` or of the body, as the inferred result
    /// type of the innermost closure: the first one sets it, and a later one
    /// must agree (`SFR-E0008`).
    pub(super) fn learn_result(&mut self, ty: &Type, span: Span) {
        if *ty == Type::Error {
            return;
        }
        let earlier = {
            let mut lambdas = self.lambdas.borrow_mut();
            match lambdas.last_mut().map(|cx| &mut cx.infer) {
                Some(Some(Some(known))) => Some(known.clone()),
                Some(Some(slot)) => {
                    *slot = Some(ty.clone());
                    None
                }
                _ => None,
            }
        };
        if let Some(earlier) = earlier {
            if earlier != *ty {
                self.type_mismatch(span, &earlier, ty);
            }
        }
    }

    /// `return value` inside a closure whose result type is inferred.
    pub(super) fn infer_return(&mut self, value: &Expr, learned: Option<Type>) {
        match learned {
            Some(ty) => {
                let _ = self.check_expr(value, Some(&ty));
            }
            None => {
                self.result_hint = self.closure_hint();
                let ty = self.check_expr(value, None);
                self.learn_result(&ty, value.span());
            }
        }
    }

    /// The result hint of the innermost closure, if it has one.
    pub(super) fn closure_hint(&self) -> Option<Type> {
        self.lambdas.borrow().last().and_then(|cx| cx.hint.clone())
    }

    /// `?` inside a closure whose result type is not known yet: checked
    /// once the body has given it.
    pub(super) fn defer_try(&mut self, span: Span, failure: Failure) {
        if let Some(cx) = self.lambdas.borrow_mut().last_mut() {
            cx.tries.push((span, failure));
        }
    }

    /// `SFR-E0009`: the closure's parameters are not one per parameter of
    /// the function type expected there.
    fn closure_arity(&mut self, count: usize, want: &FnWant, span: Span) {
        let wanted = want.params.len();
        self.emit(
            ErrorId::Arity,
            span,
            format!(
                "this closure takes {count} parameter(s), but the expected `{}` takes {wanted}",
                want.shown
            ),
            Some(format!(
                "Give the closure {wanted} parameter(s), one for each in `{}`.",
                want.shown
            )),
            None,
            None,
        );
    }

    /// `SFR-E0008`: a written parameter type that is not the one the
    /// expected function type gives.
    fn param_conflict(
        &mut self,
        param: &ClosureParam,
        written: &Type,
        expected: &Type,
        shown: &str,
    ) {
        self.emit(
            ErrorId::TypeMismatch,
            param.span,
            format!(
                "closure parameter `{}` is written `{written}`, but the expected `{shown}` gives it `{expected}`",
                param.name
            ),
            Some(format!(
                "Write `{}: {expected}`, or leave the type out to take it from `{shown}`.",
                param.name
            )),
            Some(expected.to_string()),
            Some(written.to_string()),
        );
    }

    /// `SFR-E0069`: parameter types left out that nothing gives.
    fn closure_param_unknown(
        &mut self,
        params: &[ClosureParam],
        missing: &[&ClosureParam],
        want: &LambdaWant,
    ) {
        let names: Vec<String> = missing.iter().map(|p| format!("`{}`", p.name)).collect();
        let what = if names.len() == 1 {
            format!("the type of closure parameter {}", names[0])
        } else {
            format!("the types of closure parameters {}", names.join(", "))
        };
        let example: Vec<String> = params
            .iter()
            .map(|p| match &p.ty {
                Some(ty) => format!("{}: {ty}", p.name),
                None => format!("{}: int", p.name),
            })
            .collect();
        let example = format!("fn({})", example.join(", "));
        let (message, fix, expected) = match want {
            LambdaWant::Fn(fw) => (
                format!("cannot infer {what}: the expected `{}` does not fix it here", fw.shown),
                format!("Write the type, for example `{example}`, with the type you mean, or pass an argument that fixes the type parameter."),
                Some(fw.shown.clone()),
            ),
            LambdaWant::Unknown(shown) => (
                format!("cannot infer {what}: the expected type `{shown}` is not known here"),
                format!("Write the type, for example `{example}`, with the type you mean."),
                Some(shown.clone()),
            ),
            _ => (
                format!("cannot infer {what}: no function type is expected here"),
                format!("Write the type, for example `{example}`, with the type you mean, or give the binding a function type, as in `f: fn(int) -> int := fn(x) {{ ... }}`."),
                None,
            ),
        };
        let span = missing.first().map_or(Span::point(1, 1), |p| p.name_span);
        self.emit(
            ErrorId::ClosureInference,
            span,
            message,
            Some(fix),
            expected,
            None,
        );
    }

    /// A call of a function value: `f(x)` for a local `f`, `make()(x)`,
    /// `fs[0](x)`, or `b.on_press(x)` for a field.
    pub(super) fn synth_apply(&mut self, callee: &Expr, args: &[Expr], span: Span) -> Type {
        let callee_ty = self.check_expr(callee, None);
        let (params, ret) = match callee_ty.referent() {
            Type::Fn(params, ret) => (params.clone(), (**ret).clone()),
            Type::Error => {
                self.check_args_loose(args);
                return Type::Error;
            }
            other => {
                let other = other.clone();
                self.emit(
                    ErrorId::NotAFunction,
                    callee.span(),
                    format!("a value of type `{other}` cannot be called"),
                    Some(
                        "Only functions and values of a `fn(...) -> ...` type can be called."
                            .into(),
                    ),
                    Some("fn(...) -> ...".into()),
                    Some(other.to_string()),
                );
                self.check_args_loose(args);
                return Type::Error;
            }
        };
        if args.len() != params.len() {
            self.emit(
                ErrorId::Arity,
                span,
                format!(
                    "this `{callee_ty}` value expects {} argument(s), found {}",
                    params.len(),
                    args.len()
                ),
                Some(format!("Call it with {} argument(s).", params.len())),
                None,
                None,
            );
        }
        for (i, arg) in args.iter().enumerate() {
            self.allow_borrow = true;
            match params.get(i) {
                Some(param) => {
                    // A place is lent where `&T` is wanted (v0.72).
                    self.lend_arg = true;
                    // v0.75: a function value's parameters have no names.
                    self.place_hint = Some(super::currency::Place::other(format!(
                        "parameter {} of `{}`",
                        i + 1,
                        crate::pretty::expr_text(callee)
                    )));
                    let _ = self.check_expr(arg, Some(param));
                    self.lend_arg = false;
                }
                None => {
                    let _ = self.check_loose(arg);
                }
            }
            self.allow_borrow = false;
        }
        self.rewrites.insert(
            span,
            Expr::Apply {
                callee: Box::new(callee.clone()),
                args: args.to_vec(),
                span,
            },
        );
        ret
    }

    /// A built-in named where a value is expected. The fix is a closure
    /// with the built-in's own types (v0.54), of the form `expected` asks
    /// for when that is known, so it type-checks where it is pasted.
    pub(super) fn builtin_as_value(&mut self, which: Builtin, span: Span, expected: Option<&Type>) {
        let name = which.name();
        // v0.86: what a value would leave open is what a reader looks for.
        if which.is_sql() {
            return self.database_as_value(name, span);
        }
        // v0.87: and what a person is asked.
        if which.is_approval() {
            return self.approval_as_value(which, span);
        }
        let closure = super::builtins::closure_for(which, expected);
        self.emit(
            ErrorId::NotAFunction,
            span,
            format!("the built-in `{name}` cannot be used as a value"),
            Some(if which == Builtin::Reveal {
                // v0.76: the closure calls `reveal`, which its file declares.
                format!("Wrap it in a closure, for example `{closure}`, and declare `@allow(reveal)` at the top of this file.")
            } else {
                format!("Wrap it in a closure, for example `{closure}`.")
            }),
            None,
            Some("built-in function".into()),
        );
    }

    /// `==`, `!=`, `assert_eq`, and `contains` cannot compare functions,
    /// nor, since v0.56, values that hold a `dyn`.
    pub(super) fn reject_fn_compare(&mut self, span: Span, ty: &Type, what: &str) -> bool {
        if !matches!(ty, Type::Fn(..)) {
            return self.reject_dyn_compare(span, ty, what);
        }
        self.emit(
            ErrorId::TypeMismatch,
            span,
            format!("functions cannot be compared with {what}"),
            Some("Compare what the functions return instead.".into()),
            Some("a value that can be compared".into()),
            Some(ty.to_string()),
        );
        true
    }

    fn check_args_loose(&mut self, args: &[Expr]) {
        for arg in args {
            self.allow_borrow = true;
            let _ = self.check_loose(arg);
            self.allow_borrow = false;
        }
    }

    /// An argument whose parameter type is unknown after a diagnostic. A
    /// closure with a type left out gets the poison type for it instead of
    /// a second error (v0.45).
    pub(super) fn check_loose(&mut self, arg: &Expr) -> Type {
        let poison = infers(arg).then_some(Type::Error);
        self.check_expr(arg, poison.as_ref())
    }
}
