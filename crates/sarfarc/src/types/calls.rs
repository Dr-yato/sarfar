//! Calls, built-ins, and borrow expressions.

use super::generics::{substitute, unify, vars_of, Subst};
use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

impl Checker {
    /// True when a returned borrow points into the caller's data: a borrow of a
    /// borrowed parameter (or an element of one), or a call to a function
    /// returning a borrow whose borrowed arguments are all rooted that way.
    pub(super) fn rooted_in_param(&self, expr: &Expr, want_mut: bool) -> bool {
        match expr {
            Expr::Borrow { expr, .. } => self.place_in_param(expr, want_mut),
            Expr::Call { .. } => {
                // A method call counts as the plain call it was rewritten to.
                let Expr::Call { callee, args, .. } = self.plain(expr) else {
                    return false;
                };
                let Expr::Name { name, .. } = callee.as_ref() else {
                    return false;
                };
                if !self.functions.get(name).is_some_and(|sig| sig.ret.is_ref()) {
                    return false;
                }
                args.iter().all(|arg| match arg {
                    Expr::Borrow { mutable, .. } => self.rooted_in_param(arg, *mutable),
                    Expr::Call { .. } => {
                        !self.returns_borrow(arg) || self.rooted_in_param(arg, false)
                    }
                    // A place lent without a written `&` (v0.72) is a
                    // shared loan like any other.
                    _ if self.lends.contains(&arg.span()) => self.place_in_param(arg, false),
                    _ => true,
                })
            }
            _ => false,
        }
    }

    /// True when the place `place` starts from a borrowed parameter of the
    /// function being checked: `&mut T`, or `&T` unless `want_mut`.
    fn place_in_param(&self, place: &Expr, want_mut: bool) -> bool {
        let Some((name, _, _)) = place_parts(place) else {
            return false;
        };
        let Some(param_scope) = self.param_scope else {
            return false;
        };
        let Some(depth) = (0..self.scopes.len())
            .rev()
            .find(|&i| self.scopes[i].contains_key(name))
        else {
            return false;
        };
        if depth != param_scope {
            return false;
        }
        match &self.scopes[depth][name].ty {
            Type::RefMut(_) => true,
            Type::Ref(_) => !want_mut,
            _ => false,
        }
    }

    pub(super) fn returns_borrow(&self, expr: &Expr) -> bool {
        self.borrow_ret(expr).is_some()
    }

    /// The `&T` / `&mut T` a call returns, when it returns a borrow. A method
    /// call already checked counts as the plain call it was rewritten to.
    pub(super) fn borrow_ret(&self, expr: &Expr) -> Option<Type> {
        match self.plain(expr) {
            Expr::Call { callee, .. } => match callee.as_ref() {
                Expr::Name { name, .. } => self
                    .functions
                    .get(name)
                    .map(|sig| sig.ret.clone())
                    .filter(Type::is_ref),
                _ => None,
            },
            _ => None,
        }
    }

    /// `expr`, or the plain call a checked method call stands for.
    pub(super) fn plain<'a>(&'a self, expr: &'a Expr) -> &'a Expr {
        match expr {
            Expr::Call { span, .. } => self.rewrites.get(span).unwrap_or(expr),
            _ => expr,
        }
    }

    /// An owned value passed where a borrow is expected. Say how to borrow it.
    pub(super) fn borrow_hint(&mut self, expr: &Expr, expected: &Type, actual: &Type) {
        let amp = if matches!(expected, Type::RefMut(_)) {
            "&mut "
        } else {
            "&"
        };
        let fix = match expr {
            // `&mut` in a contract clause would be `SFR-E0106` (v0.74).
            _ if self.contract.is_some() && amp == "&mut " => "A contract clause only reads, so it cannot call a function that takes `&mut`: lending the value would be SFR-E0106. Call a function that takes `&T` and only reads, or state the rule about values the clause can read.".to_string(),
            Expr::Name { name, .. } => format!("Borrow it: pass `{amp}{name}`."),
            _ => format!("Bind the value to a name, then pass `{amp}name`."),
        };
        self.emit(
            ErrorId::TypeMismatch,
            expr.span(),
            format!("type mismatch: expected `{expected}`, found `{actual}`"),
            Some(fix),
            Some(expected.to_string()),
            Some(actual.to_string()),
        );
    }

    pub(super) fn synth_borrow(
        &mut self,
        mutable: bool,
        inner: &Expr,
        span: Span,
        allowed: bool,
    ) -> Type {
        if !allowed {
            self.emit(
                ErrorId::BorrowPosition,
                span,
                "a borrow can only be a function argument, a `for` source, a local's initializer, or a returned value",
                Some("Pass `&name` straight into a call, for example `show(&name)`. To keep a second copy, use `clone(name)`.".into()),
                Some("call argument".into()),
                None,
            );
            let _ = self.check_expr(inner, None);
            return Type::Error;
        }
        let Some((name, _, _)) = place_parts(inner) else {
            // A `&mut` borrow needs a `mut` local to point at.
            let fix = if mutable {
                "Bind the value first, for example `mut tmp := ...`, then pass `&mut tmp`."
            } else {
                "Bind the value first, for example `tmp := ...`, then pass `&tmp`."
            };
            self.emit(
                ErrorId::BorrowPosition,
                span,
                "only a named value, or an element of one, can be borrowed",
                Some(fix.into()),
                Some("name".into()),
                None,
            );
            let _ = self.check_expr(inner, None);
            return Type::Error;
        };
        if self.lookup(name).is_none() && self.enums.contains_key(name) {
            self.emit(
                ErrorId::BorrowPosition,
                span,
                "only a named value, or part of one, can be borrowed",
                Some(
                    "Bind the variant first, for example `v := Enum.Variant`, then pass `&v`."
                        .into(),
                ),
                Some("name".into()),
                None,
            );
            let _ = self.check_expr(inner, None);
            return Type::Error;
        }
        let base = self.check_expr(inner, None);
        if base == Type::Error {
            return Type::Error;
        }
        // `&r.start` (v0.58): a range's fields are numbers it is made of,
        // not places of their own.
        if let Expr::Field { recv, field, .. } = inner {
            let of_range = self
                .types_by_span
                .get(&recv.span())
                .is_some_and(|ty| *ty.referent() == Type::Range);
            if of_range {
                let recv_text = crate::pretty::expr_text(recv);
                let amp = if mutable { "&mut " } else { "&" };
                self.emit(
                    ErrorId::BorrowPosition,
                    span,
                    format!("cannot lend `{recv_text}.{field}`: the fields of a range are not places"),
                    Some(format!("Copy the number into a local first, `{field} := {recv_text}.{field}`, then lend `{amp}{field}`; to change the range, assign a new one to `{recv_text}`.")),
                    Some("name".into()),
                    Some("range field".into()),
                );
                return Type::Error;
            }
        }
        if !mutable {
            return Type::Ref(Box::new(base));
        }
        // A constant is lent for reading only (v0.36).
        if self.lookup(name).is_none() && self.consts.contains_key(name) {
            self.emit(
                ErrorId::BorrowMutability,
                span,
                format!("cannot borrow `{name}` as mutable because it is a constant"),
                Some(format!(
                    "Copy it into a local first: `mut value := {name}`, then lend `&mut value`."
                )),
                Some("mut binding".into()),
                Some("constant".into()),
            );
        }
        if let Some(binding) = self.lookup(name) {
            match binding.ty {
                Type::RefMut(_) => {}
                // The variable of a loop over `&xs` says which loop to
                // write instead (v0.72), as an assignment to it does.
                Type::Ref(_) => {
                    let fix = self
                        .loop_borrow_fix(name, binding.span)
                        .or_else(|| self.loop_copy_fix(name, binding.span))
                        .unwrap_or_else(|| {
                            "Change that parameter to `&mut ...` so it can be passed on as `&mut`."
                                .into()
                        });
                    self.emit(
                        ErrorId::BorrowMutability,
                        span,
                        format!("cannot borrow `{name}` as mutable because it is a shared borrow"),
                        Some(fix),
                        Some("&mut".into()),
                        Some("&".into()),
                    )
                }
                // A closure may lend a `mut` local around it (v0.62).
                _ if !binding.mutable && self.change_capture(name) => {}
                _ if !binding.mutable && self.is_capture(name) => self.emit(
                    ErrorId::BorrowMutability,
                    span,
                    format!("cannot borrow `{name}` as mutable inside this closure because `{name}` is not declared `mut`"),
                    Some(format!("Declare it with `mut {name} := ...` where it is declared. A closure passed straight to a call may then change it; one that is kept cannot (`SFR-E0088`).")),
                    Some("mut binding".into()),
                    Some("captured value".into()),
                ),
                // A loop variable cannot be declared `mut` (v0.72: the
                // fix of `SFR-E0012` for it, v0.54).
                _ if !binding.mutable => {
                    let fix = match self.loop_var_fix(name, binding.span) {
                        Some(fix) if !fix.is_empty() => fix,
                        _ => self.declare_mut(name, binding.span),
                    };
                    self.emit(
                        ErrorId::BorrowMutability,
                        span,
                        format!(
                            "cannot borrow `{name}` as mutable because it is not declared `mut`"
                        ),
                        Some(fix),
                        Some("mut binding".into()),
                        Some("immutable binding".into()),
                    )
                }
                _ => {}
            }
        }
        Type::RefMut(Box::new(base))
    }

    pub(super) fn synth_call(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        span: Span,
        expected: Option<&Type>,
    ) -> Type {
        let hint_is_soft = std::mem::take(&mut self.hint_is_soft);
        if let Expr::Field { recv, field, .. } = callee {
            if let Some(enum_name) = self.enum_path(recv) {
                return self.positional_variant(&enum_name, field, args, span);
            }
        }
        // Any other callee is a function value (v0.25): `make()(1)`, `fs[0](1)`.
        let Expr::Name {
            name,
            span: name_span,
        } = callee
        else {
            return self.synth_apply(callee, args, span);
        };

        if let Some(which) = Builtin::from_name(name) {
            // A declared function or struct takes the name from the built-in,
            // matching `ast::builtin_target`, which the later passes use.
            // So does a constant (v0.36), which then cannot be called.
            // Prelude code always means the built-in (v0.25).
            let in_prelude = crate::prelude::in_prelude(name_span.start.line);
            if in_prelude
                || (!self.functions.contains_key(name)
                    && !self.structs.contains_key(name)
                    && !self.enums.contains_key(name)
                    && !self.consts.contains_key(name)
                    && self.lookup(name).is_none())
            {
                return self.synth_builtin(which, args, span, expected);
            }
        }

        if let Some(binding) = self.lookup(name) {
            // A local of a `fn` type is called like a function (v0.25). It
            // takes precedence over a function or built-in of the same name.
            // A local whose type is unknown after a diagnostic is too, so
            // the call adds no second error.
            if matches!(binding.ty.referent(), Type::Fn(..) | Type::Error) {
                return self.synth_apply(callee, args, span);
            }
            self.emit(
                ErrorId::NotAFunction,
                *name_span,
                format!("`{name}` is not a function"),
                // v0.73: a local named like a built-in or a function hides
                // it; say so, so `date(2020, 1, 1)` is not a mystery.
                Some(if Builtin::from_name(name).is_some() || self.functions.contains_key(name) {
                    let what = if self.functions.contains_key(name) { "function" } else { "built-in" };
                    format!("The local `{name}` hides the {what} `{name}`, so `{name}(...)` calls the local, a `{}`. Rename the local, e.g. `{name}_value`, to call the {what}.", binding.ty)
                } else {
                    "Remove the call parentheses, or call a function instead.".into()
                }),
                None,
                Some(binding.ty.to_string()),
            );
            for arg in args {
                let _ = self.check_loose(arg);
            }
            return Type::Error;
        }

        if self.structs.contains_key(name) && !self.functions.contains_key(name) {
            return self.positional_struct(name, args, span, expected);
        }

        if self.consts.contains_key(name) && !self.functions.contains_key(name) {
            self.emit(
                ErrorId::NotAFunction,
                *name_span,
                format!("`{name}` is a constant, not a function"),
                Some("Remove the call parentheses to use its value.".into()),
                None,
                Some("constant".into()),
            );
            for arg in args {
                let _ = self.check_loose(arg);
            }
            return Type::Error;
        }

        if self.enums.contains_key(name) && !self.functions.contains_key(name) {
            self.emit(
                ErrorId::NotAFunction,
                *name_span,
                format!("`{name}` is an enum, not a function"),
                Some(format!(
                    "Build a variant with `{name}.Variant` or `{name}.Variant(field: value)`."
                )),
                None,
                Some("enum".into()),
            );
            for arg in args {
                let _ = self.check_loose(arg);
            }
            return Type::Error;
        }

        let Some(sig) = self.functions.get(name).cloned() else {
            self.undefined(name, *name_span);
            for arg in args {
                let _ = self.check_loose(arg);
            }
            return Type::Error;
        };

        if args.len() != sig.params.len() {
            self.emit(
                ErrorId::Arity,
                span,
                format!(
                    "function `{name}` expects {} argument(s), found {}",
                    sig.params.len(),
                    args.len()
                ),
                Some(format!(
                    "Call `{name}` with {} argument(s).",
                    sig.params.len()
                )),
                None,
                None,
            );
        }
        // v0.86: the database of a transaction is written out, as for a query.
        if name == crate::capabilities::DB_TRANSACTION && self.prelude_fns.contains(name) {
            if let Some(database) = args.first() {
                self.database_name(name, database);
            }
        }
        // Type arguments (v0.16): learned from the expected result first, so
        // `xs: [int] := empty()` works, then from the arguments in order.
        let mut subst = Subst::new();
        if let Some(expected) = expected {
            let mut hint = Subst::new();
            if unify(&sig.ret, expected, &mut hint)
                || unify(sig.ret.referent(), expected, &mut hint)
            {
                // A borrow learned from the annotation would let a type
                // parameter hold a loan; let the arguments decide instead.
                hint.retain(|_, ty| !ty.contains_ref());
                subst = hint;
            }
        }
        self.plain_bounded(&sig, &mut subst, &[]);
        let names = self.param_names.get(name).cloned().unwrap_or_default();
        // v0.75: what the expected type fixed is a declaration, unless
        // that type is only what the call's value is joined with.
        let fixed: std::collections::HashSet<String> = if hint_is_soft {
            Default::default()
        } else {
            subst.keys().cloned().collect()
        };
        // A closure that needs a type parameter no argument before it has
        // fixed waits until the other arguments are checked (v0.45), so
        // `apply(fn(x) { x + 1 }, 41)` learns `T` from `41` first.
        let mut waiting = Vec::new();
        // `sort_by(rows, f)` with `rows: &mut [T]` (v0.81).
        let of_prelude = self.prelude_fns.contains(name);
        let reborrowed: Vec<Option<Expr>> = args
            .iter()
            .enumerate()
            .map(|(idx, arg)| match sig.params.get(idx) {
                Some(Type::RefMut(_)) if of_prelude => self.reborrowed(arg),
                _ => None,
            })
            .collect();
        for (idx, arg) in args.iter().enumerate() {
            let arg = reborrowed[idx].as_ref().unwrap_or(arg);
            self.allow_borrow = true;
            // A place goes as a loan to a parameter that is lent (v0.91.1).
            // Anything else is a value nobody has, which goes as it is, and
            // so does an argument that the compiler hands on for a bound
            // method (v0.65): these share one span, and a loan is known by
            // its span.
            let lent = sig.params.get(idx).filter(|_| {
                self.lent.at_call(name, idx, arg.span())
                    && arg.span().start != arg.span().end
                    && place_parts(arg).is_some_and(|(root, _, _)| self.lookup(root).is_some())
            });
            let lent = lent.map(|param| Type::Ref(Box::new(param.clone())));
            if let Some(param) = lent.as_ref().or(sig.params.get(idx)) {
                if self.lambda_waits(arg, param, &subst) {
                    waiting.push((arg, param.clone()));
                } else {
                    // A place is lent where `&T` is wanted (v0.72).
                    self.lend_arg = true;
                    // v0.75: the place a diagnostic about currencies names.
                    self.place_hint = Some(super::currency::param_place(name, &names, idx));
                    // A type parameter with a bound is made plain where
                    // it is learned; the others may become plain here.
                    self.widening = sig.bounds.is_empty().then(|| super::Widening {
                        earlier: sig.params[..idx].to_vec(),
                        fixed: fixed.clone(),
                    });
                    let _ = self.check_against(arg, param, &mut subst);
                    self.widening = None;
                    self.place_hint = None;
                    self.lend_arg = false;
                    self.plain_bounded(&sig, &mut subst, &[(param, arg)]);
                }
            } else {
                let _ = self.check_loose(arg);
            }
            self.allow_borrow = false;
        }
        self.note_option_read(name, args);
        // An argument that already failed explains a type parameter nothing
        // fixed (v0.45): a closure still waiting for one gets the poison
        // type for it, not `SFR-E0069`, and the call no `SFR-E0048`.
        let failed = args
            .iter()
            .any(|arg| self.types_by_span.get(&arg.span()) == Some(&Type::Error));
        if failed {
            waiting.retain(|(arg, pattern)| {
                if self.lambda_waits(arg, pattern, &subst) {
                    let _ = self.check_loose(arg);
                    false
                } else {
                    true
                }
            });
        }
        self.check_waiting(waiting, &mut subst);
        // A closure that waited may have taught the call a type that
        // names a currency: every argument is looked at again.
        let all: Vec<(&Type, &Expr)> = sig.params.iter().zip(args.iter()).collect();
        self.plain_bounded(&sig, &mut subst, &all);
        let mut missing: Vec<String> = vars_of(&sig.ret)
            .into_iter()
            .filter(|v| !subst.contains_key(v))
            .collect();
        if !missing.is_empty() {
            if !failed {
                missing.sort();
                self.cannot_infer(&format!("`{name}`"), &missing, span);
            }
            return Type::Error;
        }
        // Bounds (v0.23): every type argument must implement what its
        // parameter asks for.
        if !sig.bounds.is_empty() {
            self.enforce_bounds(name, &sig.bounds, &subst, span);
        }
        substitute(&sig.ret, &subst)
    }

    /// A type parameter with a trait bound never stands for a type that
    /// names a currency (v0.75): `T: Twice` is `money` for a `money[EUR]`
    /// argument. An `impl Twice for money` is written for every currency
    /// and may return any, so a result typed `T` could not promise euros.
    /// The argument goes in freely, as `money[EUR]` goes anywhere `money`
    /// does; what comes back as `T` is plain `money`, checked where it
    /// enters a place with a currency.
    ///
    /// `learned` holds the parameters and the arguments that may just
    /// have taught the call such a type: where a parameter holds `T`
    /// inside a `&mut` loan or a function type, its argument cannot be
    /// passed as the plain type, and that is reported.
    fn plain_bounded(
        &mut self,
        sig: &super::FuncSig,
        subst: &mut Subst,
        learned: &[(&Type, &Expr)],
    ) {
        let bounded: Vec<&String> = sig
            .bounds
            .iter()
            .map(|(name, _)| name)
            .filter(|name| subst.get(*name).is_some_and(Type::has_currency))
            .collect();
        if bounded.is_empty() {
            return;
        }
        let before: Vec<Type> = learned
            .iter()
            .map(|(param, _)| substitute(param, subst))
            .collect();
        for name in bounded {
            if let Some(ty) = subst.get_mut(name) {
                *ty = ty.without_currency();
            }
        }
        for ((param, arg), before) in learned.iter().zip(before) {
            let after = substitute(param, subst);
            if before == after || self.types_by_span.get(&arg.span()) == Some(&Type::Error) {
                continue;
            }
            let mut failed = false;
            if !self.currency_flow(arg, &before, &after, None, &mut failed) {
                self.type_mismatch(arg.span(), &after, &before);
                failed = true;
            }
            if failed {
                self.types_by_span.insert(arg.span(), Type::Error);
            }
        }
    }
}
