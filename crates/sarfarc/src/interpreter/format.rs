//! Formatting numbers (v0.61): `to_fixed` of a `decimal`, `group_digits`,
//! `to_base`, and `parse_int_base`. Interpolation keeps its core form, so
//! a template calls these instead of taking a format spec. Nothing here
//! overflows: decimals are written as text, never rescaled, and a number of
//! places or a base the function cannot use is `SFR-E0047` (`SFR-E0087`
//! when it is a literal, before the program runs).

use super::text::MAX_BUILT;
use super::value::Value;
use super::{Rt, Vm};
use crate::ast::*;
use crate::decimal::Dec;
use crate::diagnostics::ErrorId;
use crate::span::Span;
use crate::types::{a_number_of, MAX_BASE, MAX_DECIMAL_PLACES, MIN_BASE};

impl Vm<'_> {
    /// Whether the value below the top of the stack is a decimal: the
    /// first of two arguments.
    pub(super) fn second_from_top_is_decimal(&self) -> bool {
        let len = self.stack.len();
        len >= 2 && matches!(self.stack[len - 2], Value::Decimal(_))
    }

    pub(super) fn format_builtin(&mut self, which: Builtin, argc: usize, span: Span) -> Rt<Value> {
        let value = match which {
            // `to_fixed(d, places, r)` names its rounding (v0.71).
            Builtin::ToFixed => {
                let rounding = if argc == 3 {
                    Some(self.pop_rounding(span)?)
                } else {
                    None
                };
                let places = self.pop_int(span)?;
                let d = self.pop_decimal(span)?;
                self.in_range(places, "to_fixed", "places", 0, MAX_DECIMAL_PLACES, span)?;
                let given = d;
                let d = match rounding {
                    // Fewer places than `d` has: dividing the coefficient
                    // down cannot overflow; more are padded as text.
                    Some(rounding) if (places as u32) < d.scale => d
                        .round_to_with(places as u32, rounding)
                        .map_err(|e| self.decimal_error(e, "to_fixed", false, span))?,
                    _ => d,
                };
                let text = decimal_fixed(d, places as u32);
                if self.audited() {
                    // Without a rule `to_fixed` rounds half away from zero.
                    let rule = rounding.unwrap_or(crate::decimal::Rounding::HalfUp);
                    let shown = crate::decimal::Dec::parse(&text).unwrap_or(d);
                    self.decimal_rounded(
                        span,
                        "to_fixed",
                        rule,
                        rounding.is_some(),
                        || super::record::exact(given),
                        shown,
                    )?;
                }
                Value::Str(text)
            }
            Builtin::GroupDigits => {
                let sep = self.pop_str(span)?;
                let (prefix, number) = match self.pop(span)? {
                    Value::Int(n) => (String::new(), n.to_string()),
                    Value::Decimal(d) => (String::new(), d.to_text()),
                    // `USD 1,234.50`: the code and the currency's places
                    // stay as `echo` writes them.
                    Value::Money(m) => (format!("{} ", m.code()), m.amount().to_text()),
                    _ => return Err(self.internal(span, "group_digits of a non-number")),
                };
                let whole = number
                    .trim_start_matches('-')
                    .split('.')
                    .next()
                    .unwrap_or_default()
                    .len();
                let size = (prefix.chars().count() + number.len())
                    .saturating_add(whole.saturating_sub(1) / 3 * sep.chars().count());
                if size > MAX_BUILT {
                    return Err(self.diag(
                        ErrorId::InvalidArgument,
                        span,
                        format!(
                            "`group_digits` would build {size} characters; the limit is {MAX_BUILT}"
                        ),
                        Some("Use a shorter separator.".into()),
                    ));
                }
                Value::Str(prefix + &group(&number, &sep))
            }
            Builtin::ToBase => {
                let base = self.pop_int(span)?;
                let n = self.pop_int(span)?;
                self.in_range(base, "to_base", "base", MIN_BASE, MAX_BASE, span)?;
                Value::Str(to_base(n, base as u32))
            }
            Builtin::ParseIntBase => {
                let base = self.pop_int(span)?;
                let text = self.pop_str(span)?;
                self.in_range(base, "parse_int_base", "base", MIN_BASE, MAX_BASE, span)?;
                match parse_int_base(&text, base as u32) {
                    Ok(n) => self.variant("Result.Ok", vec![Value::Int(n)], span)?,
                    Err(why) => self.variant("Result.Err", vec![Value::Str(why)], span)?,
                }
            }
            _ => return Err(self.internal(span, "not a formatting built-in")),
        };
        Ok(value)
    }

    /// `SFR-E0047` unless `value` is in `low..=high`; the run-time twin of
    /// the checker's `SFR-E0087`.
    fn in_range(
        &self,
        value: i64,
        name: &str,
        what: &str,
        low: i64,
        high: i64,
        span: Span,
    ) -> Rt<()> {
        if (low..=high).contains(&value) {
            return Ok(());
        }
        Err(self.diag(
            ErrorId::InvalidArgument,
            span,
            format!("`{name}` takes {what} from {low} to {high}, found {value}"),
            Some(format!("Pass {}.", a_number_of(what, low, high))),
        ))
    }
}

/// `d` with exactly `places` places, rounded half away from zero as
/// `round_to` rounds. Places are added as text, so a large `d` never
/// overflows the way padding its coefficient could.
fn decimal_fixed(d: Dec, places: u32) -> String {
    if places < d.scale {
        // Dividing the coefficient down cannot overflow.
        if let Ok(rounded) = d.round_to(places) {
            return rounded.to_text();
        }
    }
    let mut text = d.to_text();
    if places > d.scale {
        if d.scale == 0 {
            text.push('.');
        }
        text.extend(std::iter::repeat_n('0', (places - d.scale) as usize));
    }
    text
}

/// `number`, as `echo` writes an `int` or a `decimal`, with `sep` between
/// each three digits of its whole part, counted from the right.
fn group(number: &str, sep: &str) -> String {
    let (sign, rest) = match number.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", number),
    };
    let (whole, fraction) = match rest.find('.') {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    let mut out = String::from(sign);
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push_str(sep);
        }
        out.push(digit);
    }
    out.push_str(fraction);
    out
}

/// `n` in `base` (2 to 36), with lower-case letters and a leading `-` when
/// negative. The smallest `int` has no positive twin, so the magnitude is
/// unsigned.
fn to_base(n: i64, base: u32) -> String {
    let mut magnitude = n.unsigned_abs();
    let mut digits = Vec::new();
    loop {
        let digit = (magnitude % u64::from(base)) as u32;
        digits.push(char::from_digit(digit, base).unwrap_or('?'));
        magnitude /= u64::from(base);
        if magnitude == 0 {
            break;
        }
    }
    if n < 0 {
        digits.push('-');
    }
    digits.iter().rev().collect()
}

/// What `to_base` writes: an optional `-`, then at least one ASCII digit or
/// letter (either case) of `base`, and nothing else, like `parse_int`.
fn parse_int_base(text: &str, base: u32) -> Result<i64, String> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(base)) {
        return Err(format!("`{text}` is not an integer in base {base}"));
    }
    i64::from_str_radix(text, base).map_err(|_| format!("`{text}` does not fit in an int"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_counts_from_the_right() {
        assert_eq!(group("1", ","), "1");
        assert_eq!(group("1234", ","), "1,234");
        assert_eq!(group("-123456.78", ","), "-123,456.78");
        assert_eq!(group("12345", "--"), "12--345");
    }

    #[test]
    fn to_base_and_back() {
        for base in 2..=36 {
            for n in [0, 1, -1, 35, -36, i64::MAX, i64::MIN] {
                assert_eq!(parse_int_base(&to_base(n, base), base), Ok(n), "{n} {base}");
            }
        }
    }
}
