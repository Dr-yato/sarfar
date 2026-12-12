//! Types of the built-in functions (see `crate::builtins`).

use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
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
        let name = which.name();
        if args.len() != which.arity() {
            self.emit(
                ErrorId::Arity,
                span,
                format!(
                    "`{name}` expects {} argument(s), found {}",
                    which.arity(),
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
        if which.is_set() {
            return self.synth_set_builtin(which, args);
        }
        match which {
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
                        let _ = self.check_expr(&args[1], Some(&inner));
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
                let most = match first {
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
                Type::String
            }
            Builtin::GroupDigits => {
                let first = self.check_expr(&args[0], None);
                if !matches!(first, Type::Int | Type::Decimal | Type::Money | Type::Error) {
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
            Builtin::ToString => {
                let _ = self.check_expr(&args[0], None);
                Type::String
            }
            Builtin::Print => {
                let _ = self.check_expr(&args[0], None);
                Type::Int
            }
            // `int` or `float` (v0.26); every argument has the first one's type.
            Builtin::Abs | Builtin::Min | Builtin::Max | Builtin::Pow => {
                let first = self.check_expr(&args[0], None);
                let ty = match first {
                    Type::Int | Type::Float | Type::Error => first,
                    // v0.30: `abs`, `min`, and `max`, but no `pow`; the same
                    // for `money` (v0.46).
                    Type::Decimal | Type::Money if which != Builtin::Pow => first,
                    other => {
                        let expected = if which == Builtin::Pow {
                            "`int` or `float`"
                        } else {
                            "`int`, `float`, `decimal`, or `money`"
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
                if which == Builtin::ToFloat {
                    Type::Float
                } else {
                    Type::Int
                }
            }
            // `split(m, n)` divides `money` into `n` parts (v0.46); on a
            // string it cuts at a separator (v0.15).
            Builtin::Split => {
                let first = self.check_expr(&args[0], None);
                match first.referent() {
                    Type::Money => {
                        let _ = self.check_expr(&args[1], Some(&Type::Int));
                        Type::Array(Box::new(Type::Money))
                    }
                    Type::String => {
                        let _ = self.check_expr(&args[1], Some(&Type::String));
                        Type::Array(Box::new(Type::String))
                    }
                    Type::Error => {
                        let _ = self.check_expr(&args[1], None);
                        Type::Error
                    }
                    other => {
                        let other = other.clone();
                        self.builtin_mismatch(&args[0], name, "`string` or `money`", &other);
                        let _ = self.check_expr(&args[1], None);
                        Type::Error
                    }
                }
            }
            // `panic(message)` never returns (v0.35), so it takes the type
            // its place expects, or `int` where nothing is expected.
            Builtin::Panic => {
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
                let hint = (left != Type::Error).then_some(left);
                let _ = self.check_expr(&args[1], hint.as_ref());
                Type::Bool
            }
            Builtin::Push | Builtin::Pop | Builtin::Sort | Builtin::Reverse => {
                self.allow_borrow = true;
                let ty = self.check_expr(&args[0], None);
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
                        let fix = match &args[0] {
                            Expr::Name { name: owner, .. } => {
                                format!("Lend the array mutably: `{name}(&mut {owner}, ...)`.")
                            }
                            Expr::Borrow { expr, .. } => format!(
                                "Lend it mutably: `&mut {}`.",
                                crate::pretty::expr_text(expr)
                            ),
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
                        let _ = self.check_expr(&args[1], elem.as_ref());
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
                                    | Type::Money
                                    | Type::String
                            )
                        }) {
                            self.builtin_mismatch(
                                &args[0],
                                name,
                                "an array of `int`, `float`, `decimal`, `money`, or `string`",
                                &Type::RefMut(Box::new(Type::Array(Box::new(elem)))),
                            );
                        }
                        Type::Int
                    }
                    _ => Type::Int,
                }
            }
            simple => {
                let (params, ret) = simple_signature(simple);
                for (arg, param) in args.iter().zip(&params) {
                    let _ = self.check_expr(arg, Some(param));
                }
                ret
            }
        }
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

    pub(super) fn builtin_mismatch(
        &mut self,
        arg: &Expr,
        name: &str,
        expected: &str,
        actual: &Type,
    ) {
        self.emit(
            ErrorId::TypeMismatch,
            arg.span(),
            format!("`{name}` expects {expected}, found `{actual}`"),
            Some(format!("Pass {expected} to `{name}`.")),
            Some(expected.to_string()),
            Some(actual.to_string()),
        );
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
        Builtin::RoundTo => (vec![Type::Decimal, Type::Int], Type::Decimal),
        Builtin::ParseDecimal => (
            vec![string()],
            Type::Enum("Result".into(), vec![Type::Decimal, Type::String]),
        ),
        // Money (v0.46).
        Builtin::Money => (vec![Type::Decimal, string()], Type::Money),
        Builtin::ParseMoney => (
            vec![string()],
            Type::Enum("Result".into(), vec![Type::Money, Type::String]),
        ),
        Builtin::Amount => (vec![Type::Money], Type::Decimal),
        Builtin::Currency => (vec![Type::Money], string()),
        Builtin::Allocate => (
            vec![Type::Money, Type::Array(Box::new(Type::Int))],
            Type::Array(Box::new(Type::Money)),
        ),
        Builtin::Convert => (vec![Type::Money, string(), Type::Decimal], Type::Money),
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
    let (hints, ret_hint) = match expected {
        Some(Type::Fn(params, ret)) if params.len() == arity => {
            (params.iter().map(known).collect(), known(ret))
        }
        _ => (vec![None; arity], None),
    };
    let (params, ret) = value_signature(which, &hints, ret_hint);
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
/// (v0.57): the form that `first`, the type of its first argument, calls
/// for (`len` of an array or of a string), else its first form, as
/// [`closure_for`] shows it.
pub(crate) fn builtin_signature(
    which: Builtin,
    first: Option<&Type>,
) -> (Vec<(&'static str, Type)>, Type) {
    value_signature(which, &[first.cloned()], None)
}

/// The first-argument types that pick each form of `which`, for signature
/// help (v0.63): one per form of a built-in whose parameters follow the
/// type of its first argument, in the order they are shown; empty for a
/// built-in with one form, or one that takes any type.
pub(crate) fn builtin_forms(which: Builtin) -> Vec<Type> {
    let array = || Type::Array(Box::new(Type::Param("T".into())));
    match which {
        Builtin::Len | Builtin::Contains => vec![Type::String, array(), Type::Range],
        Builtin::Slice => vec![Type::String, array()],
        Builtin::Abs | Builtin::Min | Builtin::Max => {
            vec![Type::Int, Type::Float, Type::Decimal, Type::Money]
        }
        Builtin::Pow => vec![Type::Int, Type::Float],
        Builtin::ToFloat => vec![Type::Int, Type::Decimal],
        Builtin::ToInt => vec![Type::Float, Type::Decimal],
        Builtin::Split => vec![Type::String, Type::Money],
        // The forms of v0.61's formatting built-ins (added at integration).
        Builtin::ToFixed => vec![Type::Float, Type::Decimal],
        Builtin::GroupDigits => vec![Type::Int, Type::Decimal, Type::Money],
        _ => Vec::new(),
    }
}

/// A parameter's name in [`closure_for`], from its type.
fn name_for(ty: &Type) -> &'static str {
    match ty.referent() {
        Type::Int => "n",
        Type::Float => "x",
        Type::Decimal => "d",
        Type::Money => "m",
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
) -> (Vec<(&'static str, Type)>, Type) {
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
                Some(ty @ (Type::Decimal | Type::Money)) if which != Builtin::Pow => ty,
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
            (vec![(name_for(&from), fit(0, &from))], ret)
        }
        // v0.61: of a `decimal` too, and of `decimal` or `money`.
        Builtin::ToFixed => {
            let x = match first_ref {
                Some(Type::Decimal) => Type::Decimal,
                _ => Type::Float,
            };
            (
                vec![(name_for(&x), fit(0, &x)), ("places", fit(1, &int))],
                string,
            )
        }
        Builtin::GroupDigits => {
            let x = match first_ref {
                Some(ty @ (Type::Decimal | Type::Money)) => ty,
                _ => Type::Int,
            };
            (
                vec![(name_for(&x), fit(0, &x)), ("sep", fit(1, &string))],
                string,
            )
        }
        Builtin::Split => match first_ref {
            Some(Type::Money) => (
                vec![("m", fit(0, &Type::Money)), ("parts", fit(1, &int))],
                Type::Array(Box::new(Type::Money)),
            ),
            _ => (
                vec![("s", fit(0, &string)), ("sep", fit(1, &string))],
                Type::Array(Box::new(Type::String)),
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
                    Type::Int | Type::Float | Type::Decimal | Type::Money | Type::String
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
                Builtin::RoundTo => &["d", "places"],
                Builtin::Money => &["value", "code"],
                Builtin::Allocate => &["m", "ratios"],
                Builtin::Convert => &["m", "code", "rate"],
                Builtin::ToBase => &["n", "base"],
                Builtin::ParseIntBase => &["s", "base"],
                Builtin::Find | Builtin::LastFind => &["s", "part"],
                Builtin::PadStart | Builtin::PadEnd | Builtin::PadCenter => &["s", "width", "fill"],
                Builtin::Repeated => &["s", "n"],
                Builtin::Step => &["r", "by"],
                Builtin::CharCode => &["c"],
                Builtin::ReadFile => &["path"],
                Builtin::WriteFile => &["path", "text"],
                Builtin::Env => &["name"],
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
