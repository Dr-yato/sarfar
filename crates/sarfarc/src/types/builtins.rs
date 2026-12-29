//! Types of the built-in functions (see `crate::builtins`).

use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::pretty::expr_text;
use crate::span::Span;

impl Checker {
    /// Type a call to a built-in. `len`, `contains`, and `slice` read their
    /// arguments; `push` and `pop` take `&mut [T]` first.
    pub(super) fn synth_builtin(
        &mut self,
        which: Builtin,
        args: &[Expr],
        span: Span,
        expected: Option<&Type>,
    ) -> Type {
        let before = self.diagnostics.len();
        let ty = self.synth_builtin_args(which, args, span, expected);
        self.join_secret_args(which, args, span, before);
        ty
    }

    /// v0.76 review: a call that reads two or more secret arguments,
    /// `min(x, secret(2))`, gets one `SFR-E0117` whose fix takes every one
    /// out, so one paste is enough.
    fn join_secret_args(&mut self, which: Builtin, args: &[Expr], span: Span, before: usize) {
        if matches!(
            which,
            Builtin::Secret | Builtin::Reveal | Builtin::Mask | Builtin::Redact
        ) {
            return;
        }
        let code = crate::diagnostics::ErrorId::SecretShown.code();
        let secret_arg = |cx: &Self, arg: &Expr| {
            let reported = cx.diagnostics[before..]
                .iter()
                .any(|d| d.id == code && d.span == arg.span());
            let typed = matches!(
                cx.types_by_span.get(&arg.span()).map(Type::referent),
                Some(Type::Secret(_))
            );
            reported || typed
        };
        let secret: Vec<bool> = args.iter().map(|a| secret_arg(self, a)).collect();
        if secret.iter().filter(|s| **s).count() < 2 {
            return;
        }
        let first = self.diagnostics[before..]
            .iter()
            .position(|d| d.id == code && args.iter().any(|a| a.span() == d.span));
        let Some(first) = first else {
            return;
        };
        let mut diag = self.diagnostics[before + first].clone();
        self.diagnostics
            .retain(|d| !(d.id == code && args.iter().any(|a| a.span() == d.span)));
        let written: Vec<String> = args.iter().map(expr_text).collect();
        let fixed: Vec<String> = args
            .iter()
            .zip(&secret)
            .map(|(a, s)| {
                if *s {
                    format!("reveal({})", expr_text(a))
                } else {
                    expr_text(a)
                }
            })
            .collect();
        let name = which.name();
        diag.span = span;
        diag.suggested_fix = Some(format!(
            "Write `{name}({})` in place of `{name}({})` and declare `@allow(reveal)` at the top of this file, where a reviewer reads it; or do this with the plain values before `secret(...)` wraps them.",
            fixed.join(", "),
            written.join(", ")
        ));
        self.diagnostics.push(diag);
    }

    fn synth_builtin_args(
        &mut self,
        which: Builtin,
        args: &[Expr],
        span: Span,
        expected: Option<&Type>,
    ) -> Type {
        let name = which.name();
        // A call that leaves out only its rounding (v0.70) is checked as
        // far as it goes, and reported as `SFR-E0098` where the rounding
        // belongs.
        let fewest = which.fewest_args();
        let most = which.max_arity();
        if args.len() < fewest || args.len() > most {
            let wanted = if most > which.arity() + 1 {
                format!("{} to {most}", which.arity())
            } else if most > which.arity() {
                format!("{} or {most}", which.arity())
            } else {
                which.arity().to_string()
            };
            self.emit(
                ErrorId::Arity,
                span,
                format!(
                    "`{name}` expects {wanted} argument(s), found {}",
                    args.len()
                ),
                Some(format!(
                    "See `{name}` in docs/grammar.md, section Built-in functions."
                )),
                None,
                None,
            );
            for arg in args {
                let _ = self.check_loose(arg);
            }
            return Type::Error;
        }
        if which.is_map() {
            return self.synth_map_builtin(which, args);
        }
        // Databases (v0.86): which arguments may be borrowed is theirs too.
        if which.is_sql() {
            return self.synth_sql(which, args, span, expected);
        }
        if which.is_set() {
            return self.synth_set_builtin(which, args);
        }
        if which.is_approval() {
            return self.synth_approval(which, args, span);
        }
        // `len(&key)` (v0.72): a built-in that only reads its arguments
        // reads a place through `&` as it reads the place itself.
        let read: Vec<Expr>;
        let args = if which.reads_only() && args.iter().any(|a| matches!(a, Expr::Borrow { .. })) {
            // The call as it should be written, for the fix of a `&mut`.
            let fixed: Vec<String> = args
                .iter()
                .map(|arg| match arg {
                    Expr::Borrow { expr, .. } => expr_text(expr),
                    other => expr_text(other),
                })
                .collect();
            let fixed = format!("{name}({})", fixed.join(", "));
            read = args
                .iter()
                .map(|arg| self.read_borrow(which, arg, &fixed))
                .collect();
            &read[..]
        } else {
            args
        };
        match which {
            // Typed JSON (v0.77).
            Builtin::FromJson => self.synth_from_json(args, span, expected),
            Builtin::ToJson | Builtin::ToJsonNumbers => self.synth_to_json(which, args, span),
            Builtin::Len => {
                let ty = self.check_expr(&args[0], None);
                // Also the numbers of a range (v0.58).
                match ty.referent() {
                    Type::Array(_) | Type::String | Type::Range | Type::Error => {}
                    other => {
                        let other = other.clone();
                        self.builtin_mismatch(&args[0], name, "array, string, or range", &other);
                    }
                }
                Type::Int
            }
            Builtin::Contains => {
                let ty = self.check_expr(&args[0], None);
                match ty.referent().clone() {
                    Type::Array(inner) => {
                        self.reject_fn_compare(args[0].span(), &inner, "`contains`");
                        // v0.75: compared like `==`.
                        self.compared_with(which, args, 1, &inner);
                    }
                    // `contains(s, part)`: a substring test (v0.15).
                    Type::String => {
                        let _ = self.check_expr(&args[1], Some(&Type::String));
                    }
                    // `contains(r, n)`: one of the range's numbers (v0.58).
                    Type::Range => {
                        let _ = self.check_expr(&args[1], Some(&Type::Int));
                    }
                    Type::Error => {
                        let _ = self.check_expr(&args[1], None);
                    }
                    other => {
                        self.builtin_mismatch(&args[0], name, "array, string, or range", &other);
                        let _ = self.check_expr(&args[1], None);
                    }
                }
                Type::Bool
            }
            // `step(r, n)` (v0.58). A step of a literal `0` would never
            // reach the end, so it is reported before the program runs.
            Builtin::Step => {
                let _ = self.check_expr(&args[0], Some(&Type::Range));
                let _ = self.check_expr(&args[1], Some(&Type::Int));
                if is_literal_zero(&args[1]) {
                    self.emit(
                        ErrorId::InvalidRange,
                        args[1].span(),
                        "a step of 0 would never reach the end of the range",
                        Some(ZERO_STEP_FIX.into()),
                        Some("a step other than 0".into()),
                        Some("0".into()),
                    );
                }
                Type::Range
            }
            // Formatting (v0.61). `to_fixed` of a `float` (v0.26) or a
            // `decimal`; a literal number of places it cannot write is
            // reported before the program runs.
            Builtin::ToFixed => {
                let first = self.check_expr(&args[0], None);
                let _ = self.check_expr(&args[1], Some(&Type::Int));
                let most = match first.clone() {
                    Type::Float => Some(MAX_FLOAT_PLACES),
                    Type::Decimal => Some(MAX_DECIMAL_PLACES),
                    Type::Error => None,
                    other => {
                        self.builtin_mismatch(&args[0], name, "`float` or `decimal`", &other);
                        None
                    }
                };
                if let Some(most) = most {
                    self.literal_in(&args[1], name, "places", 0, most);
                }
                // `to_fixed(d, places, r)` names the rounding (v0.71).
                if args.len() == 3 {
                    self.rounding_of_a_decimal(which, args, &first, 2, span);
                }
                Type::String
            }
            Builtin::GroupDigits => {
                let first = self.check_expr(&args[0], None);
                if !matches!(
                    first,
                    Type::Int | Type::Decimal | Type::Money(_) | Type::Error
                ) {
                    self.builtin_mismatch(&args[0], name, "`int`, `decimal`, or `money`", &first);
                }
                let _ = self.check_expr(&args[1], Some(&Type::String));
                Type::String
            }
            Builtin::ToBase | Builtin::ParseIntBase => {
                let (params, ret) = simple_signature(which);
                for (arg, param) in args.iter().zip(&params) {
                    let _ = self.check_expr(arg, Some(param));
                }
                self.literal_in(&args[1], name, "base", MIN_BASE, MAX_BASE);
                ret
            }
            Builtin::Slice => {
                let ty = self.check_expr(&args[0], None);
                let _ = self.check_expr(&args[1], Some(&Type::Int));
                let _ = self.check_expr(&args[2], Some(&Type::Int));
                if self.expect_sequence(&args[0], &ty, name) {
                    ty.referent().clone()
                } else {
                    Type::Error
                }
            }
            // v0.76: a value that holds a secret is not shown.
            Builtin::ToString => {
                let ty = self.check_expr(&args[0], None);
                self.secret_shown(&args[0], &ty, "`to_string`");
                Type::String
            }
            Builtin::Print => {
                let ty = self.check_expr(&args[0], None);
                self.secret_shown(&args[0], &ty, "`print`");
                Type::Int
            }
            // `int` or `float` (v0.26); every argument has the first one's type.
            Builtin::Abs | Builtin::Min | Builtin::Max | Builtin::Pow => {
                let first = self.check_expr(&args[0], None);
                let ty = match first {
                    Type::Int | Type::Float | Type::Error => first,
                    // v0.30: `abs`, `min`, and `max`, but no `pow`; the same
                    // for `money` (v0.46).
                    Type::Decimal if which != Builtin::Pow => first,
                    // v0.75: `min` and `max` compare, so the result is in
                    // the currency either type names.
                    Type::Money(code) if which != Builtin::Pow => {
                        let mut code = code;
                        for (index, arg) in args.iter().enumerate().skip(1) {
                            let other = self.check_expr(arg, Some(&Type::MONEY));
                            if other == Type::Error {
                                continue;
                            }
                            match Self::one_currency(code, self.currency_of(arg)) {
                                Ok(known) => code = known,
                                Err(codes) => {
                                    self.call_mixes(which, args, index, codes, span);
                                    return Type::Error;
                                }
                            }
                        }
                        return Type::Money(code);
                    }
                    // v0.73: the earlier or the later of two dates.
                    Type::Date if matches!(which, Builtin::Min | Builtin::Max) => first,
                    other => {
                        let expected = match which {
                            Builtin::Pow => "`int` or `float`",
                            Builtin::Abs => "`int`, `float`, `decimal`, or `money`",
                            _ => "`int`, `float`, `decimal`, `money`, or `date`",
                        };
                        self.builtin_mismatch(&args[0], name, expected, &other);
                        Type::Error
                    }
                };
                let want = (ty != Type::Error).then(|| ty.clone());
                for arg in &args[1..] {
                    let _ = self.check_expr(arg, want.as_ref());
                }
                ty
            }
            // `to_float` takes an `int` or a `decimal`, `to_int` a `float` or
            // a `decimal` (v0.30).
            Builtin::ToFloat | Builtin::ToInt => {
                let ty = self.check_expr(&args[0], None);
                let from = if which == Builtin::ToFloat {
                    Type::Int
                } else {
                    Type::Float
                };
                if ty != Type::Error && ty != from && ty != Type::Decimal {
                    self.builtin_mismatch(&args[0], name, &format!("`{from}` or `decimal`"), &ty);
                }
                // `to_int(d, r)` rounds a decimal to a whole number (v0.71).
                if args.len() == 2 {
                    self.rounding_of_a_decimal(which, args, &ty, 1, span);
                }
                if which == Builtin::ToFloat {
                    Type::Float
                } else {
                    Type::Int
                }
            }
            // `split(m, n, leftover)` divides `money` into `n` parts
            // (v0.46), and says where the left-over minor units go (v0.70);
            // on a string it cuts at a separator (v0.15).
            Builtin::Split => {
                let first = self.check_expr(&args[0], None);
                match first.referent() {
                    Type::Money(code) => {
                        let code = *code;
                        let _ = self.check_expr(&args[1], Some(&Type::Int));
                        self.named_arg(which, args, 2, span, "Leftover");
                        Type::Array(Box::new(Type::Money(code)))
                    }
                    Type::String => {
                        let _ = self.check_expr(&args[1], Some(&Type::String));
                        if let Some(extra) = args.get(2) {
                            self.emit(
                                ErrorId::Arity,
                                span,
                                "`split` of a `string` expects 2 argument(s), found 3",
                                Some("Remove the third argument: only `split` of `money` takes a `Leftover`.".into()),
                                None,
                                None,
                            );
                            let _ = self.check_loose(extra);
                            return Type::Error;
                        }
                        Type::Array(Box::new(Type::String))
                    }
                    Type::Error => {
                        for arg in &args[1..] {
                            let _ = self.check_loose(arg);
                        }
                        Type::Error
                    }
                    other => {
                        let other = other.clone();
                        self.builtin_mismatch(&args[0], name, "`string` or `money`", &other);
                        for arg in &args[1..] {
                            let _ = self.check_loose(arg);
                        }
                        Type::Error
                    }
                }
            }
            // Money arithmetic that says how it rounds (v0.70).
            Builtin::Mul | Builtin::Div => {
                // `mul(a, b, places, r)` and `div(a, b, places, r)` of two
                // decimals (v0.71), or `mul(m, by, r)` and `div(m, by, r)`
                // of money (v0.70).
                let first = self.check_expr(&args[0], None);
                match first {
                    Type::Decimal => return self.decimal_mul_div(which, args, span),
                    Type::Money(_) | Type::Error => {}
                    // v0.71 review: `div(3, d, 2, r)` means decimals.
                    Type::Int | Type::Float if args.len() == 4 => {
                        return self.numbers_for_decimals(which, args, &first, span);
                    }
                    other => {
                        self.builtin_mismatch(&args[0], name, "`money` or `decimal`", &other);
                    }
                }
                if args.len() == 4 {
                    return self.money_call_with_places(which, args, span);
                }
                // v0.71: a refused quotient here gets `prorate` as its
                // fix.
                let saved = (which == Builtin::Mul).then(|| self.before_mul_factor(args));
                let by = self.check_expr(&args[1], None);
                if let Some(saved) = saved {
                    self.after_context(saved);
                }
                if !matches!(by, Type::Int | Type::Decimal | Type::Error) {
                    let verb = if which == Builtin::Mul {
                        "multiplies"
                    } else {
                        "divides"
                    };
                    let fix = match (&by, which) {
                        (Type::Float, _) => "A `float` is not exact. Write the number as a decimal literal, such as `1.5d`.".to_string(),
                        (Type::Money(_), Builtin::Div) => format!(
                            "For the quotient of two amounts as a `decimal`, write `ratio({}, {}, 18, Rounding.HalfUp)`; for a share of an amount, `prorate(m, part, whole, Rounding.HalfUp)`.",
                            expr_text(&args[0]),
                            expr_text(&args[1])
                        ),
                        (Type::Money(_), _) => "Money times money has no meaning. For a share of an amount, write `prorate(m, part, whole, Rounding.HalfUp)`.".to_string(),
                        _ => format!("Pass a `decimal`, such as a rate, or an `int`, such as a quantity, to `{name}`."),
                    };
                    self.emit(
                        ErrorId::TypeMismatch,
                        args[1].span(),
                        format!("`{name}` {verb} `money` by a `decimal` or an `int`, found `{by}`"),
                        Some(fix),
                        Some("decimal or int".into()),
                        Some(by.to_string()),
                    );
                }
                self.named_arg(which, args, 2, span, "Rounding");
                // v0.75: in the currency of the amount.
                Type::Money(self.currency_of(&args[0]))
            }
            // `prorate(m, part, whole, r)`: `part` and `whole` are two
            // `int`s, two `decimal`s, or two `money` values.
            Builtin::Prorate => {
                let code = self.money_arg(&args[0]);
                let part = self.check_expr(&args[1], None);
                let whole = self.check_expr(&args[2], None);
                let share = |ty: &Type| matches!(ty, Type::Int | Type::Decimal | Type::Money(_));
                if part != Type::Error && !share(&part) {
                    self.builtin_mismatch(&args[1], name, "`int`, `decimal`, or `money`", &part);
                } else if whole != Type::Error && !share(&whole) {
                    self.builtin_mismatch(&args[2], name, "`int`, `decimal`, or `money`", &whole);
                } else if let (Type::Money(a), Type::Money(b)) = (&part, &whole) {
                    // v0.75: the part and the whole are in one currency,
                    // which need not be the amount's.
                    if let Err(codes) = Self::one_currency(*a, *b) {
                        self.call_mixes(which, args, 2, codes, span);
                    }
                } else if part != Type::Error && whole != Type::Error && part != whole {
                    // An `int` beside a `decimal`: say how to write the
                    // `int` one as a `decimal`.
                    let fix = match (&part, &whole) {
                        (Type::Int, Type::Decimal) => format!(
                            "Write both as `decimal`s: `{}` for the part.",
                            as_decimal(&args[1])
                        ),
                        (Type::Decimal, Type::Int) => format!(
                            "Write both as `decimal`s: `{}` for the whole.",
                            as_decimal(&args[2])
                        ),
                        _ => "A share is a part of a whole of the same kind: two `int`s (15 of 31 days), two `decimal`s (12.5d of 100d), or two `money` values in one currency.".to_string(),
                    };
                    self.emit(
                        ErrorId::TypeMismatch,
                        args[1].span().merge(args[2].span()),
                        format!("`prorate` takes its part and its whole in one type, found `{part}` and `{whole}`"),
                        Some(fix),
                        Some("two `int`s, two `decimal`s, or two `money` values".into()),
                        Some(format!("{part} and {whole}")),
                    );
                }
                self.named_arg(which, args, 3, span, "Rounding");
                Type::Money(code)
            }
            // `ratio(a, b, places, r)` (v0.71): two amounts in one
            // currency, the quotient rounded as the call says.
            Builtin::Ratio => {
                let a = self.money_arg(&args[0]);
                let b = self.money_arg(&args[1]);
                if let Err(codes) = Self::one_currency(a, b) {
                    self.call_mixes(which, args, 1, codes, span);
                }
                self.places_and_rounding(which, args, span);
                Type::Decimal
            }
            Builtin::Sign => {
                let first = self.check_expr(&args[0], None);
                if !matches!(
                    first,
                    Type::Int | Type::Decimal | Type::Money(_) | Type::Error
                ) {
                    self.builtin_mismatch(&args[0], name, "`int`, `decimal`, or `money`", &first);
                }
                Type::Int
            }
            // `sum(xs)` and `sum(xs, zero)` (v0.74): the elements of an
            // `[int]`, `[decimal]`, or `[money]` added up. The array is
            // read, as written or as `&xs`.
            Builtin::Sum => {
                self.allow_borrow = true;
                let first = self.check_expr(&args[0], None);
                self.allow_borrow = false;
                let elem = match first.referent() {
                    Type::Array(inner)
                        if matches!(**inner, Type::Int | Type::Decimal | Type::Money(_))
                            && !matches!(first, Type::RefMut(_)) =>
                    {
                        Some((**inner).clone())
                    }
                    Type::Error => None,
                    _ => {
                        self.builtin_mismatch(
                            &args[0],
                            name,
                            "`[int]`, `[decimal]`, or `[money]`",
                            &first,
                        );
                        None
                    }
                };
                if let Some(zero) = args.get(1) {
                    match &elem {
                        // v0.75: the sum starts from `zero` and adds
                        // every element to it, so it is in the currency
                        // either type names; `sum` of no elements is
                        // `zero` itself, so a `zero` whose type names no
                        // currency is checked against the elements'.
                        Some(Type::Money(code)) => {
                            let code = *code;
                            self.currency_soft = true;
                            let start = self.check_expr(zero, Some(&Type::Money(code)));
                            self.currency_soft = false;
                            let Type::Money(from) = start else {
                                return Type::Error;
                            };
                            match (code, from) {
                                (Some(a), Some(b)) if a != b => {
                                    self.call_mixes(which, args, 1, (a, b), span);
                                    return Type::Error;
                                }
                                (Some(_), None) => {
                                    let place = super::currency::Place::other(format!(
                                        "the amount `sum` starts from, beside the elements of `{}`,",
                                        expr_text(&args[0])
                                    ));
                                    let mut failed = false;
                                    self.currency_flow(
                                        zero,
                                        &start,
                                        &Type::Money(code),
                                        Some(place),
                                        &mut failed,
                                    );
                                }
                                _ => {}
                            }
                            return Type::Money(code.or(from));
                        }
                        Some(elem) => {
                            let _ = self.check_expr(zero, Some(elem));
                        }
                        None => {
                            let _ = self.check_loose(zero);
                        }
                    };
                }
                elem.unwrap_or(Type::Error)
            }
            Builtin::Convert | Builtin::ConvertDiv => {
                let _ = self.check_expr(&args[0], Some(&Type::MONEY));
                let _ = self.check_expr(&args[1], Some(&Type::String));
                let _ = self.check_expr(&args[2], Some(&Type::Decimal));
                self.named_arg(which, args, 3, span, "Rounding");
                // v0.75: a target written as a literal is the currency of
                // the result.
                Type::Money(Self::literal_code(&args[1]))
            }
            // `money(d, code)` is strict; `money(d, code, r)` rounds.
            Builtin::Money => {
                // v0.71: a refused quotient here gets the call that
                // replaces the `money(...)` as its fix.
                let saved = self.before_money_amount(args);
                let _ = self.check_expr(&args[0], Some(&Type::Decimal));
                self.after_context(saved);
                let _ = self.check_expr(&args[1], Some(&Type::String));
                if args.len() == 3 {
                    self.named_arg(which, args, 2, span, "Rounding");
                }
                // v0.75: a code written as a literal is the currency of
                // the amount.
                Type::Money(Self::literal_code(&args[1]))
            }
            // `round_to(d, places)` rounds a `decimal` half away from zero
            // (v0.30), `round_to(d, places, r)` as `r` says, and
            // `round_to(m, places, r)` rounds `money` to a coarser unit,
            // which always names its rounding (v0.70).
            Builtin::RoundTo => {
                let first = self.check_expr(&args[0], None);
                let _ = self.check_expr(&args[1], Some(&Type::Int));
                match first {
                    Type::Money(code) => {
                        self.named_arg(which, args, 2, span, "Rounding");
                        Type::Money(code)
                    }
                    Type::Decimal | Type::Error => {
                        // v0.71 review: as `to_fixed` does.
                        if first == Type::Decimal {
                            self.literal_in(&args[1], name, "places", 0, MAX_DECIMAL_PLACES);
                        }
                        if args.len() == 3 {
                            self.named_arg(which, args, 2, span, "Rounding");
                        }
                        first
                    }
                    other => {
                        self.type_mismatch(args[0].span(), &Type::Decimal, &other);
                        if let Some(extra) = args.get(2) {
                            let _ = self.check_loose(extra);
                        }
                        Type::Error
                    }
                }
            }
            // `allocate(m, weights)`: `[int]` ratios (v0.46), or `[decimal]`
            // or `[money]` weights (v0.70). An empty literal is `[int]`.
            Builtin::Allocate => {
                let code = self.money_arg(&args[0]);
                let ints = Type::Array(Box::new(Type::Int));
                if matches!(&args[1], Expr::Array { elems, .. } if elems.is_empty()) {
                    let _ = self.check_expr(&args[1], Some(&ints));
                } else {
                    let weights = self.check_expr(&args[1], None);
                    let fits = match &weights {
                        Type::Array(elem) => {
                            matches!(**elem, Type::Int | Type::Decimal | Type::Money(_))
                        }
                        Type::Error => true,
                        _ => false,
                    };
                    if !fits {
                        self.emit(
                            ErrorId::TypeMismatch,
                            args[1].span(),
                            format!("`allocate` expects `[int]`, `[decimal]`, or `[money]` weights, found `{weights}`"),
                            Some("Pass one weight per part: whole numbers such as `[70, 30]`, decimals such as `[0.7d, 0.3d]`, or amounts in one currency. A `float` is not exact.".into()),
                            Some("[int], [decimal], or [money]".into()),
                            Some(weights.to_string()),
                        );
                    }
                }
                Type::Array(Box::new(Type::Money(code)))
            }
            // `panic(message)` never returns (v0.35), so it takes the type
            // its place expects, or `int` where nothing is expected.
            Builtin::Panic => {
                self.secret_display = Some("`panic`");
                let _ = self.check_expr(&args[0], Some(&Type::String));
                expected.map_or(Type::Int, |ty| ty.referent().clone())
            }
            // v0.24. `assert_eq` compares like `==`: two values of one type.
            Builtin::Assert => {
                let _ = self.check_expr(&args[0], Some(&Type::Bool));
                Type::Bool
            }
            Builtin::AssertEq => {
                let left = self.check_expr(&args[0], None);
                if self.reject_fn_compare(args[0].span(), &left, "`assert_eq`") {
                    let _ = self.check_expr(&args[1], None);
                    return Type::Error;
                }
                if left == Type::Error {
                    let _ = self.check_expr(&args[1], None);
                } else {
                    // v0.75: compared like `==`.
                    self.compared_with(which, args, 1, &left);
                }
                Type::Bool
            }
            Builtin::Push | Builtin::Pop | Builtin::Sort | Builtin::Reverse => {
                let reborrowed = self.reborrowed(&args[0]);
                self.allow_borrow = true;
                let ty = self.check_expr(reborrowed.as_ref().unwrap_or(&args[0]), None);
                self.allow_borrow = false;
                let elem = match ty {
                    Type::RefMut(inner) => match *inner {
                        Type::Array(elem) => Some(*elem),
                        other => {
                            self.builtin_mismatch(
                                &args[0],
                                name,
                                "&mut [T]",
                                &Type::RefMut(Box::new(other)),
                            );
                            None
                        }
                    },
                    Type::Error => None,
                    other => {
                        // The whole call, to paste (v0.81).
                        let place = match &args[0] {
                            Expr::Borrow { expr, .. } => expr.as_ref(),
                            other => other,
                        };
                        let mut written = vec![format!("&mut {}", expr_text(place))];
                        written.extend(args[1..].iter().map(expr_text));
                        let fix = match &args[0] {
                            _ if matches!(other.referent(), Type::Array(_))
                                && place_parts(place).is_some() =>
                            {
                                self.lend_mut_fix(name, place, &written.join(", "))
                            }
                            _ => "Pass `&mut name` for a `mut` array.".into(),
                        };
                        self.emit(
                            ErrorId::TypeMismatch,
                            args[0].span(),
                            format!("`{name}` expects `&mut [T]`, found `{other}`"),
                            Some(fix),
                            Some("&mut [T]".into()),
                            Some(other.to_string()),
                        );
                        None
                    }
                };
                match which {
                    Builtin::Push => {
                        self.place_hint = Some(super::currency::Place::other(format!(
                            "an element of `{}`",
                            super::currency::lent_text(&args[0])
                        )));
                        let _ = self.check_expr(&args[1], elem.as_ref());
                        self.place_hint = None;
                        Type::Int
                    }
                    Builtin::Pop => elem.unwrap_or(Type::Error),
                    Builtin::Sort => {
                        if let Some(elem) = elem.filter(|e| {
                            !matches!(
                                e,
                                Type::Int
                                    | Type::Float
                                    | Type::Decimal
                                    | Type::Money(_)
                                    | Type::Date
                                    | Type::String
                            )
                        }) {
                            self.builtin_mismatch(
                                &args[0],
                                name,
                                "an array of `int`, `float`, `decimal`, `money`, `date`, or `string`",
                                &Type::RefMut(Box::new(Type::Array(Box::new(elem)))),
                            );
                        }
                        Type::Int
                    }
                    _ => Type::Int,
                }
            }
            // Dates (v0.73).
            Builtin::Date
            | Builtin::ParseDate
            | Builtin::Year
            | Builtin::Month
            | Builtin::Day
            | Builtin::Weekday
            | Builtin::DayOfYear
            | Builtin::DaysInMonth
            | Builtin::IsLeapYear
            | Builtin::StartOfMonth
            | Builtin::EndOfMonth
            | Builtin::DaysBetween
            | Builtin::AddDays
            | Builtin::AddMonths
            | Builtin::AddYears
            | Builtin::MonthsBetween
            | Builtin::DayCount => self.synth_date_builtin(which, args, span),
            // Secret values (v0.76).
            Builtin::Secret
            | Builtin::Reveal
            | Builtin::Mask
            | Builtin::Redact
            | Builtin::EnvSecret => self.synth_secret_builtin(which, args, expected),
            simple => {
                let (params, ret) = simple_signature(simple);
                for (index, (arg, param)) in args.iter().zip(&params).enumerate() {
                    // v0.76: the text `write_file` writes shows no secret.
                    if simple == Builtin::WriteFile && index == 1 {
                        self.secret_display = Some("`write_file`");
                    }
                    let _ = self.check_expr(arg, Some(param));
                }
                ret
            }
        }
    }

    /// How to write the call `name(written)` of a built-in that changes the
    /// array at `place`, given as a value (v0.81). What else keeps
    /// the call from compiling is part of the fix: an array that is not
    /// `mut`, or that is only lent for reading.
    fn lend_mut_fix(&self, name: &str, place: &Expr, written: &str) -> String {
        let call = format!("Lend the array mutably: `{name}({written})`.");
        let Some((root, _, _)) = place_parts(place) else {
            return call;
        };
        let Some(binding) = self.lookup_quiet(root) else {
            return call;
        };
        match &binding.ty {
            Type::Ref(inner) => {
                if let Some(fix) = self.loop_borrow_fix(root, binding.span) {
                    return format!("{fix} {call}");
                }
                format!("`{root}` is lent to be read only. Declare it as `{root}: &mut {inner}`, pass `&mut` where the function is called, and write `{name}({written})`.")
            }
            Type::RefMut(_) => call,
            _ if binding.mutable || self.is_capture(root) => call,
            _ => match self.loop_var_fix(root, binding.span) {
                Some(fix) => format!("{call} {fix}"),
                None => match self.copied_name(root, binding.span) {
                    // A copy, such as a name in a `match` arm: the call goes
                    // to the `mut` copy, and what was matched stays.
                    Some(fresh) => {
                        let text = expr_text(place);
                        let rest = &text[root.len()..];
                        let written = written.replacen(
                            &format!("&mut {text}"),
                            &format!("&mut {fresh}{rest}"),
                            1,
                        );
                        format!("`{root}` is a copy that cannot change. Write `mut {fresh} := clone({root})` as the first line of the block that line {} opens, `{name}({written})` here, and `{fresh}` in place of `{root}` in all of it; what `{root}` was copied from stays as it is.", crate::sources::local_line(binding.span.start.line))
                    }
                    None => format!("{call} {}", self.declare_mut(root, binding.span)),
                },
            },
        }
    }

    /// An argument of the reading built-in `which` as it is checked and
    /// run (v0.72): `&place` is the place itself, since reading through a
    /// borrow is reading the value. The rewrite drops the `&`, so the move
    /// checker sees a read. `&mut place` is `SFR-E0032`: the built-in
    /// changes nothing, and the fix is `fixed`, the whole call without
    /// its borrows. What is not a place is left for [`Self::synth_borrow`]
    /// to report.
    fn read_borrow(&mut self, which: Builtin, arg: &Expr, fixed: &str) -> Expr {
        let Expr::Borrow {
            mutable,
            expr: inner,
            span,
        } = arg
        else {
            return arg.clone();
        };
        if !self.is_lendable(inner) {
            return arg.clone();
        }
        if *mutable {
            let name = which.name();
            let place = expr_text(inner);
            self.emit(
                ErrorId::BorrowPosition,
                *span,
                format!("`{name}` only reads its argument, so it takes no `&mut` borrow"),
                Some(format!(
                    "Write `{fixed}`: `{name}` reads `{place}` and changes nothing, so it takes the value itself, or `&{place}`."
                )),
                Some("a value, or a `&` borrow".into()),
                Some("&mut borrow".into()),
            );
            return Expr::Error { span: *span };
        }
        self.read_borrows.insert(*span);
        (**inner).clone()
    }

    /// Accept an array or a string (or a borrow of one) for a reading built-in.
    pub(super) fn expect_sequence(&mut self, arg: &Expr, ty: &Type, name: &str) -> bool {
        match ty.referent() {
            Type::Array(_) | Type::String => true,
            Type::Error => false,
            other => {
                let other = other.clone();
                self.builtin_mismatch(arg, name, "array or string", &other);
                false
            }
        }
    }

    /// The last argument of a money built-in (v0.70): a `Rounding`, or for
    /// `split` a `Leftover`, at `args[index]`; since v0.73 the `MonthEnd`
    /// of `add_months` and `add_years` and the `DayCount` of `day_count`. A
    /// call without it is `SFR-E0098`, whose fix is the call as written
    /// with the argument added; any other type is `SFR-E0008`, with the
    /// variants to choose from.
    pub(super) fn named_arg(
        &mut self,
        which: Builtin,
        args: &[Expr],
        index: usize,
        span: Span,
        kind: &str,
    ) {
        let name = which.name();
        let (choices, default) = match kind {
            "Rounding" => (ROUNDING_CHOICES, "Rounding.HalfUp"),
            "Leftover" => ("`Leftover.Spread` gives the left-over minor units one each to the first parts, `Leftover.First` gives them all to the first part, and `Leftover.Last` all to the last part.", "Leftover.Spread"),
            "MonthEnd" if which == Builtin::MonthsBetween => ("`MonthEnd.Clamp` counts the most months `n` for which `add_months(a, n, MonthEnd.Clamp)` is not after `b`, so 2026-01-31 to 2026-02-28 is one month; `MonthEnd.Reject` counts a month only when the day of the month is reached, so that is 0.", "MonthEnd.Clamp"),
            "MonthEnd" => ("`MonthEnd.Clamp` moves a day the month does not have to the month's last day, so 2026-01-31 plus one month is 2026-02-28; `MonthEnd.Reject` stops the program there instead.", "MonthEnd.Clamp"),
            _ => ("`DayCount.Actual` counts the calendar days; `DayCount.Thirty360European` is 30E/360 (ISDA 2006, 4.16(g)), which counts a day 31 as 30 at either end; `DayCount.Thirty360BondBasis` is 30/360, Bond Basis (ISDA 2006, 4.16(f)), which counts a last day 31 as 30 only when the first day is 30 or 31; `DayCount.Thirty360US` is 30/360 US (SIA), which also counts the last day of February as 30.", "DayCount.Actual"),
        };
        let written: Vec<String> = args.iter().take(index).map(expr_text).collect();
        let call = format!("{name}({}, {default})", written.join(", "));
        // In a module with its own enum of this name, `MonthEnd.Clamp`
        // names that enum's variant: the fix says to rename it first.
        let hidden = self.rule_enums.iter().any(|(hider, file)| {
            hider == kind && *file == crate::sources::file_index(span.start.line)
        });
        let hides = format!(
            "This file's enum `{kind}` hides the built-in `{kind}`, so `{default}` here is the file's own variant. Rename the file's enum, e.g. `{}`, and write `{call}`. ",
            match kind {
                "Rounding" => "RoundingMode",
                "Leftover" => "LeftoverRule",
                "MonthEnd" => "MonthEndRule",
                _ => "DayCountBasis",
            }
        );
        let Some(arg) = args.get(index) else {
            let (message, was) = match which {
                Builtin::Split => (
                    "`split` of `money` must say where the left-over minor units go".to_string(),
                    " `Leftover.Spread` is what `split(m, n)` did before v0.70.",
                ),
                Builtin::Convert => (
                    "`convert` must say how it rounds".to_string(),
                    " `Rounding.HalfEven` is what `convert(m, to, rate)` did before v0.70.",
                ),
                Builtin::RoundTo => (
                    "`round_to` of `money` must say how it rounds".to_string(),
                    "",
                ),
                Builtin::AddMonths | Builtin::AddYears => (
                    format!("`{name}` must say what happens when the day does not exist in the month it lands on"),
                    "",
                ),
                Builtin::MonthsBetween => (
                    "`months_between` must say how a month that ends early counts as a whole month".to_string(),
                    "",
                ),
                Builtin::DayCount => (
                    "`day_count` must name its day-count convention".to_string(),
                    "",
                ),
                _ => (format!("`{name}` must say how it rounds"), ""),
            };
            self.emit(
                ErrorId::RoundingNotNamed,
                span,
                message,
                Some(if hidden {
                    format!("{hides}{choices}")
                } else {
                    format!("Write `{call}`. {choices}{was}")
                }),
                Some(kind.to_string()),
                None,
            );
            return;
        };
        // A variant written without its enum, `HalfUp`, is an undefined
        // name; say what to write instead of suggesting a binding.
        if let Expr::Name {
            name: variant,
            span: at,
        } = arg
        {
            let is_variant = match kind {
                "Rounding" => crate::decimal::Rounding::from_name(variant).is_some(),
                "Leftover" => crate::money::Leftover::from_name(variant).is_some(),
                "MonthEnd" => crate::date::MonthEnd::from_name(variant).is_some(),
                _ => crate::date::DayCount::from_name(variant).is_some(),
            };
            if is_variant && !self.names_a_value(variant) {
                self.emit(
                    ErrorId::UndefinedName,
                    *at,
                    format!("undefined name `{variant}`"),
                    Some(format!(
                        "A variant is written with its enum: `{kind}.{variant}`."
                    )),
                    Some(kind.to_string()),
                    None,
                );
                return;
            }
        }
        let ty = self.check_expr(arg, None);
        let fits = matches!(&ty, Type::Enum(found, params) if found == kind && params.is_empty());
        // v0.71: a file's own enum of the same name (allowed in a library
        // imported with an alias) hides the prelude's, and no value of
        // the prelude's can be written there.
        if let Type::Enum(found, _) = &ty {
            if found.rsplit('.').next() == Some(kind) && found != kind {
                self.emit(
                    ErrorId::TypeMismatch,
                    arg.span(),
                    format!("`{name}` expects the prelude's `{kind}`, found `{found}`: this file's own enum `{kind}` hides the prelude's `{kind}`"),
                    // v0.73: the same fix as for a call without the
                    // argument, with the rename that fits the enum.
                    Some(format!("{hides}{choices}")),
                    Some(kind.to_string()),
                    Some(found.clone()),
                );
                return;
            }
        }
        if !fits && ty != Type::Error {
            // A file's own enum of this name was reported above.
            self.emit(
                ErrorId::TypeMismatch,
                arg.span(),
                format!("`{name}` expects a `{kind}` here, found `{ty}`"),
                Some(format!("Pass a `{kind}`. {choices}")),
                Some(kind.to_string()),
                Some(ty.to_string()),
            );
        }
    }

    /// True when `name` is a local, a constant, or a function: something
    /// a bare name can mean.
    fn names_a_value(&self, name: &str) -> bool {
        self.lookup(name).is_some()
            || self.consts.contains_key(name)
            || self.functions.contains_key(name)
    }

    /// `SFR-E0087` (v0.61) for a literal `arg` outside `low..=high`, the
    /// `what` (places, base) of the formatting built-in `name`. A value
    /// known only at run time is checked then (`SFR-E0047`).
    fn literal_in(&mut self, arg: &Expr, name: &str, what: &str, low: i64, high: i64) {
        let Some(value) = int_pattern_value(arg) else {
            return;
        };
        if (low..=high).contains(&value) {
            return;
        }
        let range = format!("{what} from {low} to {high}");
        self.emit(
            ErrorId::FormatArgument,
            arg.span(),
            format!("`{name}` takes {range}, found {value}"),
            Some(format!("Pass {}.", a_number_of(what, low, high))),
            Some(range),
            Some(value.to_string()),
        );
    }

    /// `mul(a, b, places, r)` and `div(a, b, places, r)` of two decimals
    /// (v0.71), once `a` is known to be a `decimal`.
    fn decimal_mul_div(&mut self, which: Builtin, args: &[Expr], span: Span) -> Type {
        let name = which.name();
        let (role, verb) = if which == Builtin::Mul {
            ("factor", "multiplies by")
        } else {
            ("divisor", "divides by")
        };
        let by = self.check_expr(&args[1], None);
        match by {
            Type::Decimal | Type::Error => {}
            // v0.71 review: `mul(rate, m, r)` has its arguments the wrong
            // way round.
            Type::Money(code) if which == Builtin::Mul && args.len() == 3 => {
                let call = format!(
                    "mul({}, {}, {})",
                    expr_text(&args[1]),
                    expr_text(&args[0]),
                    expr_text(&args[2])
                );
                let _ = self.check_loose(&args[2]);
                self.emit(
                    ErrorId::TypeMismatch,
                    args[0].span(),
                    "`mul` takes the money first and the `decimal` second, found a `decimal` and then `money`",
                    Some(format!("Write `{call}`: the amount, then the factor, then the rounding.")),
                    Some("money".into()),
                    Some("decimal".into()),
                );
                return Type::Money(code);
            }
            Type::Int => {
                let fix = format!(
                    "Write the {role} as a `decimal`: `{}`.",
                    as_decimal(&args[1])
                );
                self.emit(
                    ErrorId::TypeMismatch,
                    args[1].span(),
                    format!("`{name}` of a `decimal` {verb} a `decimal`, found `int`"),
                    Some(fix),
                    Some("decimal".into()),
                    Some("int".into()),
                );
            }
            other => self.builtin_mismatch(&args[1], name, "a `decimal`", &other),
        }
        self.places_and_rounding(which, args, span);
        Type::Decimal
    }

    /// `mul(a, b, places, r)` or `div(a, b, places, r)` whose first
    /// argument is an `int` or a `float` (v0.71): one diagnostic, whose
    /// fix writes each number as a decimal.
    fn numbers_for_decimals(
        &mut self,
        which: Builtin,
        args: &[Expr],
        first: &Type,
        span: Span,
    ) -> Type {
        let name = which.name();
        let second = self.check_expr(&args[1], None);
        let _ = self.check_expr(&args[2], Some(&Type::Int));
        self.named_arg(which, args, 3, span, "Rounding");
        let mut written = Vec::new();
        let mut whole = true;
        for (arg, ty) in [(&args[0], first), (&args[1], &second)] {
            match (arg, ty) {
                (Expr::Float { .. }, _) => written.push(format!("{}d", expr_text(arg))),
                (_, Type::Int) => written.push(as_decimal(arg)),
                (_, Type::Decimal | Type::Error) => written.push(expr_text(arg)),
                _ => {
                    whole = false;
                    written.push(expr_text(arg));
                }
            }
        }
        let fix = if whole {
            format!(
                "Write the numbers as decimals: `{name}({}, {}, {}, {})`. A decimal literal ends in `d`, and `to_decimal(n)` turns an `int` into one.",
                written[0],
                written[1],
                expr_text(&args[2]),
                expr_text(&args[3])
            )
        } else {
            format!("`{name}` with places takes two decimals. A `float` is not exact: write the number as a decimal literal, such as `1.5d`.")
        };
        self.emit(
            ErrorId::TypeMismatch,
            args[0].span(),
            format!("`{name}` with places takes two `decimal`s, found `{first}`"),
            Some(fix),
            Some("decimal".into()),
            Some(first.to_string()),
        );
        Type::Decimal
    }

    /// `mul(m, by, places, r)` or `div(m, by, places, r)`: money's forms
    /// have no places, since they round to the currency's minor unit
    /// (v0.71).
    fn money_call_with_places(&mut self, which: Builtin, args: &[Expr], span: Span) -> Type {
        let name = which.name();
        for arg in &args[1..] {
            let _ = self.check_loose(arg);
        }
        let call = format!(
            "{name}({}, {}, {})",
            expr_text(&args[0]),
            expr_text(&args[1]),
            expr_text(&args[3])
        );
        self.emit(
            ErrorId::Arity,
            span,
            format!("`{name}` of `money` expects 3 argument(s), found 4"),
            Some(format!("Money is rounded to its own minor unit, so it takes no places: write `{call}`. The places go with `{name}` of two decimals, `{name}(a, b, places, r)`.")),
            None,
            None,
        );
        Type::Money(self.currency_of(&args[0]))
    }

    /// The places and the rounding of `div(a, b, places, r)` and
    /// `ratio(a, b, places, r)` (v0.71), at `args[2]` and `args[3]`. A call
    /// that leaves out either is `SFR-E0098`, whose fix is the call with
    /// what is missing added: 18 places, which is what `/` and `ratio`
    /// kept before v0.71, and `Rounding.HalfUp`, which they used.
    fn places_and_rounding(&mut self, which: Builtin, args: &[Expr], span: Span) {
        let name = which.name();
        let written: Vec<String> = args[..2].iter().map(expr_text).collect();
        let (places, rounding) = match args.len() {
            4 => {
                let _ = self.check_expr(&args[2], Some(&Type::Int));
                // v0.71 review: a literal it cannot keep is reported now.
                self.literal_in(&args[2], name, "places", 0, MAX_DECIMAL_PLACES);
                self.named_arg(which, args, 3, span, "Rounding");
                return;
            }
            3 => {
                let third = self.check_expr(&args[2], None);
                match third {
                    Type::Enum(ref found, ref params)
                        if found == "Rounding" && params.is_empty() =>
                    {
                        ("18".to_string(), expr_text(&args[2]))
                    }
                    Type::Int | Type::Error => (expr_text(&args[2]), "Rounding.HalfUp".to_string()),
                    other => {
                        self.type_mismatch(args[2].span(), &Type::Int, &other);
                        return;
                    }
                }
            }
            _ => ("18".to_string(), "Rounding.HalfUp".to_string()),
        };
        let call = format!(
            "{name}({}, {}, {places}, {rounding})",
            written[0], written[1]
        );
        let what = if which == Builtin::Ratio {
            "`ratio` must say how it rounds".to_string()
        } else {
            format!("`{name}` of two decimals must say how it rounds")
        };
        let explained = match which {
            Builtin::Ratio => "the exact quotient, rounded once to the number of places given (0 to 18). 18 places, rounded with `Rounding.HalfUp`, is what `ratio(a, b)` did before v0.71; a rate or a share usually keeps fewer, such as 4.",
            Builtin::Div => "the exact quotient, rounded once to the number of places given (0 to 18). 18 places, rounded with `Rounding.HalfUp`, is what `/` did before v0.71; a rate or a share usually keeps fewer, such as 4.",
            _ => "the exact product, rounded once to the number of places given (0 to 18). A product that fits in 18 places is exact with `*`; for money, `mul(m, rate, r)` rounds to the minor unit.",
        };
        self.emit(
            ErrorId::RoundingNotNamed,
            span,
            what,
            Some(format!("Write `{call}`: {explained} {ROUNDING_CHOICES}")),
            Some("int, Rounding".into()),
            None,
        );
    }

    /// The `Rounding` of `to_int(d, r)` and `to_fixed(d, places, r)`
    /// (v0.71), at `args[index]`: only a `decimal` takes one.
    fn rounding_of_a_decimal(
        &mut self,
        which: Builtin,
        args: &[Expr],
        first: &Type,
        index: usize,
        span: Span,
    ) {
        let name = which.name();
        if *first == Type::Float {
            let x = expr_text(&args[0]);
            let fix = if which == Builtin::ToInt {
                format!("A `float` rounds with `round`, `floor`, or `ceil`: write `to_int(round({x}))`, or use a `decimal`, which takes a `Rounding`.")
            } else {
                format!("A `float` is written half away from zero: `to_fixed({x}, {})`. Use a `decimal` to name the rounding.", expr_text(&args[1]))
            };
            self.emit(
                ErrorId::TypeMismatch,
                args[0].span(),
                format!("`{name}` with a `Rounding` takes a `decimal`, found `float`"),
                Some(fix),
                Some("decimal".into()),
                Some("float".into()),
            );
            let _ = self.check_loose(&args[index]);
            return;
        }
        self.named_arg(which, args, index, span, "Rounding");
    }

    /// An argument that is an amount of money in any currency (v0.75):
    /// the currency its type names, if it names one.
    fn money_arg(&mut self, arg: &Expr) -> Option<&'static str> {
        match self.check_expr(arg, Some(&Type::MONEY)) {
            Type::Error => None,
            _ => self.currency_of(arg),
        }
    }

    /// `args[index]` of the built-in `which`, compared with a value of
    /// type `other` as `==` compares (v0.75): of the same type but for
    /// currencies, which the comparison checks while the program runs
    /// (`SFR-E0070`), and never of two currencies that the types name
    /// (`SFR-E0107`).
    fn compared_with(&mut self, which: Builtin, args: &[Expr], index: usize, other: &Type) {
        self.currency_soft = true;
        let ty = self.check_expr(&args[index], Some(other));
        self.currency_soft = false;
        if ty == Type::Error {
            return;
        }
        if let Err(codes) = self.comparable(other, &ty) {
            self.call_mixes(which, args, index, codes, args[index].span());
        }
    }

    /// `SFR-E0107` for a call of `which` whose `args[index]` is in another
    /// currency than an argument before it. The fix is the call with that
    /// argument converted.
    fn call_mixes(
        &mut self,
        which: Builtin,
        args: &[Expr],
        index: usize,
        codes: (&'static str, &'static str),
        span: Span,
    ) {
        let name = which.name();
        let written: Vec<String> = args.iter().map(expr_text).collect();
        let single = self
            .types_by_span
            .get(&args[index].span())
            .is_some_and(|ty| ty.referent().is_money());
        if !single {
            // An array or another value that holds amounts: there is no
            // one call to write in its place.
            self.emit(
                ErrorId::CurrencyTypes,
                span,
                format!("`{name}` mixes two currencies: `{}` and `{}`", codes.0, codes.1),
                Some(format!(
                    "SARFAR never converts on its own. Convert each amount `m` of `{}` with a rate you supply: {}.",
                    written[index],
                    crate::currency::conversions("m", codes.1, codes.0, |call| call)
                )),
                Some(format!("money[{}]", codes.0)),
                Some(format!("money[{}]", codes.1)),
            );
            return;
        }
        self.currencies_mixed(name, span, &args[index], codes, |conv| {
            let mut fixed = written.clone();
            fixed[index] = conv;
            format!("{name}({})", fixed.join(", "))
        });
    }

    pub(super) fn builtin_mismatch(
        &mut self,
        arg: &Expr,
        name: &str,
        expected: &str,
        actual: &Type,
    ) {
        // v0.76: a built-in that reads its argument reads no secret. A
        // secret is the reason only when the built-in would take the value
        // with every secret in it written as its `T`; otherwise the value
        // is refused as a plain one of its kind would be, so a function
        // form and a method form always agree (`len(m)` of a map is
        // `SFR-E0008` with or without secrets in it, `m.len()` accepted).
        let plain = actual.without_secrets();
        let because_secret = self.holds_secret(actual)
            && Builtin::from_name(name).is_some_and(|which| is_method_of(which, plain.referent()));
        let sortable = matches!(
            plain.referent(),
            Type::Array(elem) if matches!(
                **elem,
                Type::Int | Type::Float | Type::Decimal | Type::Money(_) | Type::Date | Type::String
            )
        );
        if name == "sort" && sortable && self.holds_secret(actual) {
            let elem = match actual.referent() {
                Type::Array(elem) => elem.to_string(),
                other => other.to_string(),
            };
            self.emit(
                ErrorId::SecretShown,
                arg.span(),
                format!("`sort` would order the secret values of `{}`, of type `{actual}`: the order tells what they hold", expr_text(arg)),
                Some(format!("There is no order on secrets, so no call sorts `{elem}` values. Keep a plain key beside each one, `[(string, {elem})]`, and sort by it: `sort_by(&mut pairs, fn(a: (string, {elem}), b: (string, {elem})) -> bool {{ a.0 < b.0 }})`; or sort the records they belong to by a plain field.")),
                Some("an array of `int`, `float`, `decimal`, `money`, `date`, or `string`".into()),
                Some(actual.to_string()),
            );
            return;
        }
        if because_secret && self.secret_read(arg, actual, &format!("`{name}`")) {
            return;
        }
        self.emit(
            ErrorId::TypeMismatch,
            arg.span(),
            format!("`{name}` expects {expected}, found `{actual}`"),
            Some(match (name, plain.referent()) {
                // v0.92: maps and sets have methods in their place.
                ("len", Type::Map(..) | Type::Set(_)) => {
                    format!("Write `{}.len()`.", operand(arg))
                }
                ("contains", Type::Map(..) | Type::Set(_)) => {
                    format!("Write `{}.has(...)`.", operand(arg))
                }
                _ => format!("Pass {expected} to `{name}`."),
            }),
            Some(expected.to_string()),
            Some(actual.to_string()),
        );
    }
}

/// `arg` without a `&` or `&mut` in front, as a method is written after it.
fn operand(arg: &Expr) -> String {
    let text = expr_text(arg);
    let text = text.strip_prefix('&').unwrap_or(&text);
    text.strip_prefix("mut ").unwrap_or(text).to_string()
}

/// What each `Rounding` does, for the fixes that name one.
const ROUNDING_CHOICES: &str = "`Rounding.HalfUp` rounds to the nearest, a tie away from zero (the commercial rule); `Rounding.HalfEven` sends a tie to the even neighbor (banker's rounding); the others are `Rounding.HalfDown`, `Rounding.Up`, `Rounding.Down`, `Rounding.Floor`, and `Rounding.Ceiling`.";

/// An `int` argument written as a `decimal`: `3d` for a literal, else
/// `to_decimal(n)`.
fn as_decimal(arg: &Expr) -> String {
    match arg {
        Expr::Int { value, .. } => format!("{value}d"),
        other => format!("to_decimal({})", expr_text(other)),
    }
}

/// Whether the built-in `which` can be written as a method of a value of
/// type `ty` (v0.72), `xs.push(v)` for `push(&mut xs, v)`: its first
/// parameter accepts `ty`. The built-ins that are not about a first
/// argument have no method form: `print`, `panic`, `assert`, `assert_eq`,
/// `args`, `read_line`, and the file and environment built-ins, whose
/// calls `@allow` finds by name.
pub(crate) fn is_method_of(which: Builtin, ty: &Type) -> bool {
    use Builtin::*;
    let number = matches!(ty, Type::Int | Type::Float | Type::Decimal | Type::Money(_));
    let exact = matches!(ty, Type::Int | Type::Decimal | Type::Money(_));
    match which {
        Len | Contains => matches!(ty, Type::Array(_) | Type::String | Type::Range),
        Slice => matches!(ty, Type::Array(_) | Type::String),
        Push | Pop | Sort | Reverse => matches!(ty, Type::Array(_)),
        ToString => !matches!(ty, Type::Error),
        // v0.77: `v.to_json()`. `from_json` reads a text into a type, and
        // is written `T.from_json(text)`.
        ToJson | ToJsonNumbers => !matches!(ty, Type::Error),
        FromJson => false,
        Split => matches!(ty, Type::String | Type::Money(_)),
        Join => matches!(ty, Type::Array(elem) if **elem == Type::String),
        Trim | TrimStart | TrimEnd | Chars | Upper | Lower | StartsWith | EndsWith | Replace
        | ParseInt | ParseFloat | ParseDecimal | ParseMoney | ParseIntBase | Find | LastFind
        | Lines | Words | PadStart | PadEnd | PadCenter | Repeated | StripPrefix | StripSuffix
        | CharCode | IsDigit | IsAlpha | IsSpace => *ty == Type::String,
        Abs => number,
        // v0.73: `min` and `max` of two dates.
        Min | Max => number || *ty == Type::Date,
        Pow => matches!(ty, Type::Int | Type::Float),
        Sign | GroupDigits => exact,
        ToFloat => matches!(ty, Type::Int | Type::Decimal),
        ToInt | ToFixed => matches!(ty, Type::Float | Type::Decimal),
        Floor | Ceil | Round | Sqrt => *ty == Type::Float,
        ToDecimal | ToBase | FromCharCode => *ty == Type::Int,
        RoundTo => matches!(ty, Type::Decimal | Type::Money(_)),
        Money => *ty == Type::Decimal,
        Amount | Currency | Allocate | Convert | ConvertDiv | Prorate | Ratio => ty.is_money(),
        // v0.71: `mul` and `div` of two decimals, with places.
        Mul | Div => matches!(ty, Type::Money(_) | Type::Decimal),
        Step | ToArray => *ty == Type::Range,
        // v0.74: `xs.sum()` and `xs.sum(zero)` of the numbers `sum` adds up.
        Sum => {
            matches!(ty, Type::Array(elem) if matches!(**elem, Type::Int | Type::Decimal | Type::Money(_)))
        }
        // v0.73: the date built-ins that take a date first, `d.year()`,
        // `d.add_days(3)`, `a.days_between(b)`. `date(y, m, d)` builds a
        // date and has no method form; `parse_date` reads a string and
        // `is_leap_year` a year.
        Year | Month | Day | Weekday | DayOfYear | DaysInMonth | StartOfMonth | EndOfMonth
        | DaysBetween | AddDays | AddMonths | AddYears | MonthsBetween | DayCount => {
            *ty == Type::Date
        }
        ParseDate => *ty == Type::String,
        IsLeapYear => *ty == Type::Int,
        Date => false,
        Print | Panic | Assert | AssertEq | Args | ReadLine | ReadInput | ReadFile | WriteFile
        | Env | EntryInput | EntryOutput => false,
        // v0.76: `s.mask(4)` is `mask(s, 4)`. `reveal` is always written
        // as the call `reveal(s)`, one spelling a reviewer searches for,
        // and takes its argument as `secret(v)` does; `redact(v)` is a
        // call too, so it is not offered on every value; `env_secret`
        // reads the environment, so it is not about a first argument.
        Mask => matches!(ty, Type::Secret(_)),
        Reveal | Secret | Redact | EnvSecret => false,
        // v0.86: calls that `@allow(db_read: ...)` is found by.
        DbQuery | DbQueryOne | DbQueryOptional | DbExecute | DbBegin | DbCommit | DbRollback => {
            false
        }
        // v0.87: one spelling a reviewer searches for.
        RequireApproval | ExpectApproved | ExpectDenied => false,
        MapInsert | MapRemove | MapGet | MapHas | MapLen | MapKeys | MapValues | SetInsert
        | SetRemove | SetHas | SetLen | SetValues | SetUnion | SetIntersection | SetDifference => {
            false
        }
    }
}

/// The fix for a step of 0 (v0.58), before the run (`SFR-E0082`) and
/// during it (`SFR-E0047`).
pub(crate) const ZERO_STEP_FIX: &str = "Use a step other than 0: a positive step counts up, as in `step(0..10, 2)`, and a negative one counts down, as in `step(10..=0, -1)`.";

/// Most places `to_fixed` writes for a `float` (v0.26) and, as
/// `round_to` keeps, for a `decimal` (v0.61).
pub(crate) const MAX_FLOAT_PLACES: i64 = 17;
pub(crate) const MAX_DECIMAL_PLACES: i64 = crate::decimal::MAX_SCALE as i64;
/// The bases `to_base` and `parse_int_base` take (v0.61): `0-9`, then
/// `a-z`.
pub(crate) const MIN_BASE: i64 = 2;
pub(crate) const MAX_BASE: i64 = 36;

/// The fix's wording for a number of places or a base, before the program
/// runs (`SFR-E0087`) and during it (`SFR-E0047`).
pub(crate) fn a_number_of(what: &str, low: i64, high: i64) -> String {
    match what {
        "base" => {
            format!("a base from {low} to {high}, such as 16 for hexadecimal or 2 for binary")
        }
        _ => format!("a number of {what} from {low} to {high}"),
    }
}

/// `0` or `-0`, as written.
fn is_literal_zero(expr: &Expr) -> bool {
    match expr {
        Expr::Int { value: 0, .. } => true,
        Expr::Unary {
            op: UnaryOp::Neg,
            expr,
            ..
        } => is_literal_zero(expr),
        _ => false,
    }
}

/// The prelude's `Rounding` and `Leftover` enums (v0.70).
fn rounding() -> Type {
    Type::Enum("Rounding".into(), Vec::new())
}

fn leftover() -> Type {
    Type::Enum("Leftover".into(), Vec::new())
}

/// Parameter and result types of the built-ins with a fixed signature.
fn simple_signature(which: Builtin) -> (Vec<Type>, Type) {
    let string = || Type::String;
    let strings = || Type::Array(Box::new(Type::String));
    match which {
        Builtin::Join => (vec![strings(), string()], string()),
        Builtin::Trim | Builtin::TrimStart | Builtin::TrimEnd | Builtin::Upper | Builtin::Lower => {
            (vec![string()], string())
        }
        Builtin::Chars => (vec![string()], strings()),
        Builtin::StartsWith | Builtin::EndsWith => (vec![string(), string()], Type::Bool),
        Builtin::Replace => (vec![string(), string(), string()], string()),
        // Floats (v0.26).
        // Decimals (v0.30).
        Builtin::ToDecimal => (vec![Type::Int], Type::Decimal),
        Builtin::ParseDecimal => (
            vec![string()],
            Type::Enum("Result".into(), vec![Type::Decimal, Type::String]),
        ),
        // Money (v0.46). `money`, `round_to`, `allocate`, `mul`, `div`,
        // `prorate`, and `sign` are typed apart (v0.70), each form with
        // its own parameters.
        Builtin::ParseMoney => (
            vec![string()],
            Type::Enum("Result".into(), vec![Type::Money(None), Type::String]),
        ),
        Builtin::Amount => (vec![Type::Money(None)], Type::Decimal),
        Builtin::Currency => (vec![Type::Money(None)], string()),
        Builtin::Convert | Builtin::ConvertDiv => (
            vec![Type::Money(None), string(), Type::Decimal, rounding()],
            Type::Money(None),
        ),
        Builtin::Ratio => (
            vec![Type::Money(None), Type::Money(None), Type::Int, rounding()],
            Type::Decimal,
        ),
        Builtin::Floor | Builtin::Ceil | Builtin::Round | Builtin::Sqrt => {
            (vec![Type::Float], Type::Float)
        }
        Builtin::ParseFloat => (
            vec![string()],
            Type::Enum("Result".into(), vec![Type::Float, Type::String]),
        ),
        // `to_fixed` and `group_digits` are typed apart (v0.61); this is
        // their first form.
        Builtin::ToFixed => (vec![Type::Float, Type::Int], string()),
        Builtin::GroupDigits => (vec![Type::Int, string()], string()),
        Builtin::ToBase => (vec![Type::Int, Type::Int], string()),
        Builtin::ParseIntBase => (
            vec![string(), Type::Int],
            Type::Enum("Result".into(), vec![Type::Int, Type::String]),
        ),
        // The prelude's types (v0.17).
        Builtin::ParseInt => (
            vec![string()],
            Type::Enum("Result".into(), vec![Type::Int, Type::String]),
        ),
        Builtin::Find => (
            vec![string(), string()],
            Type::Enum("Option".into(), vec![Type::Int]),
        ),
        // More strings (v0.34).
        Builtin::Lines | Builtin::Words => (vec![string()], strings()),
        Builtin::PadStart | Builtin::PadEnd | Builtin::PadCenter => {
            (vec![string(), Type::Int, string()], string())
        }
        Builtin::Repeated => (vec![string(), Type::Int], string()),
        Builtin::LastFind => (
            vec![string(), string()],
            Type::Enum("Option".into(), vec![Type::Int]),
        ),
        Builtin::StripPrefix | Builtin::StripSuffix => (
            vec![string(), string()],
            Type::Enum("Option".into(), vec![string()]),
        ),
        // Ranges (v0.58). `step` is typed apart, for its literal `0`.
        Builtin::Step => (vec![Type::Range, Type::Int], Type::Range),
        Builtin::ToArray => (vec![Type::Range], Type::Array(Box::new(Type::Int))),
        Builtin::CharCode => (vec![string()], Type::Int),
        Builtin::FromCharCode => (vec![Type::Int], string()),
        Builtin::IsDigit | Builtin::IsAlpha | Builtin::IsSpace => (vec![string()], Type::Bool),
        // Input and output (v0.18).
        Builtin::Args => (Vec::new(), strings()),
        Builtin::ReadLine => (Vec::new(), Type::Enum("Option".into(), vec![string()])),
        // All of standard input (v0.78).
        Builtin::ReadInput => (
            Vec::new(),
            Type::Enum("Result".into(), vec![string(), string()]),
        ),
        // A call of an entry (v0.78): only the compiler's code.
        Builtin::EntryInput => (Vec::new(), string()),
        Builtin::EntryOutput => (vec![string()], Type::nothing()),
        Builtin::ReadFile => (
            vec![string()],
            Type::Enum("Result".into(), vec![string(), string()]),
        ),
        Builtin::WriteFile => (
            vec![string(), string()],
            Type::Enum("Result".into(), vec![Type::Int, string()]),
        ),
        // The environment (v0.67).
        Builtin::Env => (vec![string()], Type::Enum("Option".into(), vec![string()])),
        // v0.76: `env` whose value is a secret.
        Builtin::EnvSecret => (
            vec![string()],
            Type::Enum("Option".into(), vec![Type::Secret(Box::new(string()))]),
        ),
        // Databases (v0.86), typed apart; these are their signatures, with
        // the first row's type as `T` and the values after the SQL left out.
        Builtin::DbQuery => (
            vec![string(), string()],
            Type::Enum(
                "Result".into(),
                vec![Type::Array(Box::new(Type::Param("T".into()))), string()],
            ),
        ),
        Builtin::DbQueryOne => (
            vec![string(), string()],
            Type::Enum("Result".into(), vec![Type::Param("T".into()), string()]),
        ),
        Builtin::DbQueryOptional => (
            vec![string(), string()],
            Type::Enum(
                "Result".into(),
                vec![
                    Type::Enum("Option".into(), vec![Type::Param("T".into())]),
                    string(),
                ],
            ),
        ),
        Builtin::DbExecute => (
            vec![string(), string()],
            Type::Enum("Result".into(), vec![Type::Int, string()]),
        ),
        // The prelude's own.
        Builtin::DbBegin | Builtin::DbCommit | Builtin::DbRollback => (
            vec![string()],
            Type::Enum("Result".into(), vec![Type::Int, string()]),
        ),
        // Approvals (v0.87), typed apart. They return nothing.
        Builtin::RequireApproval | Builtin::ExpectApproved | Builtin::ExpectDenied => {
            (vec![string()], Type::nothing())
        }
        // Dates (v0.73), typed apart; these are their signatures.
        Builtin::Date => (vec![Type::Int, Type::Int, Type::Int], Type::Date),
        Builtin::ParseDate => (
            vec![string()],
            Type::Enum("Result".into(), vec![Type::Date, string()]),
        ),
        Builtin::Year
        | Builtin::Month
        | Builtin::Day
        | Builtin::Weekday
        | Builtin::DayOfYear
        | Builtin::DaysInMonth => (vec![Type::Date], Type::Int),
        Builtin::IsLeapYear => (vec![Type::Int], Type::Bool),
        Builtin::StartOfMonth | Builtin::EndOfMonth => (vec![Type::Date], Type::Date),
        Builtin::DaysBetween => (vec![Type::Date, Type::Date], Type::Int),
        Builtin::MonthsBetween => (
            vec![
                Type::Date,
                Type::Date,
                Type::Enum("MonthEnd".into(), Vec::new()),
            ],
            Type::Int,
        ),
        Builtin::AddDays => (vec![Type::Date, Type::Int], Type::Date),
        Builtin::AddMonths | Builtin::AddYears => (
            vec![
                Type::Date,
                Type::Int,
                Type::Enum("MonthEnd".into(), Vec::new()),
            ],
            Type::Date,
        ),
        Builtin::DayCount => (
            vec![
                Type::Date,
                Type::Date,
                Type::Enum("DayCount".into(), Vec::new()),
            ],
            Type::Int,
        ),
        _ => (Vec::new(), Type::Error),
    }
}

/// A closure that calls the built-in `which`, as `SFR-E0010`'s fix shows
/// it (v0.54): its parameters and result have the built-in's own types, so
/// the closure type-checks where it is pasted. `expected` is the function
/// type the place wants, when one is known (an annotation, or a generic
/// call's parameter with what is known of it): it picks among a built-in's
/// forms, such as `len` of a string or of an array, and a parameter it
/// gives that fits is kept as written, borrow and all. What does not fit,
/// or is not known, is left out, and the built-in's first form is shown.
pub(super) fn closure_for(which: Builtin, expected: Option<&Type>) -> String {
    let arity = which.arity();
    let known = |ty: &Type| (!ty.contains_error()).then(|| ty.clone());
    // v0.71: a function type with as many parameters as a longer form
    // (`round_to(m, places, r)`, `div(a, b, places, r)`) gets that form.
    let (hints, ret_hint, longer) = match expected {
        Some(Type::Fn(params, ret)) if (arity..=which.max_arity()).contains(&params.len()) => (
            params.iter().map(known).collect(),
            known(ret),
            params.len() > arity,
        ),
        _ => (vec![None; arity], None, false),
    };
    let (mut params, mut ret) = value_signature(which, &hints, ret_hint, longer);
    // v0.75: where the place names currencies, the closure is written
    // with them: a function type keeps its currencies exactly, and the
    // built-in takes any, so the closure checks as it is pasted.
    if let Some(Type::Fn(wanted, wanted_ret)) = expected {
        if wanted.len() == params.len() {
            for (param, want) in params.iter_mut().zip(wanted) {
                if !want.contains_error() && want.without_currency() == param.1 {
                    param.1 = want.clone();
                }
            }
            if !wanted_ret.contains_error() && wanted_ret.without_currency() == ret {
                ret = (**wanted_ret).clone();
            }
        }
    }
    let written: Vec<String> = params
        .iter()
        .map(|(name, ty)| format!("{name}: {ty}"))
        .collect();
    let args: Vec<String> = params
        .iter()
        .map(|(name, ty)| match ty {
            Type::RefMut(_) => format!("&mut {name}"),
            _ => (*name).to_string(),
        })
        .collect();
    format!(
        "fn({}) -> {ret} {{ {}({}) }}",
        written.join(", "),
        which.name(),
        args.join(", ")
    )
}

/// A built-in's parameters, named, and its result, for signature help
/// (v0.57): the form that `args`, the types of its arguments as far as
/// they are known, call for (`len` of an array or of a string), else its
/// first form, as [`closure_for`] shows it. `longer` asks for the form
/// with a `Rounding` at the end, of a built-in that has two (v0.70).
pub(crate) fn builtin_signature(
    which: Builtin,
    args: &[Option<Type>],
    longer: bool,
) -> (Vec<(&'static str, Type)>, Type) {
    // v0.77: the JSON built-ins work for any type that is data, which a
    // signature shows as `T`; a closure that calls one is written with a
    // type of its own ([`closure_for`]).
    let t = || Type::Param("T".into());
    match which {
        Builtin::FromJson => (
            vec![("text", Type::String)],
            Type::Enum("Result".into(), vec![t(), Type::String]),
        ),
        Builtin::ToJson | Builtin::ToJsonNumbers if !matches!(args.first(), Some(Some(_))) => {
            (vec![("value", t())], Type::String)
        }
        _ => value_signature(which, args, None, longer),
    }
}

/// The forms of `which`, for signature help (v0.63): the first-argument
/// type that picks each form of a built-in whose parameters follow that
/// type, in the order they are shown, and whether the form is the longer
/// one that ends in a `Rounding` (v0.70: `round_to(d, places)` and
/// `round_to(d, places, r)` are two forms of one first type). Empty for a
/// built-in with one form, or one that takes any type.
pub(crate) fn builtin_forms(which: Builtin) -> Vec<(Type, bool)> {
    let array = || Type::Array(Box::new(Type::Param("T".into())));
    let short = |types: Vec<Type>| types.into_iter().map(|ty| (ty, false)).collect();
    match which {
        Builtin::Len | Builtin::Contains => short(vec![Type::String, array(), Type::Range]),
        Builtin::Slice => short(vec![Type::String, array()]),
        Builtin::Abs => short(vec![
            Type::Int,
            Type::Float,
            Type::Decimal,
            Type::Money(None),
        ]),
        Builtin::Min | Builtin::Max => short(vec![
            Type::Int,
            Type::Float,
            Type::Decimal,
            Type::Money(None),
            Type::Date,
        ]),
        Builtin::Pow => short(vec![Type::Int, Type::Float]),
        Builtin::ToFloat => short(vec![Type::Int, Type::Decimal]),
        // v0.71: `to_int(d, r)`, `to_fixed(d, places, r)`, and `div` of two
        // decimals.
        Builtin::ToInt => vec![
            (Type::Float, false),
            (Type::Decimal, false),
            (Type::Decimal, true),
        ],
        Builtin::Mul | Builtin::Div => short(vec![Type::Money(None), Type::Decimal]),
        Builtin::Split => short(vec![Type::String, Type::Money(None)]),
        // The forms of v0.61's formatting built-ins (added at integration).
        Builtin::ToFixed => vec![
            (Type::Float, false),
            (Type::Decimal, false),
            (Type::Decimal, true),
        ],
        Builtin::GroupDigits => short(vec![Type::Int, Type::Decimal, Type::Money(None)]),
        // v0.70.
        Builtin::Sign => short(vec![Type::Int, Type::Decimal, Type::Money(None)]),
        // v0.74: `sum(xs)`, and the longer form that starts from a zero.
        // Both are shown for the array the call is given.
        Builtin::Sum => vec![
            (Type::Array(Box::new(Type::Int)), false),
            (Type::Array(Box::new(Type::Int)), true),
        ],
        Builtin::RoundTo => vec![
            (Type::Decimal, false),
            (Type::Decimal, true),
            (Type::Money(None), true),
        ],
        Builtin::Money => vec![(Type::Decimal, false), (Type::Decimal, true)],
        _ => Vec::new(),
    }
}

/// A parameter's name in [`closure_for`], from its type.
fn name_for(ty: &Type) -> &'static str {
    match ty.referent() {
        Type::Int => "n",
        Type::Float => "x",
        Type::Decimal => "d",
        Type::Money(None) => "m",
        Type::Date => "d",
        Type::Range => "r",
        Type::String => "s",
        Type::Bool => "b",
        Type::Array(_) => "xs",
        _ => "value",
    }
}

/// The parameters (named) and result of the form of `which` that the
/// parameter types `hints` call for, for [`closure_for`].
fn value_signature(
    which: Builtin,
    hints: &[Option<Type>],
    ret_hint: Option<Type>,
    longer: bool,
) -> (Vec<(&'static str, Type)>, Type) {
    // v0.75: a built-in takes money in any currency, so its forms are
    // shown with plain `money`, whatever currency the hints name.
    let hints: Vec<Option<Type>> = hints
        .iter()
        .map(|hint| hint.as_ref().map(Type::without_currency))
        .collect();
    let ret_hint = ret_hint.map(|ty| ty.without_currency());
    let hint = |i: usize| hints.get(i).cloned().flatten();
    let first = hint(0);
    // The hint as written when it is `ty` or a borrow of it, else `ty`.
    let fit = |i: usize, ty: &Type| {
        hint(i)
            .filter(|h| h.referent() == ty && !matches!(h, Type::RefMut(_)))
            .unwrap_or_else(|| ty.clone())
    };
    let first_ref = first.as_ref().map(|h| h.referent().clone());
    let int = Type::Int;
    let string = Type::String;
    match which {
        Builtin::Len => match (&first, &first_ref) {
            (Some(h), Some(Type::String | Type::Array(_) | Type::Range))
                if !matches!(h, Type::RefMut(_)) =>
            {
                (vec![(name_for(h), h.clone())], int)
            }
            _ => (vec![("s", string)], int),
        },
        Builtin::Contains => match first_ref {
            Some(Type::Array(elem)) if !elem.contains_ref() && !matches!(*elem, Type::Fn(..)) => {
                let xs = fit(0, &Type::Array(elem.clone()));
                (vec![("xs", xs), ("value", fit(1, &elem))], Type::Bool)
            }
            Some(Type::Range) => (
                vec![("r", fit(0, &Type::Range)), ("n", fit(1, &int))],
                Type::Bool,
            ),
            _ => (
                vec![("s", fit(0, &string)), ("part", fit(1, &string))],
                Type::Bool,
            ),
        },
        Builtin::Slice => {
            let seq = match first_ref {
                Some(ty @ (Type::String | Type::Array(_))) => ty,
                _ => string,
            };
            let name = name_for(&seq);
            (
                vec![
                    (name, fit(0, &seq)),
                    ("start", fit(1, &int)),
                    ("end", fit(2, &int)),
                ],
                seq,
            )
        }
        // v0.77: `from_json` decodes into the type the place wants, and
        // `to_json` writes a value of any type that is data.
        Builtin::FromJson => {
            let ret = match ret_hint {
                Some(Type::Enum(name, parts))
                    if name == "Result"
                        && parts.len() == 2
                        && parts[1] == string
                        && !parts[0].contains_ref() =>
                {
                    Type::Enum(name, parts)
                }
                _ => Type::Enum("Result".into(), vec![int, string.clone()]),
            };
            (vec![("text", fit(0, &string))], ret)
        }
        Builtin::ToJson | Builtin::ToJsonNumbers => {
            let value = first
                .filter(|h| !matches!(h, Type::RefMut(_)) && !matches!(h.referent(), Type::Fn(..)))
                .unwrap_or(int);
            (vec![("value", value)], string)
        }
        Builtin::ToString | Builtin::Print => {
            let (value, ret) = if which == Builtin::Print {
                (string, int)
            } else {
                (int, string)
            };
            match first.filter(|h| !matches!(h, Type::RefMut(_))) {
                Some(h) => (vec![(name_for(&h), h)], ret),
                None => (vec![(name_for(&value), value)], ret),
            }
        }
        Builtin::Abs | Builtin::Min | Builtin::Max | Builtin::Pow => {
            let numeric = match first_ref {
                Some(ty @ (Type::Int | Type::Float)) => ty,
                Some(ty @ (Type::Decimal | Type::Money(None))) if which != Builtin::Pow => ty,
                Some(Type::Date) if matches!(which, Builtin::Min | Builtin::Max) => Type::Date,
                _ => int,
            };
            let names: &[&'static str] = match which {
                Builtin::Abs => &[name_for(&numeric)],
                Builtin::Pow => &["base", "exp"],
                _ => &["a", "b"],
            };
            let params = names
                .iter()
                .enumerate()
                .map(|(i, name)| (*name, fit(i, &numeric)))
                .collect();
            (params, numeric)
        }
        Builtin::ToFloat | Builtin::ToInt => {
            let (usual, ret) = if which == Builtin::ToFloat {
                (Type::Int, Type::Float)
            } else {
                (Type::Float, Type::Int)
            };
            let from = match first_ref {
                Some(ty) if ty == usual || ty == Type::Decimal => ty,
                _ => usual,
            };
            let mut params = vec![(name_for(&from), fit(0, &from))];
            if longer && from == Type::Decimal && which == Builtin::ToInt {
                params.push(("r", rounding()));
            }
            (params, ret)
        }
        // v0.61: of a `decimal` too, and of `decimal` or `money`.
        Builtin::ToFixed => {
            let x = match first_ref {
                Some(Type::Decimal) => Type::Decimal,
                _ => Type::Float,
            };
            let mut params = vec![(name_for(&x), fit(0, &x)), ("places", fit(1, &int))];
            if longer && x == Type::Decimal {
                params.push(("r", rounding()));
            }
            (params, string)
        }
        Builtin::GroupDigits => {
            let x = match first_ref {
                Some(ty @ (Type::Decimal | Type::Money(None))) => ty,
                _ => Type::Int,
            };
            (
                vec![(name_for(&x), fit(0, &x)), ("sep", fit(1, &string))],
                string,
            )
        }
        // v0.70: `split` of money names where the left-over units go.
        Builtin::Split => match first_ref {
            Some(Type::Money(None)) => (
                vec![
                    ("m", fit(0, &Type::Money(None))),
                    ("parts", fit(1, &int)),
                    ("leftover", leftover()),
                ],
                Type::Array(Box::new(Type::Money(None))),
            ),
            _ => (
                vec![("s", fit(0, &string)), ("sep", fit(1, &string))],
                Type::Array(Box::new(Type::String)),
            ),
        },
        // Money arithmetic that says how it rounds (v0.70). `mul` and
        // `div` take a `decimal` or an `int`.
        // v0.71: `div(a, b, places, r)` of two decimals.
        // A function type of four parameters is that form whatever its
        // parameters are (v0.71 review: a generic `fn(T, T, int,
        // Rounding) -> U`).
        Builtin::Mul | Builtin::Div if longer || matches!(first_ref, Some(Type::Decimal)) => (
            vec![
                ("a", fit(0, &Type::Decimal)),
                ("b", fit(1, &Type::Decimal)),
                ("places", fit(2, &int)),
                ("r", rounding()),
            ],
            Type::Decimal,
        ),
        Builtin::Mul | Builtin::Div => {
            let by = match hint(1).as_ref().map(Type::referent) {
                Some(Type::Int) => Type::Int,
                _ => Type::Decimal,
            };
            (
                vec![
                    ("m", fit(0, &Type::Money(None))),
                    ("by", fit(1, &by)),
                    ("r", rounding()),
                ],
                Type::Money(None),
            )
        }
        Builtin::Prorate => {
            let share = match hint(1).as_ref().map(Type::referent) {
                Some(ty @ (Type::Decimal | Type::Money(None))) => ty.clone(),
                _ => Type::Int,
            };
            (
                vec![
                    ("m", fit(0, &Type::Money(None))),
                    ("part", fit(1, &share)),
                    ("whole", fit(2, &share)),
                    ("r", rounding()),
                ],
                Type::Money(None),
            )
        }
        Builtin::Sign => {
            let x = match first_ref {
                Some(ty @ (Type::Decimal | Type::Money(None))) => ty,
                _ => Type::Int,
            };
            (vec![(name_for(&x), fit(0, &x))], int)
        }
        // v0.74: `sum(xs)`, and `sum(xs, zero)`, which starts from `zero`.
        Builtin::Sum => {
            let elem = match first_ref {
                Some(Type::Array(elem)) if matches!(*elem, Type::Decimal | Type::Money(None)) => {
                    *elem
                }
                _ => Type::Int,
            };
            let mut params = vec![("xs", fit(0, &Type::Array(Box::new(elem.clone()))))];
            if longer {
                params.push(("zero", fit(1, &elem)));
            }
            (params, elem)
        }
        Builtin::RoundTo => {
            let x = match first_ref {
                Some(Type::Money(None)) => Type::Money(None),
                _ => Type::Decimal,
            };
            let mut params = vec![(name_for(&x), fit(0, &x)), ("places", fit(1, &int))];
            if longer || x == Type::Money(None) {
                params.push(("r", rounding()));
            }
            (params, x)
        }
        Builtin::Money => {
            let mut params = vec![("value", fit(0, &Type::Decimal)), ("code", fit(1, &string))];
            if longer {
                params.push(("r", rounding()));
            }
            (params, Type::Money(None))
        }
        Builtin::Allocate => {
            let weights = match hint(1).as_ref().map(Type::referent) {
                Some(Type::Array(elem)) if matches!(**elem, Type::Decimal | Type::Money(None)) => {
                    Type::Array(elem.clone())
                }
                _ => Type::Array(Box::new(int.clone())),
            };
            (
                vec![
                    ("m", fit(0, &Type::Money(None))),
                    ("weights", fit(1, &weights)),
                ],
                Type::Array(Box::new(Type::Money(None))),
            )
        }
        // Secret values (v0.76): `secret(v)` of the value's type, a
        // `secret[string]` when nothing is known.
        Builtin::Secret => {
            let value = first
                .filter(|h| !h.is_ref() && !matches!(h, Type::Secret(_)))
                .unwrap_or(string);
            (
                vec![("value", value.clone())],
                Type::Secret(Box::new(value)),
            )
        }
        Builtin::Reveal => match first.filter(|h| !h.is_ref()) {
            Some(Type::Secret(inner)) => (vec![("s", Type::Secret(inner.clone()))], *inner),
            _ => (vec![("s", Type::Secret(Box::new(string.clone())))], string),
        },
        Builtin::Mask => {
            let secret = match first_ref {
                Some(Type::Secret(inner)) if *inner == Type::Int => Type::Secret(inner),
                _ => Type::Secret(Box::new(string.clone())),
            };
            (vec![("s", fit(0, &secret)), ("keep", fit(1, &int))], string)
        }
        Builtin::Redact => match first.filter(|h| !matches!(h, Type::RefMut(_))) {
            Some(h) => (vec![("value", h)], string),
            None => (
                vec![("value", Type::Secret(Box::new(string.clone())))],
                string,
            ),
        },
        // `panic` never returns, so the result is whatever is wanted.
        Builtin::Panic => (
            vec![("message", fit(0, &string))],
            ret_hint.filter(|ty| !ty.contains_ref()).unwrap_or(int),
        ),
        Builtin::Assert => (vec![("cond", fit(0, &Type::Bool))], Type::Bool),
        Builtin::AssertEq => {
            let ty = match first_ref {
                Some(ty) if !matches!(ty, Type::Fn(..)) && !ty.contains_ref() => ty,
                _ => int,
            };
            (vec![("a", fit(0, &ty)), ("b", fit(1, &ty))], Type::Bool)
        }
        Builtin::Push | Builtin::Pop | Builtin::Sort | Builtin::Reverse => {
            let elem = match first {
                Some(Type::RefMut(inner)) => match *inner {
                    Type::Array(elem) => Some(*elem),
                    _ => None,
                },
                _ => None,
            };
            let sortable = |e: &Type| {
                matches!(
                    e,
                    Type::Int
                        | Type::Float
                        | Type::Decimal
                        | Type::Money(None)
                        | Type::Date
                        | Type::String
                )
            };
            let elem = elem
                .filter(|e| which != Builtin::Sort || sortable(e))
                .unwrap_or(Type::Int);
            let xs = (
                "xs",
                Type::RefMut(Box::new(Type::Array(Box::new(elem.clone())))),
            );
            match which {
                Builtin::Push => (vec![xs, ("value", fit(1, &elem))], int),
                Builtin::Pop => (vec![xs], elem),
                _ => (vec![xs], int),
            }
        }
        simple => {
            let (types, ret) = simple_signature(simple);
            let names: &[&'static str] = match simple {
                Builtin::Join => &["parts", "sep"],
                Builtin::StartsWith | Builtin::StripPrefix => &["s", "prefix"],
                Builtin::EndsWith | Builtin::StripSuffix => &["s", "suffix"],
                Builtin::Replace => &["s", "old", "new"],
                Builtin::Convert | Builtin::ConvertDiv => &["m", "code", "rate", "r"],
                Builtin::Ratio => &["a", "b", "places", "r"],
                Builtin::ToBase => &["n", "base"],
                Builtin::ParseIntBase => &["s", "base"],
                Builtin::Find | Builtin::LastFind => &["s", "part"],
                Builtin::PadStart | Builtin::PadEnd | Builtin::PadCenter => &["s", "width", "fill"],
                Builtin::Repeated => &["s", "n"],
                Builtin::Step => &["r", "by"],
                Builtin::CharCode => &["c"],
                Builtin::ReadFile => &["path"],
                Builtin::WriteFile => &["path", "text"],
                Builtin::Env | Builtin::EnvSecret => &["name"],
                which if which.is_sql() => &["database", "sql"],
                which if which.is_approval() => &["text"],
                Builtin::Date => &["year", "month", "day"],
                Builtin::ParseDate => &["s"],
                Builtin::IsLeapYear => &["year"],
                Builtin::DaysBetween => &["a", "b"],
                Builtin::MonthsBetween => &["a", "b", "rule"],
                Builtin::AddDays => &["d", "days"],
                Builtin::AddMonths => &["d", "months", "rule"],
                Builtin::AddYears => &["d", "years", "rule"],
                Builtin::DayCount => &["start", "end", "convention"],
                _ => &[],
            };
            let params = types
                .iter()
                .enumerate()
                .map(|(i, ty)| {
                    let name = names.get(i).copied().unwrap_or_else(|| name_for(ty));
                    (name, fit(i, ty))
                })
                .collect();
            (params, ret)
        }
    }
}
