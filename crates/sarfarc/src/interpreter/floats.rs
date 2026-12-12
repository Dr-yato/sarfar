//! `float` at run time (v0.26). Every float is finite: an operation whose
//! result would be infinite stops the program with `SFR-E0020`, dividing by
//! zero is `SFR-E0019`, and a result with no meaning (`sqrt(-1.0)`) is
//! `SFR-E0047`. So `==` and `<` on floats always mean what they say, and no
//! NaN ever reaches a program.

use super::value::Value;
use super::{Rt, Vm};
use crate::ast::*;
use crate::diagnostics::{Diagnostic, ErrorId};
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

    /// The float built-ins, with their arguments on the stack.
    pub(super) fn float_builtin(&mut self, which: Builtin, span: Span) -> Rt<Value> {
        let value = match which {
            Builtin::ToFloat => {
                let n = self.pop_int(span)?;
                // Every `int` converts; one beyond 2^53 to the nearest float.
                Value::Float(n as f64)
            }
            Builtin::ToInt => {
                let x = self.pop_float(span)?.trunc();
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
            Builtin::Floor => Value::Float(self.pop_float(span)?.floor()),
            Builtin::Ceil => Value::Float(self.pop_float(span)?.ceil()),
            Builtin::Round => Value::Float(self.pop_float(span)?.round()),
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
                    Ok(x) => self.variant("Result.Ok", vec![Value::Float(x)], span)?,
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
                Value::Str(to_fixed(x, digits as usize))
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
