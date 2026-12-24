//! `money` at run time (v0.46), on top of [`crate::money::Money`]. Two
//! currencies meeting is `SFR-E0070`; an unknown currency or an amount finer
//! than its minor unit is `SFR-E0071`; bad ratios, part counts, rates, and
//! places are `SFR-E0047`; a result that does not fit is `SFR-E0020`, as for
//! `decimal`; and a zero divisor is `SFR-E0019` (v0.70).

use super::record::exact;
use super::value::Value;
use super::{Rt, Vm};
use crate::ast::*;
use crate::audit::Event;
use crate::currency::{CurrencyCheck, Shape, Step};
use crate::decimal::{Dec, Rounding};
use crate::diagnostics::{Diagnostic, ErrorId};
use crate::exact::Ratio;
use crate::money::{find_currency, Leftover, Money, MoneyError};
use crate::span::Span;

/// What a walk over a checked value found: where the amount is, from
/// the value inwards, the currency wanted, and the one found.
type Wrong = (Vec<Step>, &'static str, &'static str);

/// The first part of `value` that `check` wants in a currency and that is
/// in another (v0.75). `Err` when the value is not of the type the check
/// was made for, which the type checker rules out.
fn wrong_currency_in(value: &Value, check: &CurrencyCheck) -> Result<Option<Wrong>, &'static str> {
    // Without paths first: nearly every check passes, and a path is only
    // needed for the one that does not.
    if walk_shapes(value, check, false)?.is_none() {
        return Ok(None);
    }
    walk_shapes(value, check, true)
}

/// One walk over `value` along the shapes of `check`, first part first,
/// with an explicit stack: a value is as deep as the program made it.
fn walk_shapes(
    value: &Value,
    check: &CurrencyCheck,
    paths: bool,
) -> Result<Option<Wrong>, &'static str> {
    let mut pending: Vec<(&Value, usize, Vec<Step>)> = vec![(value, check.root, Vec::new())];
    while let Some((value, shape, path)) = pending.pop() {
        let Some(shape) = check.shapes.get(shape) else {
            return Err("a currency check names a shape it does not have");
        };
        let at = |step: &dyn Fn() -> Step| {
            let mut path = if paths { path.clone() } else { Vec::new() };
            if paths {
                path.push(step());
            }
            path
        };
        match (shape, value) {
            (Shape::Any, _) => {}
            (Shape::Money(code), Value::Money(m)) => {
                if m.code() != *code {
                    return Ok(Some((path, code, m.code())));
                }
            }
            (Shape::Each(elem), Value::Array(items)) => {
                for (i, item) in items.iter().enumerate().rev() {
                    pending.push((item, *elem, at(&|| Step::Element(i))));
                }
            }
            (Shape::Each(elem), Value::Map(map)) => {
                for (key, item) in map.iter().rev() {
                    pending.push((item, *elem, at(&|| Step::Value(key.shown()))));
                }
            }
            (Shape::Fields(fields), Value::Struct { fields: values, .. }) => {
                if fields.len() != values.len() {
                    return Err("a currency check and a value disagree on the fields");
                }
                for ((name, shape), item) in fields.iter().zip(values.iter()).rev() {
                    pending.push((item, *shape, at(&|| Step::Field(name.clone()))));
                }
            }
            (
                Shape::Variants(variants),
                Value::Struct {
                    shape,
                    fields: values,
                },
            ) => {
                let Some((_, fields)) = variants.iter().find(|(name, _)| *name == shape.name)
                else {
                    return Err("a currency check does not know a variant of the value");
                };
                if fields.len() != values.len() {
                    return Err("a currency check and a value disagree on the fields");
                }
                for ((name, shape), item) in fields.iter().zip(values.iter()).rev() {
                    pending.push((item, *shape, at(&|| Step::Field(name.clone()))));
                }
            }
            _ => return Err("a currency check met a value of another type"),
        }
    }
    Ok(None)
}

impl Vm<'_> {
    /// The value on top of the stack, or what it lends, enters a place
    /// whose type names a currency (v0.75): `SFR-E0108` when a part of
    /// it is in another.
    pub(super) fn check_currency(&self, check: &CurrencyCheck, span: Span) -> Rt<()> {
        let Some(top) = self.stack.last() else {
            return Err(self.internal(span, "a currency check found no value"));
        };
        let value = match top {
            Value::Ref { slot, path, .. } => self
                .value_at(*slot, path)
                .ok_or_else(|| self.internal(span, "a loan outlived its owner"))?,
            other => other,
        };
        match wrong_currency_in(value, check) {
            Ok(None) => Ok(()),
            Ok(Some((path, wanted, found))) => {
                let (message, fix) = crate::currency::wrong_currency(check, wanted, found, &path);
                Err(self.diag(ErrorId::WrongCurrency, span, message, Some(fix)))
            }
            Err(why) => Err(self.internal(span, why)),
        }
    }

    /// The value on top of the stack is an operand or an argument that
    /// the type checker typed `money[code]`, or with `each` an array of
    /// them (v0.75). The type checker guarantees the currency, and this
    /// looks at the amount all the same: if it is in another one, the
    /// checker was wrong, and the program stops before anything is
    /// computed from the amount. A value that is not money is left to the
    /// operation itself.
    pub(super) fn assert_currency(&self, code: &'static str, each: bool, span: Span) -> Rt<()> {
        let Some(top) = self.stack.last() else {
            return Ok(());
        };
        let value = match top {
            Value::Ref { slot, path, .. } => match self.value_at(*slot, path) {
                Some(value) => value,
                None => return Ok(()),
            },
            other => other,
        };
        let found = match value {
            Value::Money(m) if !each && m.code() != code => Some(m.code()),
            Value::Array(items) if each => items.iter().find_map(|item| match item {
                Value::Money(m) if m.code() != code => Some(m.code()),
                _ => None,
            }),
            _ => None,
        };
        match found {
            None => Ok(()),
            Some(found) => Err(self.internal(
                span,
                &format!("an amount typed `money[{code}]` is in `{found}`, so it was not used"),
            )),
        }
    }

    /// `error` as the diagnostic for the operation `what`, such as `+`,
    /// `sort`, or `money`.
    pub(super) fn money_error(&self, error: MoneyError, what: &str, span: Span) -> Box<Diagnostic> {
        match error {
            MoneyError::Mismatch(a, b) => self.diag(
                ErrorId::CurrencyMismatch,
                span,
                format!("`{what}` needs money in one currency, found `{a}` and `{b}`"),
                Some(format!("SARFAR never converts on its own. Convert one side first with a rate you supply, for example `convert(m, \"{a}\", rate, Rounding.HalfUp)`, or keep the currencies apart.")),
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
            MoneyError::TooManyPlaces { code, .. } => self.diag(
                ErrorId::InvalidMoney,
                span,
                error.message(),
                Some(format!("Money never rounds on its own. Say how to round the amount with a third argument, for example `money(x, \"{code}\", Rounding.HalfUp)`, which rounds `x` to the minor unit of `{code}`, a tie away from zero.")),
            ),
            MoneyError::Overflow => self.diag(
                ErrorId::Overflow,
                span,
                format!("money overflow evaluating `{what}`: the result does not fit"),
                Some("An amount holds about 38 digits in minor units, and so does the exact product that `mul`, `div`, `prorate`, and `convert` round. Use smaller amounts.".into()),
            ),
            MoneyError::DivByZero => self.div0(span, false),
            MoneyError::Invalid(why) => self.diag(
                ErrorId::InvalidArgument,
                span,
                why,
                Some(match what {
                    "split" => "Pass a number of parts from 1 to 1000000.".to_string(),
                    "convert" => "Pass the rate as a `decimal` above zero: how many units of the target currency one unit buys.".to_string(),
                    "convert_div" => "Pass the rate as a `decimal` above zero: how many units of this amount's currency one unit of the target currency costs.".to_string(),
                    "round_to" => "Pass a number of places from 0 to the currency's own: 0 rounds to whole units. Money has no finer part than its minor unit.".to_string(),
                    "ratio" => "Pass a number of places from 0 to 18.".to_string(),
                    _ => "Pass at least one ratio, none negative and not all zero, for example `[1, 1, 1]` or `[70, 30]`.".to_string(),
                }),
            ),
        }
    }

    /// `+` and `-` on two money values, and `*` of money and an `int`,
    /// either way round. Money times a `decimal` is `mul` since v0.70.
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
            _ => return Err(self.internal(span, "money with a value it does not combine with")),
        };
        result
            .map(Value::Money)
            .map_err(|e| self.money_error(e, op.symbol(), span))
    }

    /// `money`, `parse_money`, `amount`, `currency`, `allocate`, `convert`,
    /// `split` of money, and since v0.70 `mul`, `div`, `prorate`, `ratio`,
    /// `convert_div`, and `round_to` of money. `argc` tells `money(d, code)` from
    /// `money(d, code, r)`.
    pub(super) fn money_builtin(&mut self, which: Builtin, argc: usize, span: Span) -> Rt<Value> {
        let what = which.name();
        let value = match which {
            Builtin::Money => {
                let rounding = if argc == 3 {
                    Some(self.pop_rounding(span)?)
                } else {
                    None
                };
                let code = self.pop_str(span)?;
                let amount = self.pop_decimal(span)?;
                let m = match rounding {
                    Some(rounding) => Money::rounded(amount, &code, rounding),
                    None => Money::new(amount, &code),
                };
                let m = m.map_err(|e| self.money_error(e, what, span))?;
                if let Some(rounding) = rounding {
                    self.money_rounded(span, what, rounding, || exact(amount), m)?;
                }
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
                    return Err(self.internal(span, "allocate without an array of weights"));
                };
                let m = self.pop_money(span)?;
                // The checker made the weights one type: `[int]`,
                // `[decimal]`, or `[money]` (v0.70).
                let parts = match items.first() {
                    Some(Value::Decimal(_)) => {
                        let mut weights = Vec::with_capacity(items.len());
                        for item in &items {
                            match item {
                                Value::Decimal(d) => weights.push(*d),
                                _ => {
                                    return Err(
                                        self.internal(span, "a weight that is not a decimal")
                                    )
                                }
                            }
                        }
                        m.allocate_decimals(&weights)
                    }
                    Some(Value::Money(_)) => {
                        let mut weights = Vec::with_capacity(items.len());
                        for item in &items {
                            match item {
                                Value::Money(w) => weights.push(*w),
                                _ => return Err(self.internal(span, "a weight that is not money")),
                            }
                        }
                        m.allocate_money(&weights)
                    }
                    _ => {
                        let mut ratios = Vec::with_capacity(items.len());
                        for item in &items {
                            match item {
                                Value::Int(n) => ratios.push(*n),
                                _ => return Err(self.internal(span, "a ratio that is not an int")),
                            }
                        }
                        m.allocate(&ratios)
                    }
                };
                let parts = parts.map_err(|e| self.money_error(e, what, span))?;
                if self.audited() {
                    let weights = items
                        .iter()
                        .map(|item| match item {
                            Value::Int(n) => n.to_string(),
                            Value::Decimal(d) => d.to_text(),
                            Value::Money(w) => w.amount().to_text(),
                            _ => String::new(),
                        })
                        .collect();
                    let event = Event::Allocate {
                        currency: m.code(),
                        amount: m.amount().to_text(),
                        weights,
                        result: parts.iter().map(|p| p.amount().to_text()).collect(),
                    };
                    self.record_event(span, event)?;
                }
                Value::Array(parts.into_iter().map(Value::Money).collect())
            }
            Builtin::Split => {
                let leftover = self.pop_leftover(span)?;
                let n = self.pop_int(span)?;
                let m = self.pop_money(span)?;
                let parts = m
                    .split(n, leftover)
                    .map_err(|e| self.money_error(e, what, span))?;
                if self.audited() {
                    let event = Event::Split {
                        currency: m.code(),
                        amount: m.amount().to_text(),
                        parts: n,
                        rule: leftover.name(),
                        result: parts.iter().map(|p| p.amount().to_text()).collect(),
                    };
                    self.record_event(span, event)?;
                }
                Value::Array(parts.into_iter().map(Value::Money).collect())
            }
            // `convert` multiplies by its rate; `convert_div` divides.
            Builtin::Convert | Builtin::ConvertDiv => {
                let rounding = self.pop_rounding(span)?;
                let rate: Dec = self.pop_decimal(span)?;
                let to = self.pop_str(span)?;
                let m = self.pop_money(span)?;
                let converted = if which == Builtin::Convert {
                    m.convert(&to, rate, rounding)
                } else {
                    m.convert_div(&to, rate, rounding)
                };
                let converted = converted.map_err(|e| self.money_error(e, what, span))?;
                if self.audited() {
                    let exact = if which == Builtin::Convert {
                        exact(m.amount()).mul(&super::record::exact(rate))
                    } else {
                        exact(m.amount()).div(&super::record::exact(rate))
                    };
                    let event = Event::Conversion {
                        builtin: if which == Builtin::Convert {
                            "convert"
                        } else {
                            "convert_div"
                        },
                        rule: rounding.name(),
                        from: m.code(),
                        to: converted.code(),
                        amount: m.amount().to_text(),
                        rate: rate.to_text(),
                        exact,
                        result: super::record::exact(converted.amount()),
                        shown: converted.amount().to_text(),
                    };
                    self.record_event(span, event)?;
                }
                Value::Money(converted)
            }
            // `mul(m, by, r)` and `div(m, by, r)`: `by` is a `decimal` or
            // an `int`.
            Builtin::Mul | Builtin::Div => {
                let rounding = self.pop_rounding(span)?;
                let by = match self.pop(span)? {
                    Value::Decimal(d) => d,
                    Value::Int(n) => Dec::from_int(n),
                    _ => return Err(self.internal(span, "money by a value that is not a number")),
                };
                let m = self.pop_money(span)?;
                let result = if which == Builtin::Mul {
                    m.times(by, rounding)
                } else {
                    m.divided_by(by, rounding)
                };
                let result = result.map_err(|e| self.money_error(e, what, span))?;
                if self.audited() {
                    let unrounded = if which == Builtin::Mul {
                        exact(m.amount()).mul(&exact(by))
                    } else {
                        exact(m.amount()).div(&exact(by))
                    };
                    self.money_rounded(span, what, rounding, || unrounded, result)?;
                }
                Value::Money(result)
            }
            Builtin::Prorate => {
                let rounding = self.pop_rounding(span)?;
                let whole = self.pop(span)?;
                let part = self.pop(span)?;
                let m = self.pop_money(span)?;
                let share = match (&part, &whole) {
                    (Value::Int(p), Value::Int(w)) => Some((
                        Ratio::from_int(i128::from(*p)),
                        Ratio::from_int(i128::from(*w)),
                    )),
                    (Value::Decimal(p), Value::Decimal(w)) => Some((exact(*p), exact(*w))),
                    (Value::Money(p), Value::Money(w)) => {
                        Some((exact(p.amount()), exact(w.amount())))
                    }
                    _ => None,
                };
                let result = match (part, whole) {
                    (Value::Int(part), Value::Int(whole)) => m.prorate(part, whole, rounding),
                    (Value::Decimal(part), Value::Decimal(whole)) => {
                        m.prorate_decimal(part, whole, rounding)
                    }
                    (Value::Money(part), Value::Money(whole)) => {
                        m.prorate_money(part, whole, rounding)
                    }
                    _ => {
                        return Err(
                            self.internal(span, "a share that is not two numbers of one type")
                        )
                    }
                };
                let result = result.map_err(|e| self.money_error(e, what, span))?;
                if let (true, Some((part, whole))) = (self.audited(), share) {
                    let unrounded = exact(m.amount()).mul(&part).div(&whole);
                    self.money_rounded(span, what, rounding, || unrounded, result)?;
                }
                Value::Money(result)
            }
            // `ratio(a, b, places, r)` (v0.71).
            Builtin::Ratio => {
                let rounding = self.pop_rounding(span)?;
                let places = self.pop_int(span)?;
                let b = self.pop_money(span)?;
                let a = self.pop_money(span)?;
                let q = a
                    .ratio(b, places, rounding)
                    .map_err(|e| self.money_error(e, what, span))?;
                if self.audited() {
                    let unrounded = exact(a.amount()).div(&exact(b.amount()));
                    self.record_rounding(
                        span,
                        "ratio",
                        rounding,
                        true,
                        None,
                        unrounded,
                        exact(q),
                        q.to_text(),
                    )?;
                }
                Value::Decimal(q)
            }
            Builtin::RoundTo => {
                let rounding = self.pop_rounding(span)?;
                let places = self.pop_int(span)?;
                let m = self.pop_money(span)?;
                let rounded = m
                    .round_to(places, rounding)
                    .map_err(|e| self.money_error(e, what, span))?;
                if self.audited() {
                    self.money_rounded(span, what, rounding, || exact(m.amount()), rounded)?;
                }
                Value::Money(rounded)
            }
            _ => return Err(self.internal(span, "not a money built-in")),
        };
        Ok(value)
    }

    /// Record that `builtin` rounded `unrounded` to the money `result`.
    fn money_rounded(
        &mut self,
        span: Span,
        builtin: &'static str,
        rule: Rounding,
        unrounded: impl FnOnce() -> Ratio,
        result: Money,
    ) -> Rt<()> {
        if !self.audited() {
            return Ok(());
        }
        self.record_rounding(
            span,
            builtin,
            rule,
            true,
            Some(result.code()),
            unrounded(),
            exact(result.amount()),
            result.amount().to_text(),
        )
    }

    /// True when the first of the `argc` arguments on the stack is money.
    pub(super) fn first_arg_is_money(&self, argc: usize) -> bool {
        let len = self.stack.len();
        argc >= 1 && len >= argc && matches!(self.stack[len - argc], Value::Money(_))
    }

    /// The variant name of the value on top of the stack, when it is a
    /// value of the prelude's enum `owner` (v0.70).
    pub(super) fn pop_variant(&mut self, owner: &str, span: Span) -> Rt<String> {
        match self.pop(span)? {
            Value::Struct { shape, .. } => match shape.name.split_once('.') {
                Some((found, variant)) if found == owner => Ok(variant.to_string()),
                _ => Err(self.internal(span, &format!("expected a `{owner}` value"))),
            },
            _ => Err(self.internal(span, &format!("expected a `{owner}` value"))),
        }
    }

    /// A value of the prelude's `Rounding` (v0.70).
    pub(super) fn pop_rounding(&mut self, span: Span) -> Rt<Rounding> {
        let variant = self.pop_variant("Rounding", span)?;
        Rounding::from_name(&variant)
            .ok_or_else(|| self.internal(span, "a `Rounding` variant the prelude does not have"))
    }

    /// A value of the prelude's `Leftover` (v0.70).
    fn pop_leftover(&mut self, span: Span) -> Rt<Leftover> {
        let variant = self.pop_variant("Leftover", span)?;
        Leftover::from_name(&variant)
            .ok_or_else(|| self.internal(span, "a `Leftover` variant the prelude does not have"))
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
