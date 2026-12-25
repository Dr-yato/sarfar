//! `decimal` at run time (v0.30), on top of [`crate::decimal::Dec`]. A
//! result that does not fit is `SFR-E0020` and a zero divisor `SFR-E0019`,
//! as for `int`.

use super::record::exact;
use super::value::Value;
use super::{Rt, Vm};
use crate::ast::*;
use crate::decimal::{Dec, DecError, Rounding, MAX_SCALE};
use crate::diagnostics::{Diagnostic, ErrorId};
use crate::exact::Ratio;
use crate::span::Span;

impl Vm<'_> {
    /// `+ - * / %` on two decimals.
    pub(super) fn decimal_arith(&self, op: BinOp, left: Dec, right: Dec, span: Span) -> Rt<Dec> {
        let result = match op {
            BinOp::Add => left.checked_add(right),
            BinOp::Sub => left.checked_sub(right),
            BinOp::Mul => left.checked_mul(right),
            BinOp::Div => left.checked_div(right),
            BinOp::Rem => left.checked_rem(right),
            _ => return Err(self.internal(span, "not a decimal operator")),
        };
        result.map_err(|e| self.decimal_error(e, op.symbol(), op == BinOp::Rem, span))
    }

    pub(super) fn decimal_error(
        &self,
        error: DecError,
        what: &str,
        rem: bool,
        span: Span,
    ) -> Box<Diagnostic> {
        match error {
            DecError::DivByZero => self.div0(span, rem),
            DecError::Overflow => self.diag(
                ErrorId::Overflow,
                span,
                format!("decimal overflow evaluating `{what}`: the result does not fit in a `decimal`"),
                Some("A `decimal` holds about 38 digits in all, with at most 18 after the point. Use smaller amounts, or round with `round_to` first.".into()),
            ),
            // Only `*` and `/` can need more places, and they go through
            // `exact_decimal_arith`, which words this with their operands.
            DecError::Inexact => self.diag(
                ErrorId::PlacesLost,
                span,
                format!("the exact result of `{what}` needs more than 18 places after the point"),
                Some("A `decimal` keeps at most 18 places, and SARFAR never drops one on its own. Round with `round_to(x, places, Rounding.HalfUp)` first.".into()),
            ),
        }
    }

    /// `*` and `/` of two decimals (v0.71), whose exact result must fit in
    /// 18 places: one that does not stops the program with `SFR-E0100`,
    /// whose fix is written with the operands as the source has them.
    pub(super) fn exact_decimal_arith(
        &self,
        op: BinOp,
        left: Dec,
        right: Dec,
        operands: &(String, String),
        span: Span,
    ) -> Rt<Dec> {
        let result = if op == BinOp::Mul {
            left.checked_mul(right)
        } else {
            left.checked_div(right)
        };
        match result {
            Err(DecError::Inexact) => {
                let (a, b) = operands;
                let (message, fix) = if op == BinOp::Mul {
                    (
                        "the exact product of `*` needs more than 18 places after the point",
                        format!("A `decimal` keeps at most 18 places, and SARFAR never drops one on its own. Say how the product rounds: `mul({a}, {b}, 18, Rounding.HalfUp)` is the exact product rounded once, to 18 places or fewer. For an amount of money times a rate, `mul(m, rate, Rounding.HalfUp)` rounds the exact product once, to the minor unit; for several products added up, round each with `mul(a, b, 18, r)` or use `prorate`."),
                    )
                } else {
                    (
                        "the exact quotient of `/` needs more than 18 places after the point",
                        format!("A `decimal` keeps at most 18 places, and SARFAR never drops one on its own. Say how the quotient rounds: `div({a}, {b}, 18, Rounding.HalfUp)`, or with fewer places."),
                    )
                };
                Err(self.diag(ErrorId::PlacesLost, span, message, Some(fix)))
            }
            other => other.map_err(|e| self.decimal_error(e, op.symbol(), false, span)),
        }
    }

    /// The decimal built-ins, and `to_float` / `to_int` of a decimal.
    pub(super) fn decimal_builtin(&mut self, which: Builtin, argc: usize, span: Span) -> Rt<Value> {
        let value = match which {
            Builtin::ToDecimal => Value::Decimal(Dec::from_int(self.pop_int(span)?)),
            Builtin::RoundTo => {
                // Two arguments round half away from zero (v0.30); a third
                // names the rounding (v0.70).
                let rounding = if argc == 3 {
                    self.pop_rounding(span)?
                } else {
                    Rounding::HalfUp
                };
                let places = self.pop_int(span)?;
                let d = self.pop_decimal(span)?;
                if !(0..=i64::from(MAX_SCALE)).contains(&places) {
                    return Err(self.diag(
                        ErrorId::InvalidArgument,
                        span,
                        format!("`round_to` keeps 0 to {MAX_SCALE} places, found {places}"),
                        Some(format!("Pass a number of places from 0 to {MAX_SCALE}.")),
                    ));
                }
                let rounded = d
                    .round_to_with(places as u32, rounding)
                    .map_err(|e| self.decimal_error(e, "round_to", false, span))?;
                self.decimal_rounded(span, "round_to", rounding, argc == 3, || exact(d), rounded)?;
                Value::Decimal(rounded)
            }
            Builtin::ParseDecimal => {
                let text = self.pop_str(span)?;
                match Dec::parse(&text) {
                    Ok(d) => self.variant("Result.Ok", vec![Value::Decimal(d)], span)?,
                    Err(why) => self.variant(
                        "Result.Err",
                        vec![Value::Str(format!("`{text}` {why}"))],
                        span,
                    )?,
                }
            }
            // `mul(a, b, places, r)` and `div(a, b, places, r)` (v0.71):
            // the exact product or quotient, rounded once.
            Builtin::Mul | Builtin::Div => {
                let rounding = self.pop_rounding(span)?;
                let places = self.pop_int(span)?;
                let b = self.pop_decimal(span)?;
                let a = self.pop_decimal(span)?;
                if !(0..=i64::from(MAX_SCALE)).contains(&places) {
                    return Err(self.diag(
                        ErrorId::InvalidArgument,
                        span,
                        format!(
                            "`{}` keeps 0 to {MAX_SCALE} places, found {places}",
                            which.name()
                        ),
                        Some(format!("Pass a number of places from 0 to {MAX_SCALE}.")),
                    ));
                }
                let result = if which == Builtin::Mul {
                    a.mul_rounded(b, places as u32, rounding)
                } else {
                    a.div_rounded(b, places as u32, rounding)
                };
                let result =
                    result.map_err(|e| self.decimal_error(e, which.name(), false, span))?;
                if self.audited() {
                    let unrounded = || {
                        if which == Builtin::Mul {
                            exact(a).mul(&exact(b))
                        } else {
                            exact(a).div(&exact(b))
                        }
                    };
                    self.decimal_rounded(span, which.name(), rounding, true, unrounded, result)?;
                }
                Value::Decimal(result)
            }
            Builtin::ToFloat => {
                let d = self.pop_decimal(span)?;
                let x = d.to_f64();
                if self.audited() {
                    self.lossy_float(span, "to_float", "NearestFloat", exact(d), x)?;
                }
                Value::Float(x)
            }
            Builtin::ToInt => {
                // `to_int(d)` drops the fraction (v0.30); `to_int(d, r)`
                // rounds it as `r` says (v0.71).
                let rounding = if argc == 2 {
                    Some(self.pop_rounding(span)?)
                } else {
                    None
                };
                let d = self.pop_decimal(span)?;
                let given = d;
                let d = match rounding {
                    Some(rounding) => d
                        .round_to_with(0, rounding)
                        .map_err(|e| self.decimal_error(e, "to_int", false, span))?,
                    None => d,
                };
                match i64::try_from(d.trunc()) {
                    Ok(n) => {
                        // `to_int(d)` drops the fraction: `Down`.
                        let rule = rounding.unwrap_or(Rounding::Down);
                        let whole = Dec::from_int(n);
                        self.decimal_rounded(
                            span,
                            "to_int",
                            rule,
                            rounding.is_some(),
                            || exact(given),
                            whole,
                        )?;
                        Value::Int(n)
                    }
                    Err(_) => {
                        return Err(self.diag(
                            ErrorId::Overflow,
                            span,
                            format!("`to_int({})` does not fit in an `int`", d.to_text()),
                            Some("An `int` holds whole numbers from -9223372036854775808 to 9223372036854775807. Check the value before converting.".into()),
                        ))
                    }
                }
            }
            _ => return Err(self.internal(span, "not a decimal built-in")),
        };
        Ok(value)
    }

    /// Record that `builtin` rounded `unrounded` to the decimal `result`
    /// (v0.79); `named` is whether the call named its rule. Without an
    /// audit log the exact value is not worked out (v0.83).
    pub(super) fn decimal_rounded(
        &mut self,
        span: Span,
        builtin: &'static str,
        rule: Rounding,
        named: bool,
        unrounded: impl FnOnce() -> Ratio,
        result: Dec,
    ) -> Rt<()> {
        if !self.audited() {
            return Ok(());
        }
        self.record_rounding(
            span,
            builtin,
            rule,
            named,
            None,
            unrounded(),
            exact(result),
            result.to_text(),
        )
    }

    /// `abs`, `min`, and `max` on decimals.
    pub(super) fn decimal_numeric(&mut self, which: Builtin, span: Span) -> Rt<Value> {
        if which == Builtin::Abs {
            let d = self.pop_decimal(span)?;
            let abs = d
                .abs()
                .map_err(|e| self.decimal_error(e, "abs", false, span))?;
            return Ok(Value::Decimal(abs));
        }
        let b = self.pop_decimal(span)?;
        let a = self.pop_decimal(span)?;
        let a_first = a.compare(b).is_le();
        let value = match which {
            Builtin::Min if a_first => a,
            Builtin::Min => b,
            Builtin::Max if a_first => b,
            Builtin::Max => a,
            _ => return Err(self.internal(span, "not a numeric built-in")),
        };
        Ok(Value::Decimal(value))
    }

    pub(super) fn pop_decimal(&mut self, span: Span) -> Rt<Dec> {
        match self.pop(span)? {
            Value::Decimal(d) => Ok(d),
            _ => Err(self.internal(span, "expected a decimal value")),
        }
    }
}
