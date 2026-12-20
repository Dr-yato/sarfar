//! Types of the `date` built-ins and of operators on dates (v0.73). A date
//! is a day of the calendar, not a number: `+`, `-`, `*`, `/`, and `%` on
//! one are `SFR-E0104`, whose fix is the call that says what was meant,
//! `days_between(a, b)` or `add_days(d, n)`. A `date(y, m, d)` written
//! with literal numbers that the calendar does not have is `SFR-E0103`
//! before the program runs; any other is checked when it runs.

use super::Checker;
use crate::ast::*;
use crate::date::Date;
use crate::diagnostics::ErrorId;
use crate::pretty::expr_text;
use crate::span::Span;

impl Checker {
    /// A call of one of the date built-ins, with the right number of
    /// arguments, or one fewer for a built-in that names its calendar rule.
    pub(super) fn synth_date_builtin(&mut self, which: Builtin, args: &[Expr], span: Span) -> Type {
        let date = Type::Date;
        match which {
            Builtin::Date => {
                for arg in args {
                    let _ = self.check_expr(arg, Some(&Type::Int));
                }
                let literal: Vec<i64> = args.iter().filter_map(int_pattern_value).collect();
                if let [y, m, d] = literal[..] {
                    if let Err(e) = Date::from_ymd(y, m, d) {
                        self.emit(
                            ErrorId::InvalidDate,
                            span,
                            e.message(),
                            Some(e.fix()),
                            Some("a date of the calendar".into()),
                            Some(format!("date({y}, {m}, {d})")),
                        );
                    }
                }
                date
            }
            Builtin::ParseDate => {
                let _ = self.check_expr(&args[0], Some(&Type::String));
                Type::Enum("Result".into(), vec![date, Type::String])
            }
            Builtin::IsLeapYear => {
                let _ = self.check_expr(&args[0], Some(&Type::Int));
                Type::Bool
            }
            Builtin::Year
            | Builtin::Month
            | Builtin::Day
            | Builtin::Weekday
            | Builtin::DayOfYear
            | Builtin::DaysInMonth => {
                self.date_arg(which, &args[0]);
                Type::Int
            }
            Builtin::StartOfMonth | Builtin::EndOfMonth => {
                self.date_arg(which, &args[0]);
                date
            }
            Builtin::DaysBetween => {
                self.date_arg(which, &args[0]);
                self.date_arg(which, &args[1]);
                Type::Int
            }
            Builtin::MonthsBetween => {
                self.date_arg(which, &args[0]);
                self.date_arg(which, &args[1]);
                self.named_arg(which, args, 2, span, "MonthEnd");
                Type::Int
            }
            Builtin::AddDays => {
                self.date_arg(which, &args[0]);
                let _ = self.check_expr(&args[1], Some(&Type::Int));
                date
            }
            Builtin::AddMonths | Builtin::AddYears => {
                self.date_arg(which, &args[0]);
                let _ = self.check_expr(&args[1], Some(&Type::Int));
                self.named_arg(which, args, 2, span, "MonthEnd");
                date
            }
            Builtin::DayCount => {
                self.date_arg(which, &args[0]);
                self.date_arg(which, &args[1]);
                self.named_arg(which, args, 2, span, "DayCount");
                Type::Int
            }
            _ => Type::Error,
        }
    }

    /// An argument that must be a `date`, or a borrow of one.
    fn date_arg(&mut self, which: Builtin, arg: &Expr) {
        let ty = self.check_expr(arg, None);
        match ty.referent() {
            Type::Date | Type::Error => {}
            other => {
                let other = other.clone();
                let name = which.name();
                let fix = match other {
                    Type::String => format!(
                        "Make a date from the text with `parse_date({})`, which returns a `Result[date, string]`: match on it, or take the date out with `?` in a function that returns a `Result`.",
                        expr_text(arg)
                    ),
                    Type::Int => "Pass a `date`, such as `date(2026, 12, 15)`.".to_string(),
                    _ => format!("Pass a `date` to `{name}`."),
                };
                self.emit(
                    ErrorId::TypeMismatch,
                    arg.span(),
                    format!("`{name}` expects a `date`, found `{other}`"),
                    Some(fix),
                    Some("date".into()),
                    Some(other.to_string()),
                );
            }
        }
    }

    /// `left op right` where `left` is a `date`: `SFR-E0104`, with the call
    /// to write. The checker goes on with the type the call would have.
    pub(super) fn date_operand(
        &mut self,
        op: BinOp,
        left: &Expr,
        right: &Expr,
        whole: Span,
    ) -> Type {
        let r = self.check_expr(right, None);
        if r == Type::Error {
            return Type::Error;
        }
        let symbol = op.symbol();
        let (l_text, r_text) = (expr_text(left), expr_text(right));
        let (message, fix, result) = match (op, &r) {
            (BinOp::Add, Type::Int) => (
                "`+` does not add days to a date".to_string(),
                format!("Write `add_days({l_text}, {r_text})`. For months or years, write `add_months({l_text}, n, MonthEnd.Clamp)` or `add_years({l_text}, n, MonthEnd.Clamp)`, which say what happens to a day the month does not have."),
                Type::Date,
            ),
            (BinOp::Sub, Type::Int) => (
                "`-` does not take days from a date".to_string(),
                format!(
                    "Write `add_days({l_text}, {})`: a negative number of days goes back.",
                    negated(right)
                ),
                Type::Date,
            ),
            (BinOp::Sub, Type::Date) => (
                "`-` does not count the days between two dates".to_string(),
                format!("Write `days_between({r_text}, {l_text})`: the calendar days from `{r_text}` to `{l_text}`, negative when `{l_text}` is earlier. For whole months, `months_between({r_text}, {l_text}, MonthEnd.Clamp)`; for an interest period, `day_count({r_text}, {l_text}, DayCount.Actual)`."),
                Type::Int,
            ),
            (BinOp::Add, Type::Date) => (
                "two dates do not add".to_string(),
                format!("For the days from one to the other, write `days_between({l_text}, {r_text})`."),
                Type::Error,
            ),
            (BinOp::Add | BinOp::Sub, _) => (
                format!("`{symbol}` does not move a date by a `{r}`"),
                format!("A date moves by a whole number of days, an `int`: `add_days({l_text}, n)`. For months or years, `add_months({l_text}, n, MonthEnd.Clamp)` or `add_years({l_text}, n, MonthEnd.Clamp)`."),
                Type::Error,
            ),
            (BinOp::Rem, _) => (
                "a date has no remainder".to_string(),
                format!("For the day of the week, write `weekday({l_text})` (1 for Monday to 7 for Sunday); for the day of the month, `day({l_text})`; for the day of the year, `day_of_year({l_text})`."),
                Type::Error,
            ),
            _ => (
                format!("`{symbol}` has no meaning for a date"),
                format!("A date is a day of the calendar, not a number. Move it with `add_days({l_text}, n)` or `add_months({l_text}, n, MonthEnd.Clamp)`; count the days between two dates with `days_between(a, b)`; read its parts with `year({l_text})`, `month({l_text})`, and `day({l_text})`."),
                Type::Error,
            ),
        };
        self.emit(
            ErrorId::DateArithmetic,
            whole,
            message,
            Some(fix),
            Some(expected_call(op, &r).into()),
            Some(format!("date {symbol} {r}")),
        );
        result
    }

    /// `left op right` where `right` is a `date` and `left` is not.
    pub(super) fn date_on_right(
        &mut self,
        op: BinOp,
        left: &Expr,
        right: &Expr,
        l: &Type,
        whole: Span,
    ) {
        let symbol = op.symbol();
        let (l_text, r_text) = (expr_text(left), expr_text(right));
        let (message, fix) = match (op, l) {
            (BinOp::Add, Type::Int) => (
                "`+` does not add days to a date".to_string(),
                format!("Write `add_days({r_text}, {l_text})`."),
            ),
            (BinOp::Sub, _) => (
                "a date cannot be taken from a number".to_string(),
                format!("For the days from one date to another, write `days_between(a, b)`; to go back from `{r_text}`, `add_days({r_text}, -n)`."),
            ),
            _ => (
                format!("`{symbol}` has no meaning for a date"),
                format!("A date is a day of the calendar, not a number. Move it with `add_days({r_text}, n)`; count the days between two dates with `days_between(a, b)`."),
            ),
        };
        self.emit(
            ErrorId::DateArithmetic,
            whole,
            message,
            Some(fix),
            Some("add_days(date, int)".into()),
            Some(format!("{l} {symbol} date")),
        );
    }
}

/// A built-in whose first argument is a date, called as a method or read
/// as a field of one: `d.year()`, `d.add_days(3)`, `d.year`.
pub(super) fn takes_a_date_first(name: &str) -> bool {
    matches!(
        Builtin::from_name(name),
        Some(
            Builtin::Year
                | Builtin::Month
                | Builtin::Day
                | Builtin::Weekday
                | Builtin::DayOfYear
                | Builtin::DaysInMonth
                | Builtin::StartOfMonth
                | Builtin::EndOfMonth
                | Builtin::DaysBetween
                | Builtin::AddDays
                | Builtin::AddMonths
                | Builtin::AddYears
                | Builtin::MonthsBetween
                | Builtin::DayCount
                | Builtin::ToString
        )
    )
}

impl Checker {
    /// `SFR-E0040` for `d.name`, where `name` is a built-in that takes the
    /// date first (v0.73): a date has no fields. Since v0.72 the built-in
    /// may be written as a method, so the fix names the call both ways,
    /// `d.year()` and `year(d)`.
    pub(super) fn date_builtin_as_member(&mut self, recv: &Expr, name: &str, span: Span) {
        let text = expr_text(recv);
        let rest = match Builtin::from_name(name).map(Builtin::arity) {
            Some(1) | None => String::new(),
            Some(_) => ", ...".to_string(),
        };
        let method = if rest.is_empty() {
            format!("{text}.{name}()")
        } else {
            format!("{text}.{name}(...)")
        };
        self.emit(
            ErrorId::NoSuchField,
            span,
            format!("type `date` has no fields, so `.{name}` does not exist"),
            Some(format!(
                "`{name}` is a built-in function that takes the date first: call it, `{method}` or `{name}({text}{rest})`."
            )),
            None,
            Some(name.to_string()),
        );
    }
}

/// The fix of `d < "2026-01-01"` or `d >= 20260101`: a date compares only
/// with a date. A string literal that is a date is written as `date(y, m,
/// d)` in place; other text goes through `parse_date(s)`, and a number
/// through `date(year, month, day)`. `None` when no side is a date.
pub(super) fn date_comparison_fix(
    op: BinOp,
    left: &Expr,
    right: &Expr,
    l: &Type,
    r: &Type,
) -> Option<String> {
    let other = match (l.referent(), r.referent()) {
        (Type::Date, Type::Date) => return None,
        (Type::Date, other) => (other, right),
        (other, Type::Date) => (other, left),
        _ => return None,
    };
    let (ty, expr) = other;
    let literal_date = match expr {
        Expr::Str { parts, .. } => match &parts[..] {
            [StrPart::Text(text)] => Date::parse(text).ok(),
            _ => None,
        },
        _ => None,
    };
    let general = match ty {
        Type::String => "A date compares only with a date: make one from the text with `parse_date(s)`, which returns a `Result[date, string]`, or write it as `date(year, month, day)`.",
        _ => "A date compares only with a date: write the other side as `date(year, month, day)`, such as `date(2026, 1, 1)`, or read a part of the date with `year(d)`, `month(d)`, or `day(d)` and compare numbers.",
    };
    Some(match literal_date {
        Some(d) => {
            let (y, m, day) = d.ymd();
            let written = format!("date({y}, {m}, {day})");
            let (a, b) = if std::ptr::eq(expr, right) {
                (expr_text(left), written)
            } else {
                (written, expr_text(right))
            };
            format!("Write `{a} {} {b}`. {general}", op.symbol())
        }
        None => general.to_string(),
    })
}

/// The call an operator on a date stands for, as `expected_type`.
fn expected_call(op: BinOp, r: &Type) -> &'static str {
    match (op, r) {
        (BinOp::Sub, Type::Date) | (BinOp::Add, Type::Date) => "days_between(date, date)",
        (BinOp::Rem, _) => "weekday(date)",
        _ => "add_days(date, int)",
    }
}

/// `expr` negated, as an argument: `-7` for `7`, `3` for `-3`, `-n` for
/// a name, and `-(n + 1)` for anything looser than a unary minus.
fn negated(expr: &Expr) -> String {
    if let Expr::Unary {
        op: UnaryOp::Neg,
        expr: inner,
        ..
    } = expr
    {
        return expr_text(inner);
    }
    expr_text(&Expr::Unary {
        op: UnaryOp::Neg,
        expr: Box::new(expr.clone()),
        span: expr.span(),
    })
}
