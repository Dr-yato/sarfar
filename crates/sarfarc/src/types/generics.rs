//! Generics (v0.16): resolving written types against the type parameters in
//! scope, and inferring type arguments by unification.
//!
//! Type arguments are never written at a use: `first(&xs)`,
//! `Pair(first: 1, second: "x")`, and `Option.None` (given an annotation) get
//! theirs from the arguments, the fields, or the expected type. Inside a
//! generic item a parameter is `Type::Param`, which supports only what every
//! type supports: moving, borrowing, `==`, `echo`, and `to_string`.

use std::collections::{HashMap, HashSet};

use super::Checker;
use crate::ast::*;
use crate::diagnostics::{ErrorId, MAX_TYPE_PARTS};
use crate::span::Span;

/// Inferred type arguments, by parameter name.
pub(super) type Subst = HashMap<String, Type>;

impl Checker {
    /// The type as written, with names resolved to the type parameters in
    /// scope, structs, or enums. An unknown name is `SFR-E0039` and a wrong
    /// number of type arguments `SFR-E0048`; either turns the type into the
    /// poison `Error`.
    pub(super) fn resolve_type(&mut self, ty: &Type, span: Span) -> Type {
        self.resolve_type_with(ty, span, true)
    }

    /// Like [`Self::resolve_type`] but silent. Used for signatures at
    /// registration; the item's own check reports their errors once.
    pub(super) fn resolve_type_quiet(&mut self, ty: &Type) -> Type {
        self.resolve_type_with(ty, Span::point(1, 1), false)
    }

    fn resolve_type_with(&mut self, ty: &Type, span: Span, report: bool) -> Type {
        let wrap = |inner: Type, make: fn(Box<Type>) -> Type| match inner {
            Type::Error => Type::Error,
            inner => make(Box::new(inner)),
        };
        match ty {
            // `Self` inside an `impl` (v0.23) is the implementing type.
            Type::Named(name, args)
                if name == "Self" && args.is_empty() && self.self_ty.is_some() =>
            {
                self.self_ty.clone().unwrap_or(Type::Error)
            }
            Type::Named(name, args) if args.is_empty() && self.type_scope.contains(name) => {
                Type::Param(name.clone())
            }
            Type::Named(name, args) => self.resolve_named(name, args, span, report),
            Type::Array(inner) => wrap(self.resolve_type_with(inner, span, report), Type::Array),
            Type::Ref(inner) => wrap(self.resolve_type_with(inner, span, report), Type::Ref),
            Type::RefMut(inner) => wrap(self.resolve_type_with(inner, span, report), Type::RefMut),
            Type::Fn(params, ret) => self.resolve_fn_type(params, ret, span, report),
            Type::Tuple(elems) => {
                let mut resolved = Vec::with_capacity(elems.len());
                for elem in elems {
                    match self.resolve_type_with(elem, span, report) {
                        Type::Error => return Type::Error,
                        ty => resolved.push(ty),
                    }
                }
                Type::Tuple(resolved)
            }
            // `dyn Shape` (v0.56).
            Type::Dyn(traits) => self.resolve_dyn(traits, span, report),
            other => other.clone(),
        }
    }

    /// `fn(A, B) -> R` (v0.25). A parameter may be a whole borrow, as for a
    /// function; the result may not hold one, since nothing could say what
    /// it points into (`SFR-E0031`).
    fn resolve_fn_type(&mut self, params: &[Type], ret: &Type, span: Span, report: bool) -> Type {
        let mut ok = true;
        let mut resolved = Vec::with_capacity(params.len());
        for param in params {
            let nested = if param.is_ref() {
                param.referent().contains_ref()
            } else {
                param.contains_ref()
            };
            if nested && report {
                self.ref_outside_param(span, param, "inside a parameter of a function type");
                ok = false;
            }
            match self.resolve_type_with(param, span, report) {
                Type::Error => ok = false,
                ty => resolved.push(ty),
            }
        }
        if ret.contains_ref() {
            if report {
                self.ref_outside_param(span, ret, "as the result of a function type");
            }
            ok = false;
        }
        let ret = self.resolve_type_with(ret, span, report);
        if !ok || ret == Type::Error {
            return Type::Error;
        }
        Type::Fn(resolved, Box::new(ret))
    }

    fn resolve_named(&mut self, name: &str, args: &[Type], span: Span, report: bool) -> Type {
        if name == "Map" {
            return self.resolve_map(args, span, report);
        }
        if name == "Set" {
            return self.resolve_set(args, span, report);
        }
        // v0.58: so is `range`.
        if name == "range" {
            if !args.is_empty() {
                if report {
                    self.emit(
                        ErrorId::GenericArgs,
                        span,
                        format!("`range` takes 0 type arguments, found {}", args.len()),
                        Some("Write `range` without `[...]`: a range always counts `int`s.".into()),
                        None,
                        None,
                    );
                }
                return Type::Error;
            }
            return Type::Range;
        }
        // v0.46: `money` is a built-in type, written like a declared one.
        // v0.75: `money[EUR]` names its currency.
        if name == "money" {
            return self.resolve_money(args, span, report);
        }
        // v0.76: `secret[T]`, a built-in type with one type argument.
        if name == "secret" {
            return self.resolve_secret(args, span, report);
        }
        // v0.73: `date` is a built-in type, written like `money`.
        if name == "date" {
            if !args.is_empty() {
                if report {
                    self.emit(
                        ErrorId::GenericArgs,
                        span,
                        format!("`date` takes 0 type arguments, found {}", args.len()),
                        Some(
                            "Write `date` without `[...]`: a date is a day of the calendar.".into(),
                        ),
                        None,
                        None,
                    );
                }
                return Type::Error;
            }
            return Type::Date;
        }
        let is_struct = self.structs.contains_key(name);
        if !is_struct && !self.enums.contains_key(name) {
            if report {
                // A trait is not a type; `dyn Trait` is (v0.56).
                let (message, fix) = match self.trait_as_type(name) {
                    Some(fix) => (format!("`{name}` is a trait, not a type"), fix),
                    // A type of the program that imports this module
                    // (v0.74), which the module does not see.
                    None if super::contracts::hidden_name(name).is_some() => {
                        let bare = super::contracts::hidden_name(name).unwrap_or(name);
                        (
                            format!("unknown type `{bare}` in this file"),
                            super::contracts::hidden_fix(bare),
                        )
                    }
                    None => (
                        format!("unknown type `{name}`"),
                        format!(
                            "Declare it with `struct {name} {{ field: type }}` or `enum {name} {{ Variant }}`, or use `int`, `string`, `bool`, or `[T]`."
                        ),
                    ),
                };
                self.emit(ErrorId::UnknownType, span, message, Some(fix), None, None);
            }
            return Type::Error;
        }
        let params = self.type_params.get(name).cloned().unwrap_or_default();
        if params.len() != args.len() {
            if report {
                self.emit(
                    ErrorId::GenericArgs,
                    span,
                    format!(
                        "`{name}` takes {} type argument(s), found {}",
                        params.len(),
                        args.len()
                    ),
                    Some(if params.is_empty() {
                        format!("Write `{name}` without `[...]`.")
                    } else {
                        format!(
                            "Write `{name}[{}]` with a type for each.",
                            params.join(", ")
                        )
                    }),
                    None,
                    None,
                );
            }
            return Type::Error;
        }
        let mut resolved = Vec::with_capacity(args.len());
        for arg in args {
            match self.resolve_type_with(arg, span, report) {
                Type::Error => return Type::Error,
                ty => resolved.push(ty),
            }
        }
        if is_struct {
            Type::Struct(name.to_string(), resolved)
        } else {
            Type::Enum(name.to_string(), resolved)
        }
    }

    /// `money`, or `money[EUR]` (v0.75): after `money` the brackets hold
    /// one currency code of the table, which is not the name of a type. A
    /// struct, an enum, or a type parameter of that name changes nothing.
    /// `secret[T]` (v0.76). `T` is any type that a value can hold: not a
    /// borrow (`SFR-E0031`, as for a field), and not a secret already,
    /// which would add nothing (`SFR-E0048`).
    fn resolve_secret(&mut self, args: &[Type], span: Span, report: bool) -> Type {
        let [inner] = args else {
            if report {
                self.emit(
                    ErrorId::GenericArgs,
                    span,
                    format!("`secret` takes 1 type argument, found {}", args.len()),
                    Some("Write the type of the value it holds: `secret[string]`, `secret[int]`, or `secret[Customer]`.".into()),
                    None,
                    None,
                );
            }
            return Type::Error;
        };
        if inner.contains_ref() {
            if report {
                self.ref_outside_param(span, inner, "inside `secret[...]`");
            }
            return Type::Error;
        }
        let resolved = self.resolve_type_with(inner, span, report);
        match resolved {
            Type::Error => Type::Error,
            Type::Secret(_) => {
                if report {
                    self.emit(
                        ErrorId::GenericArgs,
                        span,
                        format!("`secret[{resolved}]` is a secret of a secret"),
                        Some(format!("Write `{resolved}`: it is secret already.")),
                        None,
                        None,
                    );
                }
                Type::Error
            }
            other => Type::Secret(Box::new(other)),
        }
    }

    fn resolve_money(&mut self, args: &[Type], span: Span, report: bool) -> Type {
        match args {
            [] => Type::MONEY,
            [Type::Named(code, inner)] if inner.is_empty() => {
                if let Some(currency) = crate::money::find_currency(code) {
                    return Type::Money(Some(currency.code));
                }
                if report {
                    let near = near_codes(code);
                    let fix = if near.is_empty() {
                        "Write a code of the currency table in docs/grammar.md, such as `money[EUR]`, `money[USD]`, or `money[JPY]`, or plain `money` for an amount whose currency is known only while the program runs.".to_string()
                    } else {
                        let shown: Vec<String> =
                            near.iter().map(|c| format!("`money[{c}]`")).collect();
                        format!(
                            "Did you mean {}? A code is three upper-case letters of the currency table in docs/grammar.md. Plain `money` is an amount whose currency is known only while the program runs.",
                            shown.join(" or ")
                        )
                    };
                    self.emit(
                        ErrorId::InvalidMoney,
                        span,
                        format!("unknown currency `{code}` in `money[{code}]`"),
                        Some(fix),
                        Some("a currency code".into()),
                        Some(code.clone()),
                    );
                }
                Type::Error
            }
            [other] => {
                if report {
                    self.emit(
                        ErrorId::InvalidMoney,
                        span,
                        format!("`money[{other}]` does not name a currency"),
                        Some("After `money`, the brackets hold one currency code of the table in docs/grammar.md: `money[EUR]`. Write plain `money` for an amount whose currency is known only while the program runs.".into()),
                        Some("a currency code".into()),
                        Some(other.to_string()),
                    );
                }
                Type::Error
            }
            _ => {
                if report {
                    self.emit(
                        ErrorId::GenericArgs,
                        span,
                        format!("`money` takes one currency code, found {}", args.len()),
                        Some("Name one currency, `money[EUR]`: every amount of that type is in it. For amounts that may be in several currencies, write plain `money`, whose currency is checked while the program runs.".into()),
                        None,
                        None,
                    );
                }
                Type::Error
            }
        }
    }

    /// `Map[K, V]` (v0.19) with an `int` or `string` key.
    fn resolve_map(&mut self, args: &[Type], span: Span, report: bool) -> Type {
        if args.len() != 2 {
            if report {
                self.emit(
                    ErrorId::GenericArgs,
                    span,
                    format!("`Map` takes 2 type arguments, found {}", args.len()),
                    Some("Write `Map[K, V]`, for example `Map[string, int]`.".into()),
                    None,
                    None,
                );
            }
            return Type::Error;
        }
        let key = self.resolve_type_with(&args[0], span, report);
        let value = self.resolve_type_with(&args[1], span, report);
        if key == Type::Error || value == Type::Error {
            return Type::Error;
        }
        if report && !self.check_map_key(&key, span) {
            return Type::Error;
        }
        Type::Map(Box::new(key), Box::new(value))
    }

    /// `Set[T]` (v0.38) with an `int` or `string` element.
    fn resolve_set(&mut self, args: &[Type], span: Span, report: bool) -> Type {
        if args.len() != 1 {
            if report {
                self.emit(
                    ErrorId::GenericArgs,
                    span,
                    format!("`Set` takes 1 type argument, found {}", args.len()),
                    Some("Write `Set[T]`, for example `Set[string]`.".into()),
                    None,
                    None,
                );
            }
            return Type::Error;
        }
        let elem = self.resolve_type_with(&args[0], span, report);
        if elem == Type::Error {
            return Type::Error;
        }
        if report && !self.check_set_elem(&elem, span) {
            return Type::Error;
        }
        Type::Set(Box::new(elem))
    }

    /// Run `work` with `names` added to the type parameters in scope.
    pub(super) fn with_type_scope<T>(
        &mut self,
        names: &[String],
        work: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let saved = self.type_scope.len();
        self.type_scope.extend(names.iter().cloned());
        let out = work(self);
        self.type_scope.truncate(saved);
        out
    }

    /// Report a repeated type parameter (`SFR-E0007`) and return the names.
    /// A type parameter cannot be named `money`, `Rounding`, or `Leftover`
    /// (v0.70), or `date`, `MonthEnd`, or `DayCount` (v0.73): values of those types are copied, and the passes after
    /// this one know them by name, so a parameter with such a name, which
    /// may stand for a `string`, would be copied where it must be moved.
    pub(super) fn declare_type_params(&mut self, params: &[(String, Span)]) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for (name, span) in params {
            if name == "money"
                || name == "date"
                || name == "secret"
                || crate::ast::is_rounding_enum(name)
            {
                let what = if name == "money" || name == "date" || name == "secret" {
                    "a built-in type"
                } else {
                    "an enum of the prelude"
                };
                self.emit(
                    ErrorId::DuplicateDef,
                    *span,
                    format!("`{name}` is {what} and cannot be the name of a type parameter"),
                    Some("Give the type parameter another name, such as `T`.".into()),
                    None,
                    None,
                );
                continue;
            }
            // It is declared all the same, so the one error stands alone.
            let _ = self.reserved_json_name(name, *span, "a type parameter");
            if names.contains(name) {
                self.emit(
                    ErrorId::DuplicateDef,
                    *span,
                    format!("type parameter `{name}` is declared twice"),
                    Some("Give each type parameter its own name.".into()),
                    None,
                    None,
                );
                continue;
            }
            names.push(name.clone());
        }
        names
    }

    /// The type arguments of a struct or enum value, as a substitution for
    /// its declaration's parameters.
    pub(super) fn args_subst(&self, name: &str, args: &[Type]) -> Subst {
        let params = self.type_params.get(name).cloned().unwrap_or_default();
        params.into_iter().zip(args.iter().cloned()).collect()
    }

    /// `SFR-E0048` for type parameters a use leaves undetermined.
    pub(super) fn cannot_infer(&mut self, what: &str, missing: &[String], span: Span) {
        self.emit(
            ErrorId::GenericArgs,
            span,
            format!(
                "cannot infer type parameter(s) {} of {what}",
                missing.join(", ")
            ),
            Some("Add a type annotation, for example `x: Option[int] := ...`.".into()),
            None,
            None,
        );
    }

    /// Check `value` against `pattern`, a type that may still mention the
    /// parameters being inferred. Known parts are checked as usual; unknown
    /// parts are learned from the value. Returns false after a mismatch,
    /// which has been reported.
    pub(super) fn check_against(
        &mut self,
        value: &Expr,
        pattern: &Type,
        subst: &mut Subst,
    ) -> bool {
        let wanted = substitute(pattern, subst);
        // Set for a call argument (v0.72): a place is lent where the
        // parameter is a shared borrow.
        let lend_arg = std::mem::take(&mut self.lend_arg);
        // v0.75: the parameters of the arguments before this one, when a
        // type parameter may still become plain `money` for it.
        let mut earlier = self.widening.take();
        // A function value cannot be checked where it is passed, so for
        // one even a type parameter the expected result fixed gives way:
        // the result of the call is then plain, and is checked where it
        // goes to the place that declared the currency.
        if matches!(wanted, Type::Fn(..)) {
            if let Some(widening) = &mut earlier {
                widening.fixed.clear();
            }
        }
        // The place the value goes to, for a diagnostic about currencies:
        // kept from whatever is checked inside the value.
        let place = self.place_hint.take();
        // Every parameter known: an ordinary check, with its usual hints.
        if vars_of(pattern).iter().all(|v| subst.contains_key(v)) {
            self.lend_arg = lend_arg;
            // v0.75: a currency that a type parameter took from an
            // earlier argument is not a place this argument must fit. The
            // value is first asked for its own type: where the two differ
            // in currencies only, the type parameter gives way to plain
            // `money` when the earlier arguments still fit (`pick(eur,
            // amount_from_data)`, `fold(&xs, money(0d, "EUR"), fn(a:
            // money, x: money) -> money { a + x })`), and only where it
            // cannot is the value checked. A closure with a type left
            // out takes it from what is known, as always.
            // A type parameter may move unless a declaration fixed it to
            // a type that names a currency.
            let give_way = earlier.as_ref().is_some_and(|widening| {
                vars_of(pattern)
                    .iter()
                    .any(|v| !(widening.fixed.contains(v) && subst[v].has_currency()))
            }) && !super::closures::infers(value);
            if give_way {
                self.currency_soft = true;
                let actual = self.check_expr(value, Some(&wanted));
                self.currency_soft = false;
                if actual == Type::Error || actual == wanted {
                    return actual != Type::Error;
                }
                let before: HashSet<String> = subst.keys().cloned().collect();
                self.pending = (earlier, place);
                return match self.check_against_currencies(value, pattern, &actual, subst, &before)
                {
                    Some(done) => done,
                    None => {
                        self.type_mismatch(value.span(), &wanted, &actual);
                        false
                    }
                };
            }
            self.place_hint = place;
            let actual = self.check_expr(value, Some(&wanted));
            return actual != Type::Error || wanted == Type::Error;
        }
        // A closure with a type left out takes what is known (v0.45).
        if super::closures::infers(value) {
            self.pending = (earlier, place);
            return self.check_lambda_against(value, pattern, subst);
        }
        // So does a bound method (v0.65).
        if self.names_bound_method(value) {
            return self.check_bound_against(value, pattern, subst);
        }
        // So does a function or method named as a value (v0.50).
        if self.names_fn_value(value) {
            self.pending = (earlier, place);
            return self.check_fn_value_against(value, pattern, subst);
        }
        // A built-in named as a value is `SFR-E0010`, whose fix is a
        // closure: what is known of the pattern picks its types (v0.54).
        let hint = self
            .names_builtin(value)
            .then(|| with_holes(pattern, subst));
        let actual = self.check_expr(value, hint.as_ref());
        let before: HashSet<String> = subst.keys().cloned().collect();
        if unify(pattern, &actual, subst) {
            return self.no_borrow_arguments(value, subst, &before);
        }
        // v0.75: the value differs from what is known of the pattern in
        // currencies only.
        self.pending = (earlier, place);
        if let Some(done) = self.check_against_currencies(value, pattern, &actual, subst, &before) {
            return done;
        }
        // `first(xs)` for `first[T](xs: &[T])` (v0.72): the place is lent,
        // and `T` is learned from what it holds.
        if let (true, Type::Ref(inner)) = (lend_arg && !actual.is_ref(), pattern) {
            let mut trial = subst.clone();
            if self.is_lendable(value) && unify(inner, &actual, &mut trial) {
                *subst = trial;
                self.lends.insert(value.span());
                return self.no_borrow_arguments(value, subst, &before);
            }
        }
        let shown = substitute(pattern, subst);
        self.emit(
            ErrorId::TypeMismatch,
            value.span(),
            format!("type mismatch: expected `{shown}`, found `{actual}`"),
            Some(format!("Change the value so it has type `{shown}`.")),
            Some(shown.to_string()),
            Some(actual.to_string()),
        );
        false
    }
}

impl Checker {
    /// `value`, of type `actual`, against `pattern` when the two agree
    /// but for currencies (v0.75): a type parameter an earlier argument
    /// fixed as `money[EUR]` meets `money`, or the other way round.
    ///
    /// First the value is taken to the type the pattern has with what is
    /// known, as any value is taken to a place: freely, or with a check
    /// while the program runs. Where that cannot be (a closure that
    /// returns plain `money` for a `fn(T) -> T` with `T` known as
    /// `money[EUR]`), the type parameters that disagree become plain
    /// `money`, when the caller has said that the values it checked
    /// before still fit (`Checker::widening`). `None` when the types
    /// differ in more than currencies.
    pub(super) fn check_against_currencies(
        &mut self,
        value: &Expr,
        pattern: &Type,
        actual: &Type,
        subst: &mut Subst,
        before: &HashSet<String>,
    ) -> Option<bool> {
        let (earlier, place) = std::mem::take(&mut self.pending);
        if !actual.has_currency() && !substitute(pattern, subst).has_currency() {
            return None;
        }
        // What was known before this value was looked at: a failed
        // `unify` may have learned a part.
        let mut trial: Subst = subst
            .iter()
            .filter(|(name, _)| before.contains(*name))
            .map(|(name, ty)| (name.clone(), ty.clone()))
            .collect();
        let was_known = trial.clone();
        if !unify_but_currencies(pattern, actual, &mut trial) {
            return None;
        }
        let wanted = substitute(pattern, &trial);
        let fits = |flow: &super::currency::Flow| {
            matches!(
                flow,
                super::currency::Flow::Same | super::currency::Flow::Free
            )
        };
        if !fits(&self.flow(actual, &wanted)) {
            // The type parameters that may still move: every one that was
            // known, but one a declaration fixed to a type that names a
            // currency. Each alone, the first that does, else all of them.
            let fixed = |name: &String| earlier.as_ref().is_some_and(|w| w.fixed.contains(name));
            let mut known: Vec<&String> = before
                .iter()
                .filter(|name| {
                    trial
                        .get(*name)
                        .is_some_and(|ty| !(fixed(name) && ty.has_currency()))
                })
                .collect();
            known.sort();
            let mut choices: Vec<Vec<&String>> = known.iter().map(|name| vec![*name]).collect();
            choices.push(known.clone());
            // Whether the call still holds with the parameters as `moved`
            // has them: every earlier argument goes to its parameter
            // freely, and so does this value.
            let holds = |cx: &Self, moved: &Subst| {
                let earlier_fit = earlier.as_ref().is_some_and(|widening| {
                    widening.earlier.iter().all(|earlier| {
                        let (was, is) =
                            (substitute(earlier, &was_known), substitute(earlier, moved));
                        was == is || cx.flow(&was, &is) == super::currency::Flow::Free
                    })
                });
                earlier_fit && fits(&cx.flow(actual, &substitute(pattern, moved)))
            };
            let mut moved = None;
            // First each takes the type this value has for it: a
            // parameter that plain `money` was asked of becomes the
            // `money[EUR]` a function value needs.
            for choice in &choices {
                let mut learned = trial.clone();
                for name in choice {
                    learned.remove(*name);
                }
                if unify_but_currencies(pattern, actual, &mut learned)
                    && before.iter().all(|name| learned.contains_key(name))
                    && holds(self, &learned)
                {
                    moved = Some(learned);
                    break;
                }
            }
            // Then each becomes plain `money`, which values in two
            // currencies both go to.
            if moved.is_none() {
                for choice in &choices {
                    let mut plain = trial.clone();
                    for name in choice {
                        if let Some(ty) = plain.get_mut(*name) {
                            *ty = ty.without_currency();
                        }
                    }
                    if holds(self, &plain) {
                        moved = Some(plain);
                        break;
                    }
                }
            }
            if let Some(moved) = moved {
                trial = moved;
            }
        }
        let wanted = substitute(pattern, &trial);
        if *actual != wanted {
            let mut failed = false;
            if !self.currency_flow(value, actual, &wanted, place, &mut failed) {
                return None;
            }
            if failed {
                self.types_by_span.insert(value.span(), Type::Error);
                return Some(false);
            }
        }
        *subst = trial;
        Some(self.no_borrow_arguments(value, subst, before))
    }

    /// A type argument must not be or contain a borrow (`SFR-E0031`):
    /// generic code may store a `T` in an array or a struct, and a stored
    /// borrow is exactly what second-class references rule out. Taking `&T`
    /// is fine, since then `T` is the owned type.
    pub(super) fn no_borrow_arguments(
        &mut self,
        value: &Expr,
        subst: &mut Subst,
        before: &HashSet<String>,
    ) -> bool {
        let learned: Vec<String> = subst
            .iter()
            .filter(|(name, ty)| !before.contains(*name) && ty.contains_ref())
            .map(|(name, _)| name.clone())
            .collect();
        for name in &learned {
            let ty = subst
                .insert(name.clone(), Type::Error)
                .unwrap_or(Type::Error);
            self.emit(
                ErrorId::RefOutsideParam,
                value.span(),
                format!("type parameter `{name}` cannot stand for the borrow `{ty}`"),
                Some(format!("Generic code may store a `{name}`, and a borrow cannot be stored. Pass an owned value (`clone(...)`), or declare the parameter as `&{name}`.")),
                Some("owned type".into()),
                Some(ty.to_string()),
            );
        }
        learned.is_empty()
    }
}

/// `ty` with what `subst` knows, and every other type parameter as `Error`.
fn with_holes(ty: &Type, subst: &Subst) -> Type {
    let mut holes = subst.clone();
    for var in vars_of(ty) {
        holes.entry(var).or_insert(Type::Error);
    }
    substitute(ty, &holes)
}

thread_local! {
    /// Set when a substitution was refused because its result would have
    /// more than [`MAX_TYPE_PARTS`] parts (v0.79). The checker reports it
    /// as `SFR-E0046` at the expression being checked, or at the end, so
    /// the `Error` a refused substitution gives never passes silently.
    pub(super) static TOO_LARGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// How many parts `ty` would have with what `subst` knows put in, counted
/// up to `most + 1` and no further (v0.79).
fn substituted_parts(ty: &Type, subst: &Subst, most: usize) -> usize {
    let mut count = 0;
    let mut stack = vec![ty];
    while let Some(ty) = stack.pop() {
        if count > most {
            return count;
        }
        match ty {
            Type::Param(name) => match subst.get(name) {
                Some(known) => count += known.parts_up_to(most - count),
                None => count += 1,
            },
            Type::Array(inner) | Type::Ref(inner) | Type::RefMut(inner) | Type::Set(inner) => {
                count += 1;
                stack.push(inner);
            }
            Type::Map(key, value) => {
                count += 1;
                stack.push(key);
                stack.push(value);
            }
            Type::Named(_, args)
            | Type::Struct(_, args)
            | Type::Enum(_, args)
            | Type::Tuple(args) => {
                count += 1;
                stack.extend(args.iter());
            }
            Type::Fn(params, ret) => {
                count += 1;
                stack.extend(params.iter());
                stack.push(ret);
            }
            _ => count += 1,
        }
    }
    count
}

/// Replace every parameter that `subst` knows. Others stay `Param`. A
/// result of more than [`MAX_TYPE_PARTS`] parts is not built (v0.79): it
/// is `Error`, and [`TOO_LARGE`] says why.
pub(super) fn substitute(ty: &Type, subst: &Subst) -> Type {
    if subst.is_empty() {
        return ty.clone();
    }
    if substituted_parts(ty, subst, MAX_TYPE_PARTS) > MAX_TYPE_PARTS {
        TOO_LARGE.with(|flag| flag.set(true));
        return Type::Error;
    }
    substitute_within(ty, subst)
}

fn substitute_within(ty: &Type, subst: &Subst) -> Type {
    let substitute = substitute_within;
    match ty {
        Type::Param(name) => subst.get(name).cloned().unwrap_or_else(|| ty.clone()),
        Type::Array(inner) => Type::Array(Box::new(substitute(inner, subst))),
        Type::Ref(inner) => Type::Ref(Box::new(substitute(inner, subst))),
        Type::RefMut(inner) => Type::RefMut(Box::new(substitute(inner, subst))),
        Type::Struct(name, args) => Type::Struct(
            name.clone(),
            args.iter().map(|a| substitute(a, subst)).collect(),
        ),
        Type::Enum(name, args) => Type::Enum(
            name.clone(),
            args.iter().map(|a| substitute(a, subst)).collect(),
        ),
        Type::Map(key, value) => Type::Map(
            Box::new(substitute(key, subst)),
            Box::new(substitute(value, subst)),
        ),
        Type::Set(elem) => Type::Set(Box::new(substitute(elem, subst))),
        Type::Secret(inner) => Type::Secret(Box::new(substitute(inner, subst))),
        Type::Fn(params, ret) => Type::Fn(
            params.iter().map(|p| substitute(p, subst)).collect(),
            Box::new(substitute(ret, subst)),
        ),
        Type::Tuple(elems) => Type::Tuple(elems.iter().map(|e| substitute(e, subst)).collect()),
        other => other.clone(),
    }
}

/// Learn `subst` so that `pattern` becomes `actual`. Every `Param` in the
/// pattern is a parameter being inferred. `Error` matches anything.
pub(super) fn unify(pattern: &Type, actual: &Type, subst: &mut Subst) -> bool {
    match (pattern, actual) {
        // A parameter met only by an `Error` (v0.79) is known to be one,
        // so a use whose argument was already reported is not reported
        // again as a parameter that cannot be inferred.
        (Type::Param(name), Type::Error) => {
            subst.entry(name.clone()).or_insert(Type::Error);
            true
        }
        (_, Type::Error) | (Type::Error, _) => true,
        (Type::Param(name), _) => match subst.get(name) {
            Some(known) => known == actual || *known == Type::Error,
            None => {
                subst.insert(name.clone(), actual.clone());
                true
            }
        },
        (Type::Array(p), Type::Array(a))
        | (Type::Ref(p), Type::Ref(a))
        | (Type::RefMut(p), Type::RefMut(a)) => unify(p, a, subst),
        (Type::Map(pk, pv), Type::Map(ak, av)) => super::maps::unify_map((pk, pv), (ak, av), subst),
        (Type::Set(p), Type::Set(a)) => unify(p, a, subst),
        // v0.76: a secret's `T` exactly, currencies included.
        (Type::Secret(p), Type::Secret(a)) => unify(p, a, subst),
        (Type::Struct(pn, pa), Type::Struct(an, aa)) | (Type::Enum(pn, pa), Type::Enum(an, aa)) => {
            pn == an && pa.len() == aa.len() && pa.iter().zip(aa).all(|(p, a)| unify(p, a, subst))
        }
        (Type::Tuple(pe), Type::Tuple(ae)) => {
            pe.len() == ae.len() && pe.iter().zip(ae).all(|(p, a)| unify(p, a, subst))
        }
        (Type::Fn(pp, pr), Type::Fn(ap, ar)) => {
            pp.len() == ap.len()
                && pp.iter().zip(ap).all(|(p, a)| unify(p, a, subst))
                && unify(pr, ar, subst)
        }
        _ => pattern == actual,
    }
}

/// [`unify`] for two types that may differ in currencies (v0.75): a
/// parameter that is known agrees with a type that is the same but for
/// currencies, and so do the parts no parameter stands for. What is
/// learned is the type as it is, currencies and all.
fn unify_but_currencies(pattern: &Type, actual: &Type, subst: &mut Subst) -> bool {
    let all = |ps: &[Type], xs: &[Type], subst: &mut Subst| {
        ps.len() == xs.len()
            && ps
                .iter()
                .zip(xs)
                .all(|(p, a)| unify_but_currencies(p, a, subst))
    };
    match (pattern, actual) {
        // A parameter met only by an `Error` (v0.79) is known to be one,
        // so a use whose argument was already reported is not reported
        // again as a parameter that cannot be inferred.
        (Type::Param(name), Type::Error) => {
            subst.entry(name.clone()).or_insert(Type::Error);
            true
        }
        (_, Type::Error) | (Type::Error, _) => true,
        (Type::Param(name), _) => match subst.get(name) {
            Some(known) => {
                known.without_currency() == actual.without_currency() || *known == Type::Error
            }
            None => {
                subst.insert(name.clone(), actual.clone());
                true
            }
        },
        (Type::Array(p), Type::Array(a))
        | (Type::Ref(p), Type::Ref(a))
        | (Type::RefMut(p), Type::RefMut(a))
        | (Type::Set(p), Type::Set(a)) => unify_but_currencies(p, a, subst),
        // v0.76: no currency inside a secret gives way.
        (Type::Secret(p), Type::Secret(a)) => unify(p, a, subst),
        (Type::Map(pk, pv), Type::Map(ak, av)) => {
            unify_but_currencies(pk, ak, subst) && unify_but_currencies(pv, av, subst)
        }
        (Type::Struct(pn, pa), Type::Struct(an, aa)) | (Type::Enum(pn, pa), Type::Enum(an, aa)) => {
            pn == an && all(pa, aa, subst)
        }
        (Type::Tuple(pe), Type::Tuple(ae)) => all(pe, ae, subst),
        (Type::Fn(pp, pr), Type::Fn(ap, ar)) => {
            all(pp, ap, subst) && unify_but_currencies(pr, ar, subst)
        }
        _ => pattern.without_currency() == actual.without_currency(),
    }
}

/// Names of the parameters a type mentions.
pub(super) fn vars_of(ty: &Type) -> HashSet<String> {
    let mut out = HashSet::new();
    collect_vars(ty, &mut out);
    out
}

fn collect_vars(ty: &Type, out: &mut HashSet<String>) {
    match ty {
        Type::Param(name) => {
            out.insert(name.clone());
        }
        Type::Array(inner) | Type::Ref(inner) | Type::RefMut(inner) => collect_vars(inner, out),
        Type::Struct(_, args) | Type::Enum(_, args) => {
            for arg in args {
                collect_vars(arg, out);
            }
        }
        Type::Map(key, value) => {
            collect_vars(key, out);
            collect_vars(value, out);
        }
        Type::Set(elem) | Type::Secret(elem) => collect_vars(elem, out),
        Type::Fn(params, ret) => {
            for param in params {
                collect_vars(param, out);
            }
            collect_vars(ret, out);
        }
        Type::Tuple(elems) => {
            for elem in elems {
                collect_vars(elem, out);
            }
        }
        _ => {}
    }
}

/// The built-in types written like declared ones, which no program may
/// declare again: `Map` (v0.19), `Set` (v0.38), `money` (v0.46),
/// `range` (v0.58), and `date` (v0.73). A declaration is judged by its declared name, so a file
/// reached through an import alias (v0.53) cannot declare them either.
pub(super) fn is_builtin_type_name(name: &str) -> bool {
    matches!(
        declared_name(name),
        "Map" | "Set" | "money" | "range" | "date" | "secret"
    )
}

/// The names of the built-ins of secret values (v0.76), which no struct,
/// enum, trait, or constant may have either, in any file: a call
/// `reveal(s)` always means the built-in, which `@allow(reveal)` is found
/// by. (`secret` is a built-in type name as well.)
pub(super) fn is_secret_builtin_name(name: &str) -> bool {
    matches!(
        declared_name(name),
        "secret" | "reveal" | "mask" | "redact" | "env_secret"
    )
}

/// The codes of the currency table that `written` is probably meant to
/// be (v0.75): the same letters in another case, or one letter away.
fn near_codes(written: &str) -> Vec<&'static str> {
    let upper = written.to_ascii_uppercase();
    if let Some(currency) = crate::money::find_currency(&upper) {
        return vec![currency.code];
    }
    let letters: Vec<char> = upper.chars().collect();
    crate::money::CURRENCIES
        .iter()
        .map(|c| c.code)
        .filter(|code| {
            let other: Vec<char> = code.chars().collect();
            letters.len() == other.len()
                && letters.iter().zip(&other).filter(|(a, b)| a != b).count() == 1
        })
        .collect()
}
