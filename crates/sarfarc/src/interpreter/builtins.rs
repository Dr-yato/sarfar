//! Running the built-in functions (see `crate::builtins`).

use super::value::{Fields, Value};
use super::{Rt, Vm};
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

/// The variants the built-ins return, whose shapes are found once for a
/// program (v0.83).
pub(super) const PRELUDE_VARIANTS: [&str; 4] =
    ["Option.Some", "Option.None", "Result.Ok", "Result.Err"];

impl Vm<'_> {
    pub(super) fn builtin(&mut self, which: Builtin, argc: usize, span: Span) -> Rt<()> {
        // `len` and `contains` of a range, `step`, and `to_array` (v0.58).
        let on_range = match which {
            Builtin::Step | Builtin::ToArray => true,
            Builtin::Len => matches!(self.stack.last(), Some(Value::Range(_))),
            Builtin::Contains => {
                let len = self.stack.len();
                len >= 2 && matches!(self.stack[len - 2], Value::Range(_))
            }
            _ => false,
        };
        if on_range {
            let value = self.range_builtin(which, span)?;
            self.stack.push(value);
            return Ok(());
        }
        match which {
            Builtin::Len => {
                let len = match self.pop(span)? {
                    Value::Array(items) => items.len(),
                    Value::Str(text) => text.chars().count(),
                    _ => {
                        return Err(
                            self.internal(span, "len of a value that is not an array or string")
                        )
                    }
                };
                let len = i64::try_from(len).map_err(|_| self.overflow(span, "len"))?;
                self.stack.push(Value::Int(len));
            }
            Builtin::Push => {
                let value = self.pop(span)?;
                let items = self.loaned_array(span)?;
                let room = items.capacity();
                items.push(value);
                let len = items.len();
                // Room the array grew by counts at once (v0.79).
                let grown = items.capacity().saturating_sub(room) as u64;
                self.budget.add(grown * super::budget::VALUE_BYTES);
                let len = i64::try_from(len).map_err(|_| self.overflow(span, "push"))?;
                self.stack.push(Value::Int(len));
            }
            Builtin::Pop => {
                // An array that is three quarters empty gives half its
                // room back (v0.79): kept room counts against the memory
                // limit, and so does not pile up.
                let items = self.loaned_array(span)?;
                let popped = items.pop();
                if items.capacity() > 64 && items.len() <= items.capacity() / 4 {
                    items.shrink_to(items.capacity() / 2);
                }
                match popped {
                    Some(value) => self.stack.push(value),
                    None => {
                        return Err(self.diag(
                            ErrorId::EmptyPop,
                            span,
                            "cannot pop from an empty array",
                            Some("Check `len(xs) > 0` before calling `pop`.".into()),
                        ))
                    }
                }
            }
            Builtin::Contains => {
                let needle = self.pop(span)?;
                let items = match (self.pop(span)?, &needle) {
                    (Value::Array(items), _) => items,
                    (Value::Str(text), Value::Str(part)) => {
                        self.stack.push(Value::Bool(text.contains(part.as_str())));
                        return Ok(());
                    }
                    _ => return Err(self.internal(span, "contains on a non-array")),
                };
                let mut found = false;
                for item in &items {
                    if self.equal(item, &needle, "contains", span)? {
                        found = true;
                        break;
                    }
                }
                self.stack.push(Value::Bool(found));
            }
            Builtin::Slice => {
                let end = self.pop_int(span)?;
                let start = self.pop_int(span)?;
                let value = self.pop(span)?;
                let len = match &value {
                    Value::Array(items) => items.len(),
                    Value::Str(text) => text.chars().count(),
                    _ => {
                        return Err(
                            self.internal(span, "slice of a value that is not an array or string")
                        )
                    }
                };
                let range = match (usize::try_from(start), usize::try_from(end)) {
                    (Ok(s), Ok(e)) if s <= e && e <= len => s..e,
                    _ => {
                        return Err(self.diag(
                            ErrorId::IndexOob,
                            span,
                            format!("slice {start}..{end} is out of bounds for length {len}"),
                            Some("Use 0 <= start <= end <= len(x).".into()),
                        ))
                    }
                };
                let result = match value {
                    Value::Array(items) => Value::Array(items[range].to_vec()),
                    Value::Str(text) => {
                        Value::Str(text.chars().skip(range.start).take(range.len()).collect())
                    }
                    _ => unreachable!("checked above"),
                };
                self.stack.push(result);
            }
            Builtin::Sort | Builtin::Reverse => self.reorder(which, span)?,
            // `panic(message)` (v0.35): stop. Inside the prelude (`expect`),
            // point at the program's own call instead.
            Builtin::Panic => {
                let message = self.pop_str(span)?;
                let at = self.user_span(span);
                return Err(self.diag(
                    ErrorId::Panic,
                    at,
                    format!("stopped: {}", super::value::shorten_text(&message)),
                    Some("The program stopped itself here. Handle the case that leads here, for example with `match` or `unwrap_or`, instead of `expect` or `panic`.".into()),
                ));
            }
            set if set.is_set() => {
                let value = self.set_builtin(set, span)?;
                self.stack.push(value);
            }
            map if map.is_map() => {
                let value = self.map_builtin(map, span)?;
                self.stack.push(value);
            }
            Builtin::Args
            | Builtin::ReadLine
            | Builtin::ReadInput
            | Builtin::EntryInput
            | Builtin::EntryOutput
            | Builtin::Print
            | Builtin::ReadFile
            | Builtin::WriteFile
            | Builtin::Env
            | Builtin::EnvSecret => {
                let value = self.io_builtin(which, span)?;
                self.stack.push(value);
            }
            // The ends of a transaction (v0.86).
            Builtin::DbBegin | Builtin::DbCommit | Builtin::DbRollback => {
                let value = self.transaction(which, span)?;
                self.stack.push(value);
            }
            // What a test answers (v0.87).
            Builtin::ExpectApproved | Builtin::ExpectDenied => {
                let text = self.pop_str(span)?;
                self.expect_approval(text, which == Builtin::ExpectApproved, span)?;
            }
            Builtin::RequireApproval => {
                return Err(self.internal(span, "a request for an approval was not compiled"))
            }
            // v0.76.
            Builtin::Secret | Builtin::Reveal | Builtin::Mask | Builtin::Redact => {
                let value = self.secret_builtin(which, span)?;
                self.stack.push(value);
            }
            // v0.70: `round_to(m, places, r)` of money; its first argument
            // is three from the top.
            Builtin::RoundTo if self.first_arg_is_money(argc) => {
                let value = self.money_builtin(which, argc, span)?;
                self.stack.push(value);
            }
            // v0.30: the decimal built-ins, and `to_float` / `to_int` of a decimal.
            Builtin::ToDecimal | Builtin::RoundTo | Builtin::ParseDecimal => {
                let value = self.decimal_builtin(which, argc, span)?;
                self.stack.push(value);
            }
            // v0.71: `div(a, b, places, r)` of two decimals, and
            // `to_int(d, r)`.
            Builtin::Mul | Builtin::Div | Builtin::ToInt if argc == which.max_arity() => {
                let value = self.decimal_builtin(which, argc, span)?;
                self.stack.push(value);
            }
            Builtin::ToFloat | Builtin::ToInt
                if matches!(self.stack.last(), Some(Value::Decimal(_))) =>
            {
                let value = self.decimal_builtin(which, argc, span)?;
                self.stack.push(value);
            }
            // v0.70: `sign` of an `int`, a `decimal`, or money.
            Builtin::Sign => {
                let sign = match self.pop(span)? {
                    Value::Int(n) => n.signum(),
                    Value::Decimal(d) => d.signum(),
                    Value::Money(m) => m.signum(),
                    _ => return Err(self.internal(span, "sign of a value that is not a number")),
                };
                self.stack.push(Value::Int(sign));
            }
            // v0.74: `sum(xs)` and `sum(xs, zero)`. The compiler passes
            // the zero of an `[int]` or a `[decimal]` itself. A `[money]`
            // summed without one arrives with its own source text in the
            // zero's place: an empty one has no currency.
            Builtin::Sum => {
                let (start, written) = match self.pop(span)? {
                    Value::Str(written) => (None, written),
                    zero => (Some(zero), String::new()),
                };
                let items = match self.pop(span)? {
                    Value::Array(items) => items,
                    Value::Ref { slot, path, .. } => match self.value_at(slot, &path) {
                        Some(Value::Array(items)) => items.clone(),
                        _ => return Err(self.internal(span, "sum of a loan that is not an array")),
                    },
                    _ => return Err(self.internal(span, "sum of a value that is not an array")),
                };
                let mut items = items.into_iter();
                let Some(mut total) = start.or_else(|| items.next()) else {
                    let at = self.user_span(span);
                    return Err(self.diag(
                        ErrorId::InvalidArgument,
                        at,
                        "`sum` of an empty `[money]` has no currency to give its result",
                        Some(format!("Give the sum a zero that carries the currency: `sum({written}, money(0d, \"EUR\"))`, with the code of your currency. The two-argument form starts from that value.")),
                    ));
                };
                for item in items {
                    total = match (total, item) {
                        (Value::Money(a), Value::Money(b)) => Value::Money(
                            a.checked_add(b)
                                .map_err(|e| self.money_error(e, "sum", span))?,
                        ),
                        (a, b) => self.binary(BinOp::Add, a, b, span)?,
                    };
                }
                self.stack.push(total);
            }
            Builtin::Abs | Builtin::Min | Builtin::Max
                if matches!(self.stack.last(), Some(Value::Decimal(_))) =>
            {
                let value = self.decimal_numeric(which, span)?;
                self.stack.push(value);
            }
            // v0.46: the money built-ins, `split` of money, and `abs`,
            // `min`, and `max` of money. v0.70: `mul`, `div`, `prorate`,
            // and `ratio`; `split` of money is the call with a `Leftover`,
            // its third argument.
            Builtin::Money
            | Builtin::ParseMoney
            | Builtin::Amount
            | Builtin::Currency
            | Builtin::Allocate
            | Builtin::Convert
            | Builtin::ConvertDiv
            | Builtin::Mul
            | Builtin::Div
            | Builtin::Prorate
            | Builtin::Ratio => {
                let value = self.money_builtin(which, argc, span)?;
                self.stack.push(value);
            }
            Builtin::Split if argc == 3 => {
                let value = self.money_builtin(which, argc, span)?;
                self.stack.push(value);
            }
            Builtin::Abs | Builtin::Min | Builtin::Max
                if matches!(self.stack.last(), Some(Value::Money(_))) =>
            {
                let value = self.money_numeric(which, span)?;
                self.stack.push(value);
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
            | Builtin::DayCount => {
                let value = self.date_builtin(which, span)?;
                self.stack.push(value);
            }
            Builtin::Min | Builtin::Max if matches!(self.stack.last(), Some(Value::Date(_))) => {
                let value = self.date_min_max(which, span)?;
                self.stack.push(value);
            }
            // Formatting (v0.61); `to_fixed` of a float stays with the
            // floats.
            Builtin::GroupDigits | Builtin::ToBase | Builtin::ParseIntBase => {
                let value = self.format_builtin(which, argc, span)?;
                self.stack.push(value);
            }
            // Only a decimal takes a `Rounding` (v0.71).
            Builtin::ToFixed if argc == 3 || self.second_from_top_is_decimal() => {
                let value = self.format_builtin(which, argc, span)?;
                self.stack.push(value);
            }
            Builtin::ToFloat
            | Builtin::ToInt
            | Builtin::Floor
            | Builtin::Ceil
            | Builtin::Round
            | Builtin::Sqrt
            | Builtin::ParseFloat
            | Builtin::ToFixed => {
                let value = self.float_builtin(which, span)?;
                self.stack.push(value);
            }
            // On floats (v0.26) when the last argument is one; the checker
            // made every argument the same type.
            Builtin::Abs | Builtin::Min | Builtin::Max | Builtin::Pow
                if matches!(self.stack.last(), Some(Value::Float(_))) =>
            {
                let value = self.float_numeric(which, span)?;
                self.stack.push(value);
            }
            // More strings (v0.34).
            Builtin::Lines
            | Builtin::Words
            | Builtin::PadStart
            | Builtin::PadEnd
            | Builtin::PadCenter
            | Builtin::Repeated
            | Builtin::LastFind
            | Builtin::StripPrefix
            | Builtin::StripSuffix
            | Builtin::CharCode
            | Builtin::FromCharCode
            | Builtin::IsDigit
            | Builtin::IsAlpha
            | Builtin::IsSpace => {
                let value = self.text_builtin(which, span)?;
                self.stack.push(value);
            }
            other => {
                let value = self.text_or_number(other, span)?;
                self.stack.push(value);
            }
        }
        Ok(())
    }

    /// `span`, or, when it is inside the prelude, the call into the prelude
    /// that led there.
    pub(super) fn user_span(&self, span: Span) -> Span {
        let mut at = span;
        for frame in self.frames.iter().rev() {
            if !crate::prelude::in_prelude(at.start.line) {
                break;
            }
            match frame.call_span {
                Some(call) => at = call,
                None => break,
            }
        }
        at
    }

    /// The array a `&mut` loan on top of the stack points at.
    pub(super) fn loaned_array(&mut self, span: Span) -> Rt<&mut Vec<Value>> {
        let Value::Ref { slot, name, path } = self.pop(span)? else {
            return Err(self.internal(span, "mutating built-in without a loan"));
        };
        if !matches!(self.value_at(slot, &path), Some(Value::Array(_))) {
            return Err(self.internal(span, &format!("loan of `{name}` is not a live array")));
        }
        match self.value_at_mut(slot, &path) {
            Some(Value::Array(items)) => Ok(items),
            _ => unreachable!("checked just above"),
        }
    }

    /// `sort` and `reverse`: change the loaned array in place, push its length.
    fn reorder(&mut self, which: Builtin, span: Span) -> Rt<()> {
        // v0.76: an order of secrets would tell what they hold. The loan
        // is looked at where it lies, on top of the stack. No program is
        // known to reach this: the checker refuses `sort` of secrets, and
        // a type parameter or a `dyn` cannot be sorted at all. It stays as
        // a second line of defence, should the checker ever let one by.
        if which == Builtin::Sort {
            let secret = match self.stack.last() {
                Some(Value::Ref { slot, path, .. }) => matches!(
                    self.value_at(*slot, path),
                    Some(Value::Array(items)) if items.iter().any(super::value::holds_secret)
                ),
                _ => false,
            };
            if secret {
                return Err(self.secret_shown("`sort`", span));
            }
        }
        let mut extra = 0u64;
        let items = self.loaned_array(span)?;
        if which == Builtin::Reverse {
            items.reverse();
        } else if items.iter().all(|v| matches!(v, Value::Int(_))) {
            items.sort_by_key(|v| match v {
                Value::Int(n) => *n,
                _ => 0,
            });
        } else if items.iter().all(|v| matches!(v, Value::Float(_))) {
            // Floats are finite (v0.26), so this order is total.
            items.sort_by(|a, b| match (a, b) {
                (Value::Float(a), Value::Float(b)) => a.total_cmp(b),
                _ => std::cmp::Ordering::Equal,
            });
        } else if items.iter().all(|v| matches!(v, Value::Decimal(_))) {
            items.sort_by(|a, b| match (a, b) {
                (Value::Decimal(a), Value::Decimal(b)) => a.compare(*b),
                _ => std::cmp::Ordering::Equal,
            });
        } else if items.iter().all(|v| matches!(v, Value::Money(_))) {
            // One currency (v0.46), checked before anything moves.
            let mismatch = items.windows(2).find_map(|pair| match pair {
                [Value::Money(a), Value::Money(b)] => a.compare(*b).err(),
                _ => None,
            });
            if let Some(e) = mismatch {
                return Err(self.money_error(e, "sort", span));
            }
            items.sort_by(|a, b| match (a, b) {
                (Value::Money(a), Value::Money(b)) => {
                    a.compare(*b).unwrap_or(std::cmp::Ordering::Equal)
                }
                _ => std::cmp::Ordering::Equal,
            });
        } else if items.iter().all(|v| matches!(v, Value::Date(_))) {
            // Calendar order (v0.73).
            items.sort_by(|a, b| match (a, b) {
                (Value::Date(a), Value::Date(b)) => a.cmp(b),
                _ => std::cmp::Ordering::Equal,
            });
        } else if items.iter().all(|v| matches!(v, Value::Str(_))) {
            // Unicode scalar order, the same as `<` on strings. Each
            // comparison reads up to the shorter text: that is counted,
            // with the comparisons themselves, and charged after (v0.79).
            let mut read = 0u64;
            let mut compared = 0u64;
            items.sort_by(|a, b| match (a, b) {
                (Value::Str(a), Value::Str(b)) => {
                    compared += 1;
                    read += a.len().min(b.len()) as u64;
                    a.cmp(b)
                }
                _ => std::cmp::Ordering::Equal,
            });
            extra = compared.saturating_sub(items.len() as u64) + read / 1024;
        } else {
            return Err(self.internal(span, "sort of an array that is not [int] or [string]"));
        }
        let len = items.len();
        self.charge_steps(extra);
        // Every element moved counts as a step under a limit (v0.40),
        // charged before the work since v0.79 (`loan_weight`).
        let len = i64::try_from(len).map_err(|_| self.overflow(span, which.name()))?;
        self.stack.push(Value::Int(len));
        Ok(())
    }

    /// Built-ins that read `string` and `int` arguments and return a value.
    fn text_or_number(&mut self, which: Builtin, span: Span) -> Rt<Value> {
        let value = match which {
            Builtin::ToString => {
                let value = self.pop(span)?;
                let text = self.shown_text(&value, "to_string", false, span)?;
                self.float_text(&value, "to_string", &text, span)?;
                Value::Str(text)
            }
            Builtin::Split => {
                let sep = self.pop_str(span)?;
                let text = self.pop_str(span)?;
                self.nonempty(&sep, "split", span)?;
                strings(text.split(sep.as_str()))
            }
            Builtin::Join => {
                let sep = self.pop_str(span)?;
                let Value::Array(items) = self.pop(span)? else {
                    return Err(self.internal(span, "join of a non-array"));
                };
                let mut parts = Vec::with_capacity(items.len());
                for item in items {
                    match item {
                        Value::Str(text) => parts.push(text),
                        _ => return Err(self.internal(span, "join of a non-string element")),
                    }
                }
                Value::Str(parts.join(&sep))
            }
            Builtin::Trim => Value::Str(self.pop_str(span)?.trim().to_string()),
            Builtin::TrimStart => Value::Str(self.pop_str(span)?.trim_start().to_string()),
            Builtin::TrimEnd => Value::Str(self.pop_str(span)?.trim_end().to_string()),
            Builtin::Chars => {
                let text = self.pop_str(span)?;
                Value::Array(text.chars().map(|c| Value::Str(c.to_string())).collect())
            }
            Builtin::Upper => Value::Str(self.pop_str(span)?.to_uppercase()),
            Builtin::Lower => Value::Str(self.pop_str(span)?.to_lowercase()),
            Builtin::StartsWith | Builtin::EndsWith => {
                let part = self.pop_str(span)?;
                let text = self.pop_str(span)?;
                Value::Bool(if which == Builtin::StartsWith {
                    text.starts_with(part.as_str())
                } else {
                    text.ends_with(part.as_str())
                })
            }
            Builtin::Replace => {
                let to = self.pop_str(span)?;
                let from = self.pop_str(span)?;
                let text = self.pop_str(span)?;
                self.nonempty(&from, "replace", span)?;
                Value::Str(text.replace(from.as_str(), &to))
            }
            Builtin::Abs => {
                let n = self.pop_int(span)?;
                Value::Int(n.checked_abs().ok_or_else(|| self.overflow(span, "abs"))?)
            }
            Builtin::Min | Builtin::Max => {
                let b = self.pop_int(span)?;
                let a = self.pop_int(span)?;
                Value::Int(if which == Builtin::Min {
                    a.min(b)
                } else {
                    a.max(b)
                })
            }
            Builtin::Pow => {
                let exp = self.pop_int(span)?;
                let base = self.pop_int(span)?;
                Value::Int(self.power(base, exp, span)?)
            }
            Builtin::ParseInt => {
                let text = self.pop_str(span)?;
                match parse_int_literal(&text) {
                    Ok(n) => self.variant("Result.Ok", vec![Value::Int(n)], span)?,
                    Err(why) => self.variant("Result.Err", vec![Value::Str(why)], span)?,
                }
            }
            Builtin::Find => {
                let part = self.pop_str(span)?;
                let text = self.pop_str(span)?;
                match text.find(part.as_str()) {
                    Some(byte) => {
                        let index = text[..byte].chars().count();
                        let index =
                            i64::try_from(index).map_err(|_| self.overflow(span, "find"))?;
                        self.variant("Option.Some", vec![Value::Int(index)], span)?
                    }
                    None => self.variant("Option.None", Vec::new(), span)?,
                }
            }
            _ => return Err(self.internal(span, "built-in has no runner")),
        };
        Ok(value)
    }

    /// Checked `base ^ exp`. A negative exponent is `SFR-E0047`, and a result
    /// outside `int` is the usual overflow.
    fn power(&self, base: i64, exp: i64, span: Span) -> Rt<i64> {
        if exp < 0 {
            return Err(self.diag(
                ErrorId::InvalidArgument,
                span,
                format!("`pow` needs an exponent of zero or more, found {exp}"),
                Some(
                    "Integers have no fractions, so a negative exponent has no `int` result."
                        .into(),
                ),
            ));
        }
        let small = u32::try_from(exp).ok();
        match (small, base) {
            (Some(e), _) => base
                .checked_pow(e)
                .ok_or_else(|| self.overflow(span, "pow")),
            (None, 0 | 1) => Ok(base),
            (None, -1) => Ok(if exp % 2 == 0 { 1 } else { -1 }),
            (None, _) => Err(self.overflow(span, "pow")),
        }
    }

    fn nonempty(&self, text: &str, name: &str, span: Span) -> Rt<()> {
        if text.is_empty() {
            return Err(self.diag(
                ErrorId::InvalidArgument,
                span,
                format!("`{name}` needs a non-empty string to look for"),
                Some("To split a string into single characters, use `chars(s)`.".into()),
            ));
        }
        Ok(())
    }

    /// A value of a prelude variant, such as `Option.Some(value: 3)`.
    pub(super) fn variant(&self, key: &str, fields: Vec<Value>, span: Span) -> Rt<Value> {
        let known = PRELUDE_VARIANTS.iter().position(|name| *name == key);
        let shape = match known {
            Some(at) => self.variants[at].clone(),
            None => self.shapes.get(key).cloned(),
        };
        let shape = shape
            .ok_or_else(|| self.internal(span, &format!("prelude variant `{key}` is missing")))?;
        Ok(Value::Struct {
            shape,
            fields: Fields(fields),
        })
    }

    pub(super) fn pop_str(&mut self, span: Span) -> Rt<String> {
        match self.pop(span)? {
            Value::Str(text) => Ok(text),
            _ => Err(self.internal(span, "expected a string value")),
        }
    }
}

fn strings<'a>(parts: impl Iterator<Item = &'a str>) -> Value {
    Value::Array(parts.map(|part| Value::Str(part.to_string())).collect())
}

/// What an `int` literal spells: an optional `-`, then ASCII digits, within
/// range. Rust's own parser would also accept a leading `+`.
pub(super) fn parse_int_literal(text: &str) -> Result<i64, String> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("`{text}` is not an integer"));
    }
    text.parse::<i64>()
        .map_err(|_| format!("`{text}` does not fit in an int"))
}
