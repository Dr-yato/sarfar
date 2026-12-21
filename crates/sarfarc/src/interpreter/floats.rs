//! `float` at run time (v0.26). Every float is finite: an operation whose
//! result would be infinite stops the program with `SFR-E0020`, dividing by
//! zero is `SFR-E0019`, and a result with no meaning (`sqrt(-1.0)`) is
//! `SFR-E0047`. So `==` and `<` on floats always mean what they say, and no
//! NaN ever reaches a program.

use super::value::Value;
use super::{Rt, Vm};
use crate::ast::*;
use crate::diagnostics::{Diagnostic, ErrorId};
use crate::exact::Ratio;
use crate::span::Span;

/// Largest number of decimals `to_fixed` writes for a float.
const MAX_FIXED_DIGITS: i64 = crate::types::MAX_FLOAT_PLACES;

impl Vm<'_> {
    /// `+ - * / %` on two floats.
    pub(super) fn float_arith(&self, op: BinOp, left: f64, right: f64, span: Span) -> Rt<f64> {
        let value = match op {
            BinOp::Add => left + right,
            BinOp::Sub => left - right,
            BinOp::Mul => left * right,
            BinOp::Div | BinOp::Rem if right == 0.0 => {
                return Err(self.div0(span, op == BinOp::Rem));
            }
            BinOp::Div => left / right,
            BinOp::Rem => left % right,
            _ => return Err(self.internal(span, "not a float operator")),
        };
        self.finite(value, op.symbol(), span)
    }

    /// `value`, or `SFR-E0020` when it is infinite.
    pub(super) fn finite(&self, value: f64, what: &str, span: Span) -> Rt<f64> {
        if value.is_finite() {
            Ok(value)
        } else if value.is_nan() {
            Err(self.no_float_result(what, span))
        } else {
            Err(self.diag(
                ErrorId::Overflow,
                span,
                format!("float overflow evaluating `{what}`: the result is too large for a `float`"),
                Some("A `float` holds finite values up to about `1.7976931348623157e308`. Scale the numbers down, or split the computation.".into()),
            ))
        }
    }

    fn no_float_result(&self, what: &str, span: Span) -> Box<Diagnostic> {
        self.diag(
            ErrorId::InvalidArgument,
            span,
            format!("`{what}` has no `float` result for these arguments"),
            Some("Check the argument first: `sqrt` needs a value of zero or more, and `pow` of a negative base needs a whole exponent.".into()),
        )
    }

    /// `given` became `result`, both floats: a record if they differ.
    fn lossy_floats(
        &mut self,
        span: Span,
        builtin: &'static str,
        rule: &'static str,
        given: f64,
        result: f64,
    ) -> Rt<()> {
        match Ratio::from_f64(given) {
            Some(exact) => self.lossy_float(span, builtin, rule, exact, result),
            None => Ok(()),
        }
    }

    /// `exact` became the float `result`.
    pub(super) fn lossy_float(
        &mut self,
        span: Span,
        builtin: &'static str,
        rule: &'static str,
        exact: Ratio,
        result: f64,
    ) -> Rt<()> {
        let Some(value) = Ratio::from_f64(result) else {
            return Ok(());
        };
        self.record_lossy(span, builtin, rule, exact, value, format!("{result:?}"))
    }

    /// `parse_float(text)` read `x`. The text's own value is worked out
    /// exactly when it is short; a longer one is recorded unmeasured.
    fn lossy_text(&mut self, span: Span, text: &str, x: f64) -> Rt<()> {
        if text.len() <= 1024 {
            self.pre_charge(exact_cost(text_bits(text) + float_bits(x)))?;
        }
        let exact = if text.len() > 1024 {
            None
        } else {
            float_text_value(text)
        };
        let Some(exact) = exact else {
            return self.record_event(
                span,
                crate::audit::Event::Unmeasured {
                    builtin: "parse_float",
                    rule: "NearestFloat",
                    input: text.to_string(),
                    shown: format!("{x:?}"),
                },
            );
        };
        self.lossy_float(span, "parse_float", "NearestFloat", exact, x)
    }

    /// A float written as a text the program can go on with (v0.79,
    /// second review): `"{x}"` or `to_string(x)`. The text is the shortest
    /// that reads back as the same float, which is not the float's exact
    /// binary value unless it is a whole number or a fraction of a power
    /// of two: when they differ, a record gives both. Only a float itself
    /// is recorded, not one inside a list or a struct.
    pub(super) fn float_text(
        &mut self,
        value: &Value,
        builtin: &'static str,
        text: &str,
        span: Span,
    ) -> Rt<()> {
        let Value::Float(x) = value else {
            return Ok(());
        };
        if !self.audited() {
            return Ok(());
        }
        self.pre_charge(exact_cost(float_bits(*x) + text_bits(text)))?;
        let (Some(exact), Some(shown)) = (Ratio::from_f64(*x), float_text_value(text)) else {
            return Ok(());
        };
        self.record_lossy(
            span,
            builtin,
            "ShortestText",
            exact,
            shown,
            text.to_string(),
        )
    }

    /// The float built-ins, with their arguments on the stack.
    pub(super) fn float_builtin(&mut self, which: Builtin, span: Span) -> Rt<Value> {
        let value = match which {
            Builtin::ToFloat => {
                let n = self.pop_int(span)?;
                // Every `int` converts; one beyond 2^53 to the nearest float.
                let x = n as f64;
                if self.audited() {
                    self.lossy_float(
                        span,
                        "to_float",
                        "NearestFloat",
                        Ratio::from_int(i128::from(n)),
                        x,
                    )?;
                }
                Value::Float(x)
            }
            Builtin::ToInt => {
                let given = self.pop_float(span)?;
                let x = given.trunc();
                if self.audited() {
                    self.lossy_floats(span, "to_int", "Down", given, x)?;
                }
                // `i64::MAX as f64` rounds up to 2^63, which does not fit.
                if x >= -(2f64.powi(63)) && x < 2f64.powi(63) {
                    Value::Int(x as i64)
                } else {
                    return Err(self.diag(
                        ErrorId::Overflow,
                        span,
                        format!("`to_int({x:?})` does not fit in an `int`"),
                        Some("An `int` holds whole numbers from -9223372036854775808 to 9223372036854775807. Check the value before converting.".into()),
                    ));
                }
            }
            Builtin::Floor | Builtin::Ceil | Builtin::Round => {
                let x = self.pop_float(span)?;
                let (result, rule) = match which {
                    Builtin::Floor => (x.floor(), "Floor"),
                    Builtin::Ceil => (x.ceil(), "Ceiling"),
                    // Half away from zero.
                    _ => (x.round(), "HalfUp"),
                };
                if self.audited() {
                    self.lossy_floats(span, which.name(), rule, x, result)?;
                }
                Value::Float(result)
            }
            Builtin::Sqrt => {
                let x = self.pop_float(span)?;
                if x < 0.0 {
                    return Err(self.diag(
                        ErrorId::InvalidArgument,
                        span,
                        format!("`sqrt` needs a value of zero or more, found {x:?}"),
                        Some("Check the sign first, or take `sqrt(abs(x))` if that is what you mean.".into()),
                    ));
                }
                Value::Float(x.sqrt())
            }
            Builtin::ParseFloat => {
                let text = self.pop_str(span)?;
                match parse_float_literal(&text) {
                    Ok(x) => {
                        if self.audited() {
                            self.lossy_text(span, &text, x)?;
                        }
                        self.variant("Result.Ok", vec![Value::Float(x)], span)?
                    }
                    Err(why) => self.variant("Result.Err", vec![Value::Str(why)], span)?,
                }
            }
            Builtin::ToFixed => {
                let digits = self.pop_int(span)?;
                let x = self.pop_float(span)?;
                if !(0..=MAX_FIXED_DIGITS).contains(&digits) {
                    return Err(self.diag(
                        ErrorId::InvalidArgument,
                        span,
                        format!(
                            "`to_fixed` writes 0 to {MAX_FIXED_DIGITS} decimals, found {digits}"
                        ),
                        Some(format!(
                            "Pass a number of decimals from 0 to {MAX_FIXED_DIGITS}."
                        )),
                    ));
                }
                let text = to_fixed(x, digits as usize);
                if self.audited() {
                    if let (Some(exact), Some(result)) = (Ratio::from_f64(x), Ratio::parse(&text)) {
                        self.record_lossy(span, "to_fixed", "HalfUp", exact, result, text.clone())?;
                    }
                }
                Value::Str(text)
            }
            _ => return Err(self.internal(span, "not a float built-in")),
        };
        Ok(value)
    }

    /// `abs`, `min`, `max`, and `pow` on two floats (v0.26).
    pub(super) fn float_numeric(&mut self, which: Builtin, span: Span) -> Rt<Value> {
        if which == Builtin::Abs {
            return Ok(Value::Float(self.pop_float(span)?.abs()));
        }
        let b = self.pop_float(span)?;
        let a = self.pop_float(span)?;
        let value = match which {
            Builtin::Min => a.min(b),
            Builtin::Max => a.max(b),
            Builtin::Pow => self.finite(a.powf(b), "pow", span)?,
            _ => return Err(self.internal(span, "not a numeric built-in")),
        };
        Ok(Value::Float(value))
    }

    pub(super) fn pop_float(&mut self, span: Span) -> Rt<f64> {
        match self.pop(span)? {
            Value::Float(x) => Ok(x),
            _ => Err(self.internal(span, "expected a float value")),
        }
    }
}

/// `x` rounded half away from zero to `digits` decimals, written with
/// exactly that many.
fn to_fixed(x: f64, digits: usize) -> String {
    let scale = 10f64.powi(digits as i32);
    let scaled = (x * scale).round();
    // At this magnitude `x` has no fraction left to round.
    // Adding `0.0` turns `-0.0` into `0.0`, so a negative value that rounds
    // to zero is written `0.00`, as a decimal's is (v0.61).
    let rounded = if scaled.is_finite() {
        scaled / scale + 0.0
    } else {
        x
    };
    format!("{rounded:.digits$}")
}

/// The exact value a float text spells: digits, a fraction, an exponent.
fn float_text_value(text: &str) -> Option<Ratio> {
    let (mantissa, exponent) = match text.find(['e', 'E']) {
        Some(at) => (&text[..at], text[at + 1..].parse::<i64>().ok()?),
        None => (text, 0),
    };
    let base = Ratio::parse(mantissa)?;
    if exponent.unsigned_abs() > 2000 {
        return None;
    }
    Some(base.times_power_of_ten(exponent))
}

/// About how many bits the exact value of a float text has (v0.79):
/// three and a third per digit and per place its exponent moves.
fn text_bits(text: &str) -> u64 {
    let exponent = text
        .find(['e', 'E'])
        .and_then(|at| text[at + 1..].parse::<i64>().ok())
        .map_or(0, i64::unsigned_abs)
        .min(4000);
    (text.len() as u64 + exponent) * 10 / 3
}

/// About how many bits the exact value of `x` has: its 53 and how far
/// its exponent is from that of a whole number.
fn float_bits(x: f64) -> u64 {
    let exponent = ((x.to_bits() >> 52) & 0x7ff) as i64;
    53 + (exponent.max(1) - 1075).unsigned_abs()
}

/// The steps exact arithmetic on values of `bits` bits is charged in an
/// audited run (v0.79, second review): none for the sizes most values
/// have, then growing with the square of the size, as the work does. A
/// float near the smallest one has an exact value of over a thousand
/// digits, and a record of it cost 190 µs before.
pub(super) fn exact_cost(bits: u64) -> u64 {
    let over = bits.saturating_sub(256);
    over.saturating_mul(over) / 512
}

/// What a `float` literal spells, with an optional leading `-`: digits,
/// then `.digits` and an exponent, either optional. The value must be
/// finite. Rust's own parser would also take `+`, `inf`, `nan`, and `.5`.
fn parse_float_literal(text: &str) -> Result<f64, String> {
    let body = text.strip_prefix('-').unwrap_or(text);
    let bytes = body.as_bytes();
    let mut i = 0;
    let digits = |i: &mut usize| {
        let start = *i;
        while *i < bytes.len() && bytes[*i].is_ascii_digit() {
            *i += 1;
        }
        *i > start
    };
    let mut ok = digits(&mut i);
    if ok && i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        ok = digits(&mut i);
    }
    if ok && i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        i += 1;
        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        ok = digits(&mut i);
    }
    if !ok || i != bytes.len() {
        return Err(format!("`{text}` is not a number"));
    }
    match text.parse::<f64>() {
        Ok(x) if x.is_finite() => Ok(x),
        _ => Err(format!("`{text}` is too large for a float")),
    }
}
