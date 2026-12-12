//! `money` at run time (v0.46), on top of [`crate::money::Money`]. Two
//! currencies meeting is `SFR-E0070`; an unknown currency or an amount finer
//! than its minor unit is `SFR-E0071`; bad ratios, part counts, and rates are
//! `SFR-E0047`; a result that does not fit is `SFR-E0020`, as for `decimal`.

use super::value::Value;
use super::{Rt, Vm};
use crate::ast::*;
use crate::decimal::Dec;
use crate::diagnostics::{Diagnostic, ErrorId};
use crate::money::{find_currency, Money, MoneyError};
use crate::span::Span;

impl Vm<'_> {
    /// `error` as the diagnostic for the operation `what`, such as `+`,
    /// `sort`, or `money`.
    pub(super) fn money_error(&self, error: MoneyError, what: &str, span: Span) -> Box<Diagnostic> {
        match error {
            MoneyError::Mismatch(a, b) => self.diag(
                ErrorId::CurrencyMismatch,
                span,
                format!("`{what}` needs money in one currency, found `{a}` and `{b}`"),
                Some(format!("SARFAR never converts on its own. Convert one side first with a rate you supply, for example `convert(m, \"{a}\", rate)`, or keep the currencies apart.")),
            ),
            MoneyError::UnknownCurrency(ref code) => {
                let upper = code.to_ascii_uppercase();
                let fix = if *code != upper && find_currency(&upper).is_some() {
                    format!("Currency codes are upper case: write `{upper}`.")
                } else {
                    "Use a code from the currency table in docs/grammar.md, such as `USD`, `EUR`, or `JPY`. Check a code that comes from input with `parse_money` first, which returns a `Result`.".to_string()
                };
                self.diag(ErrorId::InvalidMoney, span, error.message(), Some(fix))
            }
            MoneyError::TooManyPlaces { code, places, .. } => self.diag(
                ErrorId::InvalidMoney,
                span,
                error.message(),
                Some(format!("Money never rounds on its own. Round the amount first, for example `money(round_to(x, {places}), \"{code}\")`, or multiply money by a `decimal`, which rounds half to even.")),
            ),
            MoneyError::Overflow => self.diag(
                ErrorId::Overflow,
                span,
                format!("money overflow evaluating `{what}`: the result does not fit"),
                Some("An amount holds about 38 digits in minor units. Use smaller amounts.".into()),
            ),
            MoneyError::Invalid(why) => self.diag(
                ErrorId::InvalidArgument,
                span,
                why,
                Some(match what {
                    "split" => "Pass a number of parts from 1 to 1000000.".to_string(),
                    "convert" => "Pass the rate as a `decimal` above zero: how many units of the target currency one unit buys.".to_string(),
                    _ => "Pass at least one ratio, none negative and not all zero, for example `[1, 1, 1]` or `[70, 30]`.".to_string(),
                }),
            ),
        }
    }

    /// `+` and `-` on two money values, and `*` of money and an `int` or a
    /// `decimal`, either way round.
    pub(super) fn money_arith(
        &self,
        op: BinOp,
        left: Value,
        right: Value,
        span: Span,
    ) -> Rt<Value> {
        let result = match (op, left, right) {
            (BinOp::Add, Value::Money(a), Value::Money(b)) => a.checked_add(b),
            (BinOp::Sub, Value::Money(a), Value::Money(b)) => a.checked_sub(b),
            (BinOp::Mul, Value::Money(m), Value::Int(n))
            | (BinOp::Mul, Value::Int(n), Value::Money(m)) => m.times_int(n),
            (BinOp::Mul, Value::Money(m), Value::Decimal(d))
            | (BinOp::Mul, Value::Decimal(d), Value::Money(m)) => m.times(d),
            _ => return Err(self.internal(span, "money with a value it does not combine with")),
        };
        result
            .map(Value::Money)
            .map_err(|e| self.money_error(e, op.symbol(), span))
    }

    /// `money`, `parse_money`, `amount`, `currency`, `allocate`, `convert`,
    /// and `split` of money.
    pub(super) fn money_builtin(&mut self, which: Builtin, span: Span) -> Rt<Value> {
        let what = which.name();
        let value = match which {
            Builtin::Money => {
                let code = self.pop_str(span)?;
                let amount = self.pop_decimal(span)?;
                let m = Money::new(amount, &code).map_err(|e| self.money_error(e, what, span))?;
                Value::Money(m)
            }
            Builtin::ParseMoney => {
                let text = self.pop_str(span)?;
                match Money::parse(&text) {
                    Ok(m) => self.variant("Result.Ok", vec![Value::Money(m)], span)?,
                    Err(why) => self.variant("Result.Err", vec![Value::Str(why)], span)?,
                }
            }
            Builtin::Amount => Value::Decimal(self.pop_money(span)?.amount()),
            Builtin::Currency => Value::Str(self.pop_money(span)?.code().to_string()),
            Builtin::Allocate => {
                let Value::Array(items) = self.pop(span)? else {
                    return Err(self.internal(span, "allocate without an array of ratios"));
                };
                let mut ratios = Vec::with_capacity(items.len());
                for item in &items {
                    match item {
                        Value::Int(n) => ratios.push(*n),
                        _ => return Err(self.internal(span, "a ratio that is not an int")),
                    }
                }
                let m = self.pop_money(span)?;
                let parts = m
                    .allocate(&ratios)
                    .map_err(|e| self.money_error(e, what, span))?;
                Value::Array(parts.into_iter().map(Value::Money).collect())
            }
            Builtin::Split => {
                let n = self.pop_int(span)?;
                let m = self.pop_money(span)?;
                let parts = m.split(n).map_err(|e| self.money_error(e, what, span))?;
                Value::Array(parts.into_iter().map(Value::Money).collect())
            }
            Builtin::Convert => {
                let rate: Dec = self.pop_decimal(span)?;
                let to = self.pop_str(span)?;
                let m = self.pop_money(span)?;
                let converted = m
                    .convert(&to, rate)
                    .map_err(|e| self.money_error(e, what, span))?;
                Value::Money(converted)
            }
            _ => return Err(self.internal(span, "not a money built-in")),
        };
        Ok(value)
    }

    /// `abs`, `min`, and `max` on money; `min` and `max` need one currency.
    pub(super) fn money_numeric(&mut self, which: Builtin, span: Span) -> Rt<Value> {
        let what = which.name();
        if which == Builtin::Abs {
            let m = self.pop_money(span)?;
            let abs = m.abs().map_err(|e| self.money_error(e, what, span))?;
            return Ok(Value::Money(abs));
        }
        let b = self.pop_money(span)?;
        let a = self.pop_money(span)?;
        let a_first = a
            .compare(b)
            .map_err(|e| self.money_error(e, what, span))?
            .is_le();
        let value = match which {
            Builtin::Min if a_first => a,
            Builtin::Min => b,
            Builtin::Max if a_first => b,
            Builtin::Max => a,
            _ => return Err(self.internal(span, "not a numeric built-in")),
        };
        Ok(Value::Money(value))
    }

    pub(super) fn pop_money(&mut self, span: Span) -> Rt<Money> {
        match self.pop(span)? {
            Value::Money(m) => Ok(m),
            _ => Err(self.internal(span, "expected a money value")),
        }
    }
}
