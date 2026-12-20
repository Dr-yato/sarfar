//! Secret values (v0.76): which types hold a secret, and `SFR-E0117`
//! where one would be shown or read. See `docs/secrets.md`.
//!
//! The rule has one shape everywhere: a value whose type holds a
//! `secret[T]` (the type itself, an element, a map value, a tuple's part,
//! an `Option`'s value, or a field or variant of a declared struct or enum,
//! at any depth) may be moved, copied as `T` allows, stored, passed,
//! returned, and compared with `==` or `!=` against a value of the same
//! type. Anything that would turn its content into text, a number, a
//! `bool` other than equality, or an order is refused here, with the
//! replacement to write. What a type parameter or a `dyn` hides from this
//! pass is stopped by the interpreter (`crate::secrets`).

use std::collections::HashSet;

use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::pretty::expr_text;

/// How many characters the fixes ask `mask` to keep: the last four, as a
/// bank shows an account (`****1234`).
pub(super) const MASK_KEEP: usize = 4;

impl Checker {
    /// Whether a value of `ty` holds a secret anywhere, through the
    /// declarations of structs and enums too (v0.76). A function type
    /// holds none: it only takes or returns one. A type parameter and a
    /// `dyn` are not known here; the interpreter looks at their values.
    pub(super) fn holds_secret(&self, ty: &Type) -> bool {
        let mut seen: HashSet<String> = HashSet::new();
        self.find_secret(ty, &mut seen)
    }

    fn find_secret(&self, ty: &Type, seen: &mut HashSet<String>) -> bool {
        match ty {
            Type::Secret(_) => true,
            Type::Array(inner) | Type::Ref(inner) | Type::RefMut(inner) | Type::Set(inner) => {
                self.find_secret(inner, seen)
            }
            Type::Map(key, value) => self.find_secret(key, seen) || self.find_secret(value, seen),
            Type::Tuple(elems) => elems.iter().any(|e| self.find_secret(e, seen)),
            Type::Named(name, args) => {
                name == "secret" || args.iter().any(|a| self.find_secret(a, seen))
            }
            Type::Struct(name, args) | Type::Enum(name, args) => {
                if args.iter().any(|a| self.find_secret(a, seen)) {
                    return true;
                }
                if !seen.insert(name.clone()) {
                    return false;
                }
                let fields: Vec<Type> = match self.structs.get(name) {
                    Some(fields) => fields.iter().map(|(_, t)| t.clone()).collect(),
                    None => self
                        .enums
                        .get(name)
                        .map(|variants| {
                            variants
                                .iter()
                                .flat_map(|(_, fields)| fields.iter().map(|(_, t)| t.clone()))
                                .collect()
                        })
                        .unwrap_or_default(),
                };
                fields.iter().any(|t| self.find_secret(t, seen))
            }
            _ => false,
        }
    }

    /// `SFR-E0117` when `expr`, of type `ty`, holds a secret and `what`
    /// would show it as text: `echo`, `print`, `to_string`, interpolation,
    /// `+` with a string, `panic`, `write_file`. The fix writes `mask` (a
    /// `secret[string]` or `secret[int]`) or `redact` (anything else) in
    /// place of the expression, and names `reveal` for a file that must
    /// show the whole value. Returns whether it reported.
    pub(super) fn secret_shown(&mut self, expr: &Expr, ty: &Type, what: &str) -> bool {
        if !self.holds_secret(ty) {
            return false;
        }
        let text = expr_text(expr);
        // The first fix always runs and discloses nothing; `mask` comes
        // second, for values long enough; `reveal` last (review of v0.76).
        let mut fix = format!(
            "Write `redact({text})` in place of `{text}`: {}, for any value.",
            shown_meaning(ty)
        );
        if matches!(ty.referent(), Type::Secret(inner) if matches!(**inner, Type::String | Type::Int))
        {
            fix.push_str(&format!(
                " For a value of {} characters or more, write `mask({text}, {MASK_KEEP})` in place of `{text}`: it shows `****` and its last {MASK_KEEP}, and stops the program for a shorter one.",
                MASK_KEEP * 2
            ));
        }
        if matches!(ty.referent(), Type::Secret(_)) {
            fix.push_str(&format!(" To show the whole value, write `reveal({text})` in place of `{text}` and declare `@allow(reveal)` at the top of this file, where a reviewer reads it."));
        } else {
            fix.push_str(" To show a secret in it whole, take that secret out with `reveal(...)` and declare `@allow(reveal)` at the top of this file, where a reviewer reads it.");
        }
        self.emit(
            ErrorId::SecretShown,
            expr.span(),
            format!("{what} would show {}", described(&text, ty)),
            Some(fix),
            Some("a value without a secret".into()),
            Some(ty.to_string()),
        );
        true
    }

    /// `SFR-E0117` when `expr`, of type `ty`, holds a secret and `what`
    /// would read its content: a text or number built-in, an operator, an
    /// ordered comparison, a field, an index, a loop. The fix takes the
    /// value out with `reveal`, or checks it before `secret(...)` wraps
    /// it. Returns whether it reported.
    pub(super) fn secret_read(&mut self, expr: &Expr, ty: &Type, what: &str) -> bool {
        if !self.holds_secret(ty) {
            return false;
        }
        let text = expr_text(expr);
        let fix = read_fix(&text, ty);
        self.emit(
            ErrorId::SecretShown,
            expr.span(),
            format!("{what} would read {}", described(&text, ty)),
            Some(fix),
            Some("a value without a secret".into()),
            Some(ty.to_string()),
        );
        true
    }

    /// `SFR-E0117` for a secret as a map key or a set value (v0.76): a
    /// map keeps its keys in order and lists them with `keys()`, so the
    /// order of the entries, and with it the content, would show.
    pub(super) fn secret_key(&mut self, span: crate::span::Span, ty: &Type, what: &str) {
        self.emit(
            ErrorId::SecretShown,
            span,
            format!("`{ty}` cannot be {what}: the keys of a map and the values of a set are kept in order, and the order shows what they hold"),
            Some("Key the map by a plain id, such as a customer number, and keep the secret in the value: `Map[string, secret[string]]`. To find a secret, keep the secrets in an array and compare with `==`.".into()),
            Some("int, string, or date".into()),
            Some(ty.to_string()),
        );
    }

    /// `SFR-E0117` for an operator with a secret operand (review of
    /// v0.76): one diagnostic for the whole expression, whose fix takes
    /// every secret operand out with `reveal`, so one paste is enough.
    pub(super) fn secret_operands(
        &mut self,
        expr: &Expr,
        op: BinOp,
        left: &Expr,
        right: &Expr,
        l: &Type,
        r: &Type,
    ) {
        let symbol = op.symbol();
        let side = |e: &Expr, t: &Type| {
            let text = crate::pretty::operand_text(e);
            if matches!(t, Type::Secret(_)) {
                format!("reveal({})", expr_text(e))
            } else {
                text
            }
        };
        let (first, first_ty) = if matches!(l, Type::Secret(_)) {
            (left, l)
        } else {
            (right, r)
        };
        let whole = expr_text(expr);
        let fixed = format!("{} {symbol} {}", side(left, l), side(right, r));
        self.emit(
            ErrorId::SecretShown,
            expr.span(),
            format!(
                "`{symbol}` would read {}",
                described(&expr_text(first), first_ty)
            ),
            Some(format!(
                "Write `{fixed}` in place of `{whole}` and declare `@allow(reveal)` at the top of this file, where a reviewer reads it; or do this with the plain values before `secret(...)` wraps them."
            )),
            Some("a value without a secret".into()),
            Some(first_ty.to_string()),
        );
    }

    /// `SFR-E0007` for a struct, enum, trait, or constant named like a
    /// built-in of secret values (v0.76).
    pub(super) fn secret_name_taken(&mut self, name: &str, span: crate::span::Span) {
        let bare = crate::ast::declared_name(name);
        self.emit(
            ErrorId::DuplicateDef,
            span,
            format!("`{bare}` is a built-in of secret values and cannot be the name of a type, a trait, or a constant"),
            Some(format!("Give it a name of its own, such as `{bare}_of`, here and wherever it is used.")),
            None,
            None,
        );
    }

    /// `SFR-E0117` for reading the secret `expr` where `with` is what to
    /// write in place of it.
    pub(super) fn secret_read_as(&mut self, expr: &Expr, ty: &Type, what: &str, with: String) {
        let text = expr_text(expr);
        self.emit(
            ErrorId::SecretShown,
            expr.span(),
            format!("{what} would read {}", described(&text, ty)),
            Some(format!(
                "Write `{with}` in place of `{text}` and declare `@allow(reveal)` at the top of this file, where a reviewer reads it; or do this with the plain value before `secret(...)` wraps it."
            )),
            Some("a value without a secret".into()),
            Some(ty.to_string()),
        );
    }

    /// A value of `actual` where `expected` is wanted, one of them a
    /// secret and the other not (v0.76): `SFR-E0117` when the secret would
    /// be read as a plain value, `SFR-E0008` with `secret(...)` written
    /// around the value when a plain value goes where a secret is wanted.
    /// Returns whether it reported.
    pub(super) fn secret_mismatch(&mut self, expr: &Expr, expected: &Type, actual: &Type) -> bool {
        let (holds_actual, holds_expected) =
            (self.holds_secret(actual), self.holds_secret(expected));
        // A secret is the reason only when the value, with its secrets
        // written as their `T`s, would fit.
        let plain = actual.without_secrets();
        let fits = plain.without_currency() == expected.without_currency()
            || matches!(expected, Type::Ref(inner) if inner.without_currency() == plain.without_currency());
        if holds_actual && !holds_expected && fits {
            if let Some(what) = self.secret_display.take() {
                return self.secret_shown(expr, actual, what);
            }
            return self.secret_read(expr, actual, "using it as a plain value");
        }
        // Two secrets that differ in a currency inside: nothing widens
        // inside a secret, so the amount is taken out and wrapped again
        // where the place's type is wanted, and its currency is checked
        // as it enters (`SFR-E0108`).
        if let (Type::Secret(want), Type::Secret(got)) = (expected, actual) {
            if want.without_currency() == got.without_currency() {
                let text = expr_text(expr);
                self.emit(
                    ErrorId::TypeMismatch,
                    expr.span(),
                    format!("type mismatch: expected `{expected}`, found `{actual}`: no currency widens or narrows inside a secret"),
                    Some(format!(
                        "Write `secret(reveal({text}))` in place of `{text}`, with `@allow(reveal)` at the top of this file: the amount is checked for the currency of `{expected}` as it enters. Or declare the place `{actual}`."
                    )),
                    Some(expected.to_string()),
                    Some(actual.to_string()),
                );
                return true;
            }
        }
        if let Type::Secret(inner) = expected {
            if **inner == *actual || (!holds_actual && inner.without_currency() == *actual) {
                let text = expr_text(expr);
                self.emit(
                    ErrorId::TypeMismatch,
                    expr.span(),
                    format!("type mismatch: expected `{expected}`, found `{actual}`"),
                    Some(format!(
                        "Wrap the value: write `secret({text})` in place of `{text}`."
                    )),
                    Some(expected.to_string()),
                    Some(actual.to_string()),
                );
                return true;
            }
        }
        false
    }

    /// `==` or `!=` between a secret and a plain value of its type
    /// (v0.76): the plain side is wrapped in the fix, so the comparison is
    /// one of two secrets, which is allowed.
    pub(super) fn secret_compared(
        &mut self,
        op: BinOp,
        left: &Expr,
        right: &Expr,
        l: &Type,
        r: &Type,
    ) -> bool {
        let symbol = op.symbol();
        let (lt, rt) = (
            crate::pretty::operand_text(left),
            crate::pretty::operand_text(right),
        );
        // The secret side first in the message.
        let (secret_text, secret_ty, plain_text, plain_ty) = if matches!(l, Type::Secret(_)) {
            (&lt, l, &rt, r)
        } else {
            (&rt, r, &lt, l)
        };
        let fixed = match (l, r) {
            (Type::Secret(inner), plain) if **inner == *plain => {
                format!("{lt} {symbol} secret({})", expr_text(right))
            }
            (plain, Type::Secret(inner)) if **inner == *plain => {
                format!("secret({}) {symbol} {rt}", expr_text(left))
            }
            // Two secrets that differ in a currency inside.
            (Type::Secret(a), Type::Secret(b)) if a.without_currency() == b.without_currency() => {
                self.emit(
                    ErrorId::TypeMismatch,
                    left.span().merge(right.span()),
                    format!("cannot compare `{l}` with `{r}` using `{symbol}`: no currency widens or narrows inside a secret"),
                    Some(format!(
                        "Write `reveal({}) {symbol} reveal({})` with `@allow(reveal)` at the top of this file, which compares the two amounts and their currencies; or give both secrets one type.",
                        expr_text(left),
                        expr_text(right)
                    )),
                    Some(l.to_string()),
                    Some(r.to_string()),
                );
                return true;
            }
            _ => {
                let what = format!("`{symbol}`");
                return match (self.holds_secret(l), self.holds_secret(r)) {
                    (true, false) => self.secret_read(left, l, &what),
                    (false, true) => self.secret_read(right, r, &what),
                    _ => false,
                };
            }
        };
        let mut fix = format!("Compare two secrets of one type: `{fixed}`.");
        fix.push_str(" The result is a plain `bool`, so the comparison tells the program something about the secret: see docs/secrets.md.");
        self.emit(
            ErrorId::SecretShown,
            left.span().merge(right.span()),
            format!(
                "`{symbol}` compares the secret `{secret_text}` of type `{secret_ty}` with `{plain_text}` of type `{plain_ty}`"
            ),
            Some(fix),
            Some(l.to_string()),
            Some(r.to_string()),
        );
        true
    }
}

/// `text` of type `ty` in a message: "the secret value `s` of type
/// `secret[string]`", or "`p` of type `Payment`, which holds a secret".
fn described(text: &str, ty: &Type) -> String {
    if matches!(ty.referent(), Type::Secret(_)) {
        format!("the secret value `{text}` of type `{ty}`")
    } else {
        format!("`{text}` of type `{ty}`, which holds a secret")
    }
}

/// What `redact` shows of a value of `ty`, in words.
fn shown_meaning(ty: &Type) -> String {
    match ty.referent() {
        Type::Secret(_) => "it shows `<secret>`".to_string(),
        _ => "it shows the value with each secret in it written `<secret>`".to_string(),
    }
}

/// The fix for reading the secret `text` of type `ty`.
fn read_fix(text: &str, ty: &Type) -> String {
    match ty.referent() {
        // An array of secrets read as plain values: each one taken out,
        // or masked, by `map`.
        Type::Array(elem) if matches!(**elem, Type::Secret(_)) && is_place(text) => {
            let Type::Secret(inner) = &**elem else {
                unreachable!("matched above")
            };
            let mut fix = format!(
                "Write `map(&{text}, fn(v: {elem}) -> {inner} {{ reveal(v) }})` in place of `{text}` and declare `@allow(reveal)` at the top of this file, where a reviewer reads it"
            );
            if matches!(**inner, Type::String | Type::Int) {
                fix.push_str(&format!(
                    "; or, to show them masked, `map(&{text}, fn(v: {elem}) -> string {{ mask(v, {MASK_KEEP}) }})`"
                ));
            }
            fix.push('.');
            fix
        }
        Type::Secret(_) => format!(
            "Write `reveal({text})` in place of `{text}` and declare `@allow(reveal)` at the top of this file, where a reviewer reads it; or do this with the plain value before `secret(...)` wraps it."
        ),
        _ => format!(
            "Take each secret out of `{text}` with `reveal(...)`, declaring `@allow(reveal)` at the top of this file; or show the value with `redact({text})`, which writes each secret in it as `<secret>`."
        ),
    }
}

impl Checker {
    /// `secret`, `reveal`, `mask`, `redact`, and `env_secret` (v0.76).
    pub(super) fn synth_secret_builtin(
        &mut self,
        which: Builtin,
        args: &[Expr],
        expected: Option<&Type>,
    ) -> Type {
        match which {
            // `secret(v)`: what is expected of the secret is expected of
            // `v`, so `secret(Option.None)` learns its type.
            Builtin::Secret => {
                let want = match expected.map(Type::referent) {
                    Some(Type::Secret(inner)) if !inner.contains_error() => Some((**inner).clone()),
                    _ => None,
                };
                let ty = self.check_expr(&args[0], want.as_ref());
                match ty {
                    Type::Error => Type::Error,
                    Type::Secret(_) => {
                        let text = expr_text(&args[0]);
                        self.emit(
                            ErrorId::GenericArgs,
                            args[0].span(),
                            format!("`{text}` is a secret already, of type `{ty}`"),
                            Some(format!("Write `{text}` in place of `secret({text})`.")),
                            None,
                            None,
                        );
                        Type::Error
                    }
                    other => Type::Secret(Box::new(other)),
                }
            }
            // `reveal(s)`: the one way out. Whether its file declares it
            // is the `@allow` check's to say (`SFR-E0118`).
            Builtin::Reveal => {
                let ty = self.check_expr(&args[0], None);
                match ty.referent() {
                    Type::Secret(inner) => (**inner).clone(),
                    Type::Error => Type::Error,
                    other => {
                        let text = expr_text(&args[0]);
                        self.emit(
                            ErrorId::TypeMismatch,
                            args[0].span(),
                            format!("`reveal` takes a `secret[T]`, found `{other}`"),
                            Some(format!(
                                "`{text}` is not secret: write `{text}` in place of `reveal({text})`."
                            )),
                            Some("secret[T]".into()),
                            Some(other.to_string()),
                        );
                        Type::Error
                    }
                }
            }
            // `mask(s, keep)`: `****` and the last `keep` characters of a
            // `secret[string]` or a `secret[int]`.
            Builtin::Mask => {
                let ty = self.check_expr(&args[0], None);
                let _ = self.check_expr(&args[1], Some(&Type::Int));
                match ty.referent() {
                    Type::Secret(inner) if matches!(**inner, Type::String | Type::Int) => {}
                    Type::Error => {}
                    Type::Secret(_) => {
                        let text = expr_text(&args[0]);
                        self.emit(
                            ErrorId::TypeMismatch,
                            args[0].span(),
                            format!("`mask` keeps the end of a `secret[string]` or a `secret[int]`, found `{ty}`"),
                            Some(format!("Show it as `<secret>` with `redact({text})` in place of `mask(...)`.")),
                            Some("secret[string] or secret[int]".into()),
                            Some(ty.to_string()),
                        );
                    }
                    other => {
                        let text = expr_text(&args[0]);
                        self.emit(
                            ErrorId::TypeMismatch,
                            args[0].span(),
                            format!("`mask` takes a `secret[string]` or a `secret[int]`, found `{other}`"),
                            Some(format!("`{text}` is not secret: show it as it is, or keep it as `secret({text})` from where it is made.")),
                            Some("secret[string] or secret[int]".into()),
                            Some(other.to_string()),
                        );
                    }
                }
                if let Some(keep) = int_pattern_value(&args[1]) {
                    if keep < 0 {
                        self.emit(
                            ErrorId::MaskTooMuch,
                            args[1].span(),
                            format!("`mask` cannot keep {keep} characters"),
                            Some(format!(
                                "Write `redact({0})` in place of this call: it shows `<secret>` for any value. For a value of {1} characters or more, `mask({0}, {MASK_KEEP})` shows `****` and its last {MASK_KEEP}.",
                                expr_text(&args[0]),
                                MASK_KEEP * 2
                            )),
                            Some("a number from 0".into()),
                            Some(keep.to_string()),
                        );
                    }
                }
                Type::String
            }
            Builtin::Redact => {
                let _ = self.check_expr(&args[0], None);
                Type::String
            }
            Builtin::EnvSecret => {
                let _ = self.check_expr(&args[0], Some(&Type::String));
                Type::Enum("Option".into(), vec![Type::Secret(Box::new(Type::String))])
            }
            _ => Type::Error,
        }
    }
}

/// The fix of `SFR-E0117` where the expression is not at hand: the text
/// at `span`, when it is one line of the file being checked, with
/// `reveal(...)` around it when `found` is a secret type itself, else the
/// general advice.
pub(super) fn fix_at(source: &str, span: crate::span::Span, found: &str, message: &str) -> String {
    let text = (crate::sources::in_main_file(span.start.line) && span.start.line == span.end.line)
        .then(|| source.lines().nth(span.start.line as usize - 1))
        .flatten()
        .map(|line| {
            line.chars()
                .skip(span.start.column as usize - 1)
                .take((span.end.column - span.start.column) as usize)
                .collect::<String>()
        })
        .filter(|text| !text.is_empty());
    match text {
        // A loop over a secret string: its characters (v0.76 review).
        Some(text) if found == "secret[string]" && message.starts_with("`for`") => format!(
            "Write `chars(reveal({text}))` in place of `{text}` and declare `@allow(reveal)` at the top of this file, where a reviewer reads it; or do this with the plain value before `secret(...)` wraps it."
        ),
        Some(text) if found.starts_with("secret[") && names_secret(found) => format!(
            "Write `reveal({text})` in place of `{text}` and declare `@allow(reveal)` at the top of this file, where a reviewer reads it; or do this with the plain value before `secret(...)` wraps it."
        ),
        _ => GENERIC_FIX.to_string(),
    }
}

/// The fix of `SFR-E0117` where the expression is not at hand.
const GENERIC_FIX: &str = "Take the value out with `reveal(...)` written around it, and declare `@allow(reveal)` at the top of this file, where a reviewer reads it; or do this with the plain value before `secret(...)` wraps it. To show a value, write `mask(s, 4)` for a `secret[string]` or `secret[int]`, or `redact(v)`, which writes each secret in `v` as `<secret>`.";

/// Whether a type as a diagnostic writes it names `secret[...]`: the
/// word `secret` followed by `[`, not inside a longer name such as
/// `my_secret[T]`.
pub(super) fn names_secret(text: &str) -> bool {
    let bytes = text.as_bytes();
    text.match_indices("secret[")
        .any(|(at, _)| at == 0 || !(bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_'))
}

/// Whether `text` is a place `&` may be written on: a name with fields and
/// indexes after it.
fn is_place(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_')
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '[' | ']'))
}

/// Whether a type as a diagnostic writes it is a secret itself, or a
/// borrow of one: the net in `emit` takes only those, since for a value
/// that merely holds a secret the rule that refused it would refuse the
/// same value without secrets too.
pub(super) fn is_a_secret(text: &str) -> bool {
    let bare = text
        .strip_prefix("&mut ")
        .or_else(|| text.strip_prefix('&'))
        .unwrap_or(text);
    bare.starts_with("secret[")
}
