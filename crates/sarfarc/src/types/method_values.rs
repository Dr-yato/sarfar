//! Functions and methods named as values (v0.25, methods since v0.50).
//!
//! `inc` names a declared function and `Point.norm` a method or associated
//! function of a struct, an enum, or a built-in type that implements a
//! trait (`int.label`). Either is a value of the function's type, with a
//! method's receiver as the first parameter, typed as `self` is: `fn(&Point)
//! -> int`. The checker records it as [`Expr::FuncRef`] to the function
//! (`Point.norm` is a plain function after desugaring), so the move checker
//! and the interpreter need nothing new.
//!
//! Two rules make the common uses work:
//!
//! - **Type arguments.** A generic function, or a method of a generic type
//!   (`Pair.swap`, `Option.is_some`), takes its type arguments from the
//!   function type expected where it is named, as `Option.None` does. One
//!   with trait bounds is never a value: it is copied per type before the
//!   program runs, and a value would not say which copy.
//! - **Lending.** Where the expected function type takes a parameter by
//!   value, `T`, and the named function takes it as `&T`, the value is used
//!   at the expected type: it takes its argument like any `fn(T)` and lends
//!   it for the call, as a temporary receiver is lent (v0.17). So
//!   `map(&points, Point.norm)` works although `map` passes copies. A
//!   `&mut T` parameter is never lent a copy: the change would be lost.
//!
//! `value.method` without a call would be a bound method, which SARFAR does
//! not have (`SFR-E0073`).

use super::generics::{substitute, unify, vars_of, Subst};
use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

/// `ty` as shown in a message, with a part not known yet as `_`.
fn shown(ty: &Type) -> String {
    ty.to_string().replace("<error>", "_")
}

/// `a, b, and c`.
fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}

impl Checker {
    /// The type named by `recv` in `recv.field` when that names a method or
    /// associated function through its type: a struct, an enum (where
    /// `field` is not a variant), or a built-in type that may implement a
    /// trait (v0.50). An enum with neither a variant nor a function of that
    /// name is left to the variant rules, which report it.
    pub(super) fn method_path(&self, recv: &Expr, field: &str) -> Option<String> {
        let type_name = self.type_path(recv)?;
        if let Some(variants) = self.enums.get(&type_name) {
            if variants.iter().any(|(v, _)| v == field)
                || !self.functions.contains_key(&method_key(&type_name, field))
            {
                return None;
            }
        }
        Some(type_name)
    }

    /// `Type.name` without a call (v0.50).
    pub(super) fn synth_method_value(
        &mut self,
        type_name: &str,
        field: &str,
        field_span: Span,
        span: Span,
        want: Option<&Type>,
    ) -> Type {
        let key = method_key(type_name, field);
        if !self.functions.contains_key(&key) {
            self.no_method(type_name, field, field_span, &[]);
            return Type::Error;
        }
        self.fn_value(&key, span, want)
    }

    /// What a message calls the function registered as `key`.
    fn fn_noun(&self, key: &str) -> &'static str {
        if !key.contains('.') {
            "function"
        } else if self.self_methods.contains(key) {
            "method"
        } else {
            "associated function"
        }
    }

    /// The function or method registered as `key`, named as a value at
    /// `span` where `want` is expected (an unknown part of it `Error`).
    /// Returns the type it has there; hover shows its own type, recorded
    /// in `fn_value_types`.
    pub(super) fn fn_value(&mut self, key: &str, span: Span, want: Option<&Type>) -> Type {
        let Some(sig) = self.functions.get(key).cloned() else {
            return Type::Error;
        };
        let noun = self.fn_noun(key);
        if !sig.bounds.is_empty() {
            self.emit(
                ErrorId::NotAFunction,
                span,
                format!("the {noun} `{key}` has trait bounds, so it cannot be used as a value"),
                Some(format!("A function with bounds is copied for each type it is called with, before the program runs, and a value would not say which copy. Wrap the call in a closure with the types you need, for example `fn(x: int) -> string {{ {key}(x) }}`.")),
                None,
                Some("function with bounds".into()),
            );
            return Type::Error;
        }
        let whole = Type::Fn(sig.params.clone(), Box::new(sig.ret.clone()));
        let own = if vars_of(&whole).is_empty() {
            whole
        } else if let Some(want @ Type::Fn(wants, _)) = want
            .map(Type::referent)
            .filter(|w| matches!(w, Type::Fn(wants, _) if wants.len() != sig.params.len()))
        {
            // Nothing to learn from a function type of another arity.
            self.emit(
                ErrorId::TypeMismatch,
                span,
                format!("type mismatch: expected `{}`, found `{whole}`", shown(want)),
                Some(format!(
                    "`{key}` takes {} parameter(s), and the expected type {}. Wrap the call in a closure that takes what is expected.",
                    sig.params.len(),
                    wants.len()
                )),
                Some(shown(want)),
                Some(whole.to_string()),
            );
            return Type::Error;
        } else {
            match self.instantiate(&whole, want) {
                Ok(ty) => ty,
                Err(missing) => {
                    self.generic_value(key, noun, &whole, &missing, want, span);
                    return Type::Error;
                }
            }
        };
        if sig.ret.is_ref() {
            self.ref_outside_param(span, &sig.ret, "as the result of a function value");
            return Type::Error;
        }
        if own.contains_error() {
            return Type::Error;
        }
        self.rewrites.insert(
            span,
            Expr::FuncRef {
                name: key.to_string(),
                span,
            },
        );
        self.fn_value_types.insert(span, own.clone());
        self.lend(own, want, key, span)
    }

    /// The type of a generic function value, with the type arguments the
    /// expected function type gives: each parameter first, then the result.
    /// A parameter the function borrows, `&T`, against an owned one, `T`,
    /// learns from `T`, as [`Self::lend`] will use it. `Err` holds the type
    /// parameters nothing fixed, sorted.
    fn instantiate(&self, whole: &Type, want: Option<&Type>) -> Result<Type, Vec<String>> {
        let mut subst = Subst::new();
        if let (Type::Fn(params, ret), Some(Type::Fn(wants, want_ret))) =
            (whole, want.map(Type::referent))
        {
            if params.len() == wants.len() {
                let pairs = params
                    .iter()
                    .zip(wants)
                    .map(|(p, w)| match p {
                        Type::Ref(inner) if !w.is_ref() => (inner.as_ref(), w),
                        _ => (p, w),
                    })
                    .chain(std::iter::once((ret.as_ref(), want_ret.as_ref())));
                for (pattern, actual) in pairs {
                    // A part that does not fit learns nothing; the type of
                    // the whole is compared afterwards and reported then.
                    let mut trial = subst.clone();
                    if unify(pattern, actual, &mut trial) {
                        subst = trial;
                    }
                }
            }
        }
        // A type argument is never a borrow (`SFR-E0031`), and one only
        // partly known is not known.
        subst.retain(|_, ty| !ty.contains_ref() && !ty.contains_error());
        let mut missing: Vec<String> = vars_of(whole)
            .into_iter()
            .filter(|v| !subst.contains_key(v))
            .collect();
        if missing.is_empty() {
            return Ok(substitute(whole, &subst));
        }
        missing.sort();
        Err(missing)
    }

    /// `SFR-E0010`: a generic function or method named as a value where the
    /// expected type does not fix its type parameters.
    fn generic_value(
        &mut self,
        key: &str,
        noun: &str,
        whole: &Type,
        missing: &[String],
        want: Option<&Type>,
        span: Span,
    ) {
        let what = if missing.len() == 1 {
            format!("its type parameter {}", missing[0])
        } else {
            format!("its type parameters {}", missing.join(", "))
        };
        let (why, expected) = match want.map(Type::referent) {
            Some(want @ Type::Fn(..)) => (
                format!("the expected `{}` does not fix {what}", shown(want)),
                Some(shown(want)),
            ),
            _ => (format!("nothing fixes {what}"), None),
        };
        self.emit(
            ErrorId::NotAFunction,
            span,
            format!("the generic {noun} `{key}` cannot be used as a value here: {why}"),
            Some(format!(
                "Use it where a function type fixes {}, as in `f: {whole} := {key}` with the types you mean, or wrap the call in a closure with written types.",
                listed(missing)
            )),
            expected,
            Some(format!("generic {noun}")),
        );
    }

    /// `own`, the type of a named function value, as it is used where
    /// `want` is expected: each `&T` parameter where `want` takes the
    /// parameter by value becomes `T` (the value lends its argument for
    /// the call). A `&mut T` parameter against `T` is reported here, with
    /// a message about the lost change, and gives `Error`.
    fn lend(&mut self, own: Type, want: Option<&Type>, key: &str, span: Span) -> Type {
        let (Type::Fn(params, ret), Some(Type::Fn(wants, _))) = (&own, want.map(Type::referent))
        else {
            return own;
        };
        if params.len() != wants.len() {
            return own;
        }
        let mut lent = Vec::with_capacity(params.len());
        for (param, w) in params.iter().zip(wants) {
            match param {
                Type::Ref(inner) if !w.is_ref() => lent.push((**inner).clone()),
                Type::RefMut(inner) if **inner == *w => {
                    let want = want.map(shown).unwrap_or_default();
                    self.emit(
                        ErrorId::TypeMismatch,
                        span,
                        format!("`{key}` changes its argument through `{param}`, so it cannot take a copy of a `{inner}` as the expected `{want}` gives it"),
                        Some(format!("A change to a copy would be lost. To change the elements of an array in place, loop over them with `for x in &mut xs {{ ... }}` and call `{key}` there; otherwise wrap the call in a closure that says what to do with each copy.")),
                        Some(want),
                        Some(own.to_string()),
                    );
                    return Type::Error;
                }
                other => lent.push(other.clone()),
            }
        }
        Type::Fn(lent, ret.clone())
    }

    /// True when `value` is a built-in's name alone, which is not a value
    /// (`SFR-E0010`): no local, constant, function, or type has the name.
    pub(super) fn names_builtin(&self, value: &Expr) -> bool {
        let Expr::Name { name, .. } = value else {
            return false;
        };
        crate::builtins::Builtin::from_name(name).is_some()
            && self.lookup(name).is_none()
            && !self.consts.contains_key(name)
            && !self.functions.contains_key(name)
            && !self.structs.contains_key(name)
            && !self.enums.contains_key(name)
    }

    /// True when `value` names a function or method as a value, or a
    /// variant with fields where one may be meant: what
    /// [`Self::check_fn_value_against`] checks.
    pub(super) fn names_fn_value(&self, value: &Expr) -> bool {
        match value {
            Expr::Name { name, .. } => {
                self.lookup(name).is_none()
                    && !self.consts.contains_key(name)
                    && self.functions.contains_key(name)
            }
            Expr::Field { recv, field, .. } => {
                self.method_path(recv, field).is_some()
                    || self.trait_path(recv).is_some()
                    || self.enum_path(recv).is_some_and(|e| {
                        self.enums.get(&e).is_some_and(|variants| {
                            variants
                                .iter()
                                .any(|(v, fields)| v == field && !fields.is_empty())
                        })
                    })
            }
            _ => false,
        }
    }

    /// A named function value as an argument of a generic call, checked
    /// against `pattern`, a parameter type that may name type parameters
    /// `subst` does not know yet. The known part of the pattern is what is
    /// expected; the value's type then teaches the rest, as any argument's
    /// does. Returns false after a mismatch, which has been reported.
    pub(super) fn check_fn_value_against(
        &mut self,
        value: &Expr,
        pattern: &Type,
        subst: &mut Subst,
    ) -> bool {
        // `synth` would have consumed these; this path does not go through it.
        self.allow_borrow = false;
        self.tail_ok = false;
        self.result_hint = None;
        let mut holes = subst.clone();
        for var in vars_of(pattern) {
            holes.entry(var).or_insert(Type::Error);
        }
        let want = substitute(pattern, &holes);
        let actual = match value {
            Expr::Name { name, span } => self.fn_value(name, *span, Some(&want)),
            Expr::Field {
                recv,
                field,
                field_span,
                span,
            } => match self.method_path(recv, field) {
                Some(type_name) => {
                    self.synth_method_value(&type_name, field, *field_span, *span, Some(&want))
                }
                // `Trait.name` (v0.56), which is not a value.
                None if self.trait_path(recv).is_some() => {
                    let trait_name = self.trait_path(recv).unwrap_or_default();
                    self.trait_method_value(&trait_name, field, *span, Some(&want));
                    Type::Error
                }
                None => {
                    let enum_name = self.enum_path(recv).unwrap_or_default();
                    self.synth_unit_variant(&enum_name, field, *field_span, Some(&want))
                }
            },
            _ => Type::Error,
        };
        self.record_type(value, &actual);
        if actual == Type::Error {
            return true;
        }
        let before: std::collections::HashSet<String> = subst.keys().cloned().collect();
        if unify(pattern, &actual, subst) {
            return self.no_borrow_arguments(value, subst, &before);
        }
        let shown = substitute(pattern, subst);
        self.type_mismatch(value.span(), &shown, &actual);
        false
    }

    /// `SFR-E0073`: `recv.field` without a call, where `field` is a method
    /// or associated function of the receiver's type, not a field. Returns
    /// true when it reported one.
    pub(super) fn bound_method_value(
        &mut self,
        recv: &Expr,
        recv_ty: &Type,
        field: &str,
        span: Span,
    ) -> bool {
        let text = crate::pretty::expr_text(recv);
        let ty = recv_ty.referent();
        let owner = match ty {
            Type::Struct(name, _) => {
                let is_field = self
                    .structs
                    .get(name)
                    .is_some_and(|fields| fields.iter().any(|(f, _)| f == field));
                if is_field {
                    return false;
                }
                name.clone()
            }
            Type::Enum(name, _) => name.clone(),
            Type::Param(param) => {
                return self.bound_method_through_param(&text, param, field, span)
            }
            // A `dyn` (v0.56) has the methods of its traits.
            Type::Dyn(traits) => {
                let traits = traits.clone();
                return self.bound_method_through_dyn(&text, &traits, ty, field, span);
            }
            Type::Map(..) | Type::Set(..) => {
                return self.built_in_method_value(&text, ty, field, span)
            }
            other => match super::traits::builtin_impl_name(other) {
                Some(name) => name.to_string(),
                None => return false,
            },
        };
        let key = method_key(&owner, field);
        let Some(sig) = self.functions.get(&key).cloned() else {
            return false;
        };
        let whole = Type::Fn(sig.params.clone(), Box::new(sig.ret.clone()));
        // The method's types with the receiver's type arguments.
        let subst: Subst = match ty {
            Type::Struct(name, args) | Type::Enum(name, args) => self.args_subst(name, args),
            _ => Subst::new(),
        };
        let own = substitute(&whole, &subst);
        let message = format!("`{text}.{field}` takes the method `{key}` from a value without calling it; a method value is named through its type");
        if !self.self_methods.contains(&key) {
            self.emit(
                ErrorId::BoundMethodValue,
                span,
                format!("`{text}.{field}` names the associated function `{key}` through a value"),
                Some(format!(
                    "An associated function takes no receiver. Name it through its type: `{key}`."
                )),
                None,
                Some(own.to_string()),
            );
            return true;
        }
        let names = self.param_names.get(&key).cloned().unwrap_or_default();
        let rest: Vec<(String, Type)> = sig
            .params
            .iter()
            .enumerate()
            .skip(1)
            .map(|(i, ty)| {
                let name = names.get(i).cloned().unwrap_or_else(|| format!("a{i}"));
                (name, substitute(ty, &subst))
            })
            .collect();
        let args: Vec<&str> = rest.iter().map(|(n, _)| n.as_str()).collect();
        let lent = match sig.params.first() {
            Some(Type::Ref(_)) => format!("&{text}"),
            Some(Type::RefMut(_)) => format!("&mut {text}"),
            _ => text.clone(),
        };
        let call = std::iter::once(lent.as_str())
            .chain(args.iter().copied())
            .collect::<Vec<_>>()
            .join(", ");
        let through = format!(
            "Name the method through its type, `{key}`, and pass the receiver first when calling it: `{key}({call})`."
        );
        let fix = if matches!(sig.params.first(), Some(Type::RefMut(_))) {
            // A closure could not change the copy of the receiver it keeps.
            through
        } else {
            let params: Vec<String> = rest.iter().map(|(n, t)| format!("{n}: {t}")).collect();
            format!(
                "{through} Or wrap the call in a closure: `fn({}) {{ {text}.{field}({}) }}`.",
                params.join(", "),
                args.join(", ")
            )
        };
        self.emit(
            ErrorId::BoundMethodValue,
            span,
            message,
            Some(fix),
            None,
            Some(own.to_string()),
        );
        true
    }

    /// `x.describe` for `x` of a type parameter whose bound declares the
    /// method: there is no type to name it through, only a closure.
    fn bound_method_through_param(
        &mut self,
        text: &str,
        param: &str,
        field: &str,
        span: Span,
    ) -> bool {
        let provider = self
            .bounds_scope
            .iter()
            .filter(|(p, _)| p == param)
            .find_map(|(_, t)| {
                let info = self.traits.get(t)?;
                let (_, sig) = info.methods.iter().find(|(m, _)| m == field)?;
                Some((t.clone(), sig.clone()))
            });
        let Some((trait_name, sig)) = provider else {
            return false;
        };
        let names = self.trait_param_names(&trait_name, field);
        let mut subst = Subst::new();
        subst.insert("Self".to_string(), Type::Param(param.to_string()));
        let rest: Vec<(String, Type)> = sig
            .params
            .iter()
            .enumerate()
            .skip(1)
            .map(|(i, ty)| {
                let name = names.get(i).cloned().unwrap_or_else(|| format!("a{i}"));
                (name, substitute(ty, &subst))
            })
            .collect();
        let params: Vec<String> = rest.iter().map(|(n, t)| format!("{n}: {t}")).collect();
        let args: Vec<&str> = rest.iter().map(|(n, _)| n.as_str()).collect();
        let own = substitute(&Type::Fn(sig.params, Box::new(sig.ret)), &subst);
        self.emit(
            ErrorId::BoundMethodValue,
            span,
            format!("`{text}.{field}` takes the method `{field}` of trait `{trait_name}` from a value without calling it"),
            Some(format!(
                "A method value is named through a type, and `{param}` is only known by its bounds. Wrap the call in a closure: `fn({}) {{ {text}.{field}({}) }}`.",
                params.join(", "),
                args.join(", ")
            )),
            None,
            Some(own.to_string()),
        );
        true
    }

    /// `s.area` without a call, for `s` a `dyn` (v0.56): there are no bound
    /// methods, and a `dyn` value's type is only known when it runs.
    fn bound_method_through_dyn(
        &mut self,
        text: &str,
        traits: &[String],
        ty: &Type,
        field: &str,
        span: Span,
    ) -> bool {
        let Some((trait_name, own, names)) = self.trait_method_of(traits, field, ty) else {
            return false;
        };
        let Type::Fn(params, _) = &own else {
            return false;
        };
        let rest: Vec<(String, &Type)> = params
            .iter()
            .enumerate()
            .skip(1)
            .map(|(i, ty)| (names.get(i).cloned().unwrap_or_else(|| format!("a{i}")), ty))
            .collect();
        let shown: Vec<String> = rest.iter().map(|(n, t)| format!("{n}: {t}")).collect();
        let args: Vec<&str> = rest.iter().map(|(n, _)| n.as_str()).collect();
        self.emit(
            ErrorId::BoundMethodValue,
            span,
            format!("`{text}.{field}` takes the method `{field}` of trait `{trait_name}` from a value without calling it"),
            Some(format!(
                "A method value is named through a type, and a `{ty}` is only known by its traits. Wrap the call in a closure: `fn({}) {{ {text}.{field}({}) }}`.",
                shown.join(", "),
                args.join(", ")
            )),
            None,
            Some(own.to_string()),
        );
        true
    }

    /// `m.get` for a map or set: a built-in method, never a value.
    fn built_in_method_value(&mut self, text: &str, ty: &Type, field: &str, span: Span) -> bool {
        let family = if matches!(ty, Type::Map(..)) {
            "Map"
        } else {
            "Set"
        };
        let Some(builtin) = Builtin::from_name(&format!("{family}.{field}")) else {
            return false;
        };
        let params: Vec<(&str, String)> = match ty {
            Type::Map(key, value) => match field {
                "insert" => vec![("key", key.to_string()), ("value", value.to_string())],
                "get" | "has" | "remove" => vec![("key", key.to_string())],
                _ => Vec::new(),
            },
            Type::Set(elem) => match field {
                "insert" | "has" | "remove" => vec![("value", elem.to_string())],
                "union" | "intersection" | "difference" => vec![("other", format!("&{ty}"))],
                _ => Vec::new(),
            },
            _ => Vec::new(),
        };
        let args: Vec<&str> = params.iter().map(|(n, _)| *n).collect();
        let call = format!("{text}.{field}({})", args.join(", "));
        let fix = if builtin.reads_only() {
            let written: Vec<String> = params.iter().map(|(n, t)| format!("{n}: {t}")).collect();
            format!(
                "Call it where the value is needed, `{call}`, or wrap the call in a closure: `fn({}) {{ {call} }}`.",
                written.join(", ")
            )
        } else {
            format!(
                "Call it where it is needed: `{call}`. A closure could not change the {} it keeps.",
                family.to_lowercase()
            )
        };
        self.emit(
            ErrorId::BoundMethodValue,
            span,
            format!("`{text}.{field}` takes the built-in method `{field}` of `{ty}` from a value without calling it"),
            Some(fix),
            None,
            None,
        );
        true
    }
}
