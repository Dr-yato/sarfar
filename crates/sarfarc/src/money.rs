//! Money (v0.46): an exact amount in one currency.
//!
//! A [`Money`] is a whole number of its currency's minor units (cents for
//! `USD`, yen for `JPY`, fils for `KWD`) and a currency from the fixed
//! [`CURRENCIES`] table. Adding, subtracting, and multiplying by an `int`
//! are exact. Since v0.70 nothing rounds on its own: every operation that
//! can leave part of a minor unit ([`Money::times`], [`Money::divided_by`],
//! [`Money::prorate`], [`Money::convert`], [`Money::convert_div`],
//! [`Money::rounded`], [`Money::round_to`]) takes the [`Rounding`] to use, forms the exact
//! product or quotient, and rounds it once; [`Money::split`] takes the
//! [`Leftover`] rule. An amount finer than the minor unit is an error, not
//! a rounded value. Every operation is checked, so a result that does not
//! fit, or whose exact product before the one rounding does not fit, is an
//! error too.

use std::cmp::Ordering;

use crate::decimal::{rounded_quotient, Dec, DecError, Rounding, U256};

/// A currency of the table: its ISO 4217 code and its number of minor-unit
/// places (`2` for cents).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Currency {
    pub code: &'static str,
    pub places: u32,
    /// Its place in the table (v0.93).
    at: u8,
}

const fn cur(code: &'static str, places: u32) -> Currency {
    Currency {
        code,
        places,
        at: 0,
    }
}

/// `table` with the place of each currency in it.
const fn numbered<const N: usize>(mut table: [Currency; N]) -> [Currency; N] {
    let mut at = 0;
    while at < N {
        table[at].at = at as u8;
        at += 1;
    }
    table
}

/// The currencies `money` knows, sorted by code. A fixed table written from
/// ISO 4217, not live ISO data: a currency that is missing or that changes
/// needs a new release. `docs/grammar.md` lists the same table.
pub const CURRENCIES: &[Currency] = &numbered([
    cur("AED", 2),
    cur("AUD", 2),
    cur("BHD", 3),
    cur("BRL", 2),
    cur("CAD", 2),
    cur("CHF", 2),
    cur("CNY", 2),
    cur("CZK", 2),
    cur("DKK", 2),
    cur("EGP", 2),
    cur("EUR", 2),
    cur("GBP", 2),
    cur("HKD", 2),
    cur("ILS", 2),
    cur("INR", 2),
    cur("JOD", 3),
    cur("JPY", 0),
    cur("KRW", 0),
    cur("KWD", 3),
    cur("MAD", 2),
    cur("MXN", 2),
    cur("NOK", 2),
    cur("NZD", 2),
    cur("OMR", 3),
    cur("PLN", 2),
    cur("QAR", 2),
    cur("SAR", 2),
    cur("SEK", 2),
    cur("SGD", 2),
    cur("TND", 3),
    cur("TRY", 2),
    cur("USD", 2),
    cur("ZAR", 2),
]);

/// Most parts `split` makes, so one call cannot exhaust memory.
pub const MAX_PARTS: i64 = 1_000_000;

/// The place in [`CURRENCIES`] of the currency with this exact code.
pub(crate) fn currency_at(code: &str) -> Option<u8> {
    // Three letters are one number, in the same order (v0.89).
    let number = |code: &str| match *code.as_bytes() {
        [a, b, c] => u32::from_be_bytes([0, a, b, c]),
        _ => 0,
    };
    let wanted = number(code);
    if wanted == 0 {
        return None;
    }
    CURRENCIES
        .binary_search_by_key(&wanted, |c| number(c.code))
        .ok()
        .map(|i| i as u8)
}

/// The currency with this exact code.
pub fn find_currency(code: &str) -> Option<&'static Currency> {
    currency_at(code).map(|at| &CURRENCIES[at as usize])
}

/// Why an operation has no `money` result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoneyError {
    /// A code that is not in [`CURRENCIES`] (`SFR-E0071`).
    UnknownCurrency(String),
    /// An amount that is not a whole number of minor units (`SFR-E0071`).
    TooManyPlaces {
        amount: Dec,
        code: &'static str,
        places: u32,
    },
    /// Two currencies where one is needed (`SFR-E0070`).
    Mismatch(&'static str, &'static str),
    /// A result that does not fit (`SFR-E0020`).
    Overflow,
    /// A divisor, or the whole of a share, that is zero (`SFR-E0019`).
    DivByZero,
    /// A bad ratio list, part count, rate, or number of places, with the
    /// reason (`SFR-E0047`).
    Invalid(String),
}

/// Where `split` puts the minor units left over when the amount does not
/// divide evenly (v0.70): the variants of the prelude's `Leftover` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leftover {
    /// One each to the first parts.
    Spread,
    /// All to the first part.
    First,
    /// All to the last part.
    Last,
}

impl Leftover {
    /// Every rule, in the order the prelude declares them.
    pub const ALL: [Leftover; 3] = [Leftover::Spread, Leftover::First, Leftover::Last];

    /// The variant's name in the prelude.
    pub fn name(self) -> &'static str {
        match self {
            Leftover::Spread => "Spread",
            Leftover::First => "First",
            Leftover::Last => "Last",
        }
    }

    pub fn from_name(name: &str) -> Option<Leftover> {
        Leftover::ALL.into_iter().find(|l| l.name() == name)
    }
}

impl MoneyError {
    /// One sentence, without the operation. [`MoneyError::Mismatch`] and
    /// [`MoneyError::Overflow`] read better with it, so callers word those.
    pub fn message(&self) -> String {
        match self {
            MoneyError::UnknownCurrency(code) => {
                format!("`{code}` is not a currency in the money table")
            }
            MoneyError::TooManyPlaces {
                amount,
                code,
                places,
            } => format!(
                "`{}` has more places than `{code}` allows ({places})",
                amount.to_text()
            ),
            MoneyError::Mismatch(a, b) => {
                format!("amounts in `{a}` and `{b}` cannot be combined")
            }
            MoneyError::Overflow => "the amount does not fit in `money`".to_string(),
            MoneyError::DivByZero => "division by zero".to_string(),
            MoneyError::Invalid(why) => why.clone(),
        }
    }
}

type MoneyResult<T> = Result<T, MoneyError>;

fn pow10(n: u32) -> MoneyResult<i128> {
    10i128.checked_pow(n).ok_or(MoneyError::Overflow)
}

/// `n / d` rounded once, as `rounding` says. A zero `d` is
/// [`MoneyError::DivByZero`].
fn div_rounded(n: i128, d: i128, rounding: Rounding) -> MoneyResult<i128> {
    if d == 0 {
        return Err(MoneyError::DivByZero);
    }
    rounding.div(n, d).ok_or(MoneyError::Overflow)
}

/// `n / d` with a sign, rounded once, in 256 bits (v0.71).
fn wide_quotient(negative: bool, n: U256, d: U256, rounding: Rounding) -> MoneyResult<i128> {
    rounded_quotient(negative, n, d, rounding).map_err(dec_overflow)
}

fn gcd(mut a: i128, mut b: i128) -> i128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn dec_overflow(error: DecError) -> MoneyError {
    match error {
        // `ratio` rounds, so it never needs more places than it keeps.
        DecError::Overflow | DecError::Inexact => MoneyError::Overflow,
        DecError::DivByZero => MoneyError::DivByZero,
    }
}

/// An exact amount of one currency. Derived `PartialEq` compares amount and
/// currency; [`Money::compare`] refuses two currencies.
///
/// Laid out for 8-byte places, like [`Dec`] (v0.83).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C, packed(8))]
pub struct Money {
    units: i128,
    currency: &'static Currency,
}

impl Money {
    /// `amount` in the currency `code`. The amount may have fewer places
    /// than the currency, or more that are zeros, but no finer part.
    pub fn new(amount: Dec, code: &str) -> MoneyResult<Money> {
        let currency =
            find_currency(code).ok_or_else(|| MoneyError::UnknownCurrency(code.to_string()))?;
        Money::of(amount, currency)
    }

    /// `amount` in the currency `code`, rounded to its minor unit (v0.70):
    /// `money(d, code, r)`.
    pub fn rounded(amount: Dec, code: &str, rounding: Rounding) -> MoneyResult<Money> {
        let currency =
            find_currency(code).ok_or_else(|| MoneyError::UnknownCurrency(code.to_string()))?;
        Money::of_rounded(amount, currency, Some(rounding))
    }

    fn of(amount: Dec, currency: &'static Currency) -> MoneyResult<Money> {
        Money::of_rounded(amount, currency, None)
    }

    /// Without a rounding, a finer amount is an error.
    fn of_rounded(
        amount: Dec,
        currency: &'static Currency,
        rounding: Option<Rounding>,
    ) -> MoneyResult<Money> {
        let places = currency.places;
        let units = if amount.scale <= places {
            amount
                .coeff
                .checked_mul(pow10(places - amount.scale)?)
                .ok_or(MoneyError::Overflow)?
        } else {
            let p = pow10(amount.scale - places)?;
            match rounding {
                Some(rounding) => div_rounded(amount.coeff, p, rounding)?,
                None if amount.coeff % p != 0 => {
                    return Err(MoneyError::TooManyPlaces {
                        amount,
                        code: currency.code,
                        places,
                    });
                }
                None => amount.coeff / p,
            }
        };
        Ok(Money { units, currency })
    }

    /// `USD 19.99`: a code from the table, one space, and an amount as
    /// `parse_decimal` reads it, with no finer part than the currency has.
    pub fn parse(text: &str) -> Result<Money, String> {
        let Some((code, number)) = text.split_once(' ') else {
            return Err(format!(
                "`{text}` is not money: write a currency code, one space, and an amount, such as `USD 19.99`"
            ));
        };
        let currency = find_currency(code)
            .ok_or_else(|| MoneyError::UnknownCurrency(code.to_string()).message())?;
        let amount = Dec::parse(number).map_err(|why| format!("`{number}` {why}"))?;
        Money::of(amount, currency).map_err(|e| e.message())
    }

    pub fn code(self) -> &'static str {
        self.currency.code
    }

    pub fn places(self) -> u32 {
        self.currency.places
    }

    /// The minor units, and the place of the currency in [`CURRENCIES`]
    /// (v0.93).
    #[inline(always)]
    pub(crate) fn parts(self) -> (i128, u8) {
        (self.units, self.currency.at)
    }

    /// [`Money::parts`] back in one. A place that the table does not have is
    /// the first.
    #[inline(always)]
    pub(crate) fn from_parts(units: i128, at: u8) -> Money {
        let currency = CURRENCIES.get(at as usize).unwrap_or(&CURRENCIES[0]);
        Money { units, currency }
    }

    /// The amount with exactly the currency's places: `19.99`, `5.00`, `500`.
    pub fn amount(self) -> Dec {
        Dec {
            coeff: self.units,
            scale: self.currency.places,
        }
    }

    /// `USD 19.99`, `JPY 500`, `USD -5.00`.
    pub fn to_text(self) -> String {
        format!("{} {}", self.code(), self.amount().to_text())
    }

    fn with_units(self, units: Option<i128>) -> MoneyResult<Money> {
        let units = units.ok_or(MoneyError::Overflow)?;
        Ok(Money {
            units,
            currency: self.currency,
        })
    }

    /// Whether it is an amount in the currency `code`.
    pub fn is_in(self, code: &str) -> bool {
        // Nearly always the same text of the table (v0.89).
        let own = self.currency.code;
        own.len() == code.len() && (own.as_ptr() == code.as_ptr() || own == code)
    }

    fn same_currency(self, other: Money) -> MoneyResult<()> {
        if std::ptr::eq(self.currency, other.currency) || self.currency == other.currency {
            Ok(())
        } else {
            Err(MoneyError::Mismatch(self.code(), other.code()))
        }
    }

    pub fn checked_add(self, other: Money) -> MoneyResult<Money> {
        self.same_currency(other)?;
        self.with_units(self.units.checked_add(other.units))
    }

    pub fn checked_sub(self, other: Money) -> MoneyResult<Money> {
        self.same_currency(other)?;
        self.with_units(self.units.checked_sub(other.units))
    }

    pub fn checked_neg(self) -> MoneyResult<Money> {
        self.with_units(self.units.checked_neg())
    }

    pub fn abs(self) -> MoneyResult<Money> {
        self.with_units(self.units.checked_abs())
    }

    /// Exact.
    pub fn times_int(self, n: i64) -> MoneyResult<Money> {
        self.with_units(self.units.checked_mul(i128::from(n)))
    }

    /// -1, 0, or 1 (v0.70).
    pub fn signum(self) -> i64 {
        self.units.signum() as i64
    }

    /// `self * part / whole`: the exact product, divided and rounded once
    /// to the minor unit. A zero `whole` is [`MoneyError::DivByZero`].
    /// Since v0.71 the product is formed in 256 bits: only a result that
    /// does not fit is an overflow.
    fn scaled(self, part: i128, whole: i128, rounding: Rounding) -> MoneyResult<Money> {
        let negative = (self.units < 0) ^ (part < 0) ^ (whole < 0);
        let n = U256::product(self.units.unsigned_abs(), part.unsigned_abs());
        let d = U256::from(whole.unsigned_abs());
        self.with_units(Some(wide_quotient(negative, n, d, rounding)?))
    }

    /// The exact product, rounded once to the minor unit: `mul(m, d, r)`.
    pub fn times(self, factor: Dec, rounding: Rounding) -> MoneyResult<Money> {
        self.scaled(factor.coeff, pow10(factor.scale)?, rounding)
    }

    /// The exact quotient, rounded once to the minor unit (v0.70):
    /// `div(m, d, r)`. It is not a `decimal` quotient rounded again.
    pub fn divided_by(self, by: Dec, rounding: Rounding) -> MoneyResult<Money> {
        self.scaled(pow10(by.scale)?, by.coeff, rounding)
    }

    /// `self * part / whole` for two `int`s (v0.70): `prorate(m, 15, 31, r)`.
    pub fn prorate(self, part: i64, whole: i64, rounding: Rounding) -> MoneyResult<Money> {
        self.scaled(i128::from(part), i128::from(whole), rounding)
    }

    /// [`Money::prorate`] for two `decimal`s.
    pub fn prorate_decimal(self, part: Dec, whole: Dec, rounding: Rounding) -> MoneyResult<Money> {
        // units * (p / 10^ps) / (w / 10^ws), in 256 bits (v0.71): the
        // power of ten goes to the side with fewer places.
        let negative = (self.units < 0) ^ (part.coeff < 0) ^ (whole.coeff < 0);
        let mut n = U256::product(self.units.unsigned_abs(), part.coeff.unsigned_abs());
        let mut d = U256::from(whole.coeff.unsigned_abs());
        if part.scale >= whole.scale {
            d = d
                .checked_mul(10u128.pow(part.scale - whole.scale))
                .ok_or(MoneyError::Overflow)?;
        } else {
            n = n
                .checked_mul(10u128.pow(whole.scale - part.scale))
                .ok_or(MoneyError::Overflow)?;
        }
        self.with_units(Some(wide_quotient(negative, n, d, rounding)?))
    }

    /// [`Money::prorate`] for two amounts in one currency, which need not
    /// be this amount's.
    pub fn prorate_money(
        self,
        part: Money,
        whole: Money,
        rounding: Rounding,
    ) -> MoneyResult<Money> {
        part.same_currency(whole)?;
        self.scaled(part.units, whole.units, rounding)
    }

    /// `self / other` as a `decimal` (v0.70), one currency. Since v0.71
    /// `ratio(a, b, places, r)`: the exact quotient rounded once to
    /// `places` places, 0 to 18, as `rounding` says.
    pub fn ratio(self, other: Money, places: i64, rounding: Rounding) -> MoneyResult<Dec> {
        self.same_currency(other)?;
        let most = crate::decimal::MAX_SCALE;
        let Some(places) = u32::try_from(places).ok().filter(|p| *p <= most) else {
            return Err(MoneyError::Invalid(format!(
                "`ratio` keeps 0 to {most} places, found {places}"
            )));
        };
        self.amount()
            .div_rounded(other.amount(), places, rounding)
            .map_err(dec_overflow)
    }

    /// Rounded to `places` places, at most the currency's (v0.70):
    /// `round_to(m, 0, r)` is whole euros, still written `EUR 13.00`.
    pub fn round_to(self, places: i64, rounding: Rounding) -> MoneyResult<Money> {
        let most = self.currency.places;
        let Some(places) = u32::try_from(places).ok().filter(|p| *p <= most) else {
            return Err(MoneyError::Invalid(format!(
                "`round_to` keeps 0 to {most} places for `{}`, found {places}",
                self.code()
            )));
        };
        let step = pow10(most - places)?;
        let steps = div_rounded(self.units, step, rounding)?;
        self.with_units(steps.checked_mul(step))
    }

    /// Order within one currency.
    pub fn compare(self, other: Money) -> MoneyResult<Ordering> {
        self.same_currency(other)?;
        let (mine, theirs) = (self.units, other.units);
        Ok(mine.cmp(&theirs))
    }

    /// `rate` units of `to` for each unit of this currency: the exact
    /// product, rounded once to `to`'s minor unit. `rate` must be above
    /// zero.
    pub fn convert(self, to: &str, rate: Dec, rounding: Rounding) -> MoneyResult<Money> {
        let target =
            find_currency(to).ok_or_else(|| MoneyError::UnknownCurrency(to.to_string()))?;
        if rate.coeff <= 0 {
            return Err(MoneyError::Invalid(format!(
                "`convert` needs a rate above zero, found {}",
                rate.to_text()
            )));
        }
        // The product, in 256 bits (v0.71), is in units of 10^-(from +
        // rate places) of the amount; the target wants 10^-(target places).
        let negative = self.units < 0;
        let product = U256::product(self.units.unsigned_abs(), rate.coeff.unsigned_abs());
        let from = self.currency.places + rate.scale;
        let (n, d) = if target.places >= from {
            let n = product
                .checked_mul(10u128.pow(target.places - from))
                .ok_or(MoneyError::Overflow)?;
            (n, U256::from(1))
        } else {
            (product, U256::from(10u128.pow(from - target.places)))
        };
        let units = wide_quotient(negative, n, d, rounding)?;
        Ok(Money {
            units,
            currency: target,
        })
    }

    /// This amount divided by `rate`, in the currency `to` (v0.70): `rate`
    /// is how many units of this currency one unit of `to` costs, the
    /// other way round from [`Money::convert`]'s. The exact quotient,
    /// rounded once to `to`'s minor unit; it is not this amount times a
    /// rounded `1 / rate`. `rate` must be above zero.
    pub fn convert_div(self, to: &str, rate: Dec, rounding: Rounding) -> MoneyResult<Money> {
        let target =
            find_currency(to).ok_or_else(|| MoneyError::UnknownCurrency(to.to_string()))?;
        if rate.coeff <= 0 {
            return Err(MoneyError::Invalid(format!(
                "`convert_div` needs a rate above zero, found {}",
                rate.to_text()
            )));
        }
        // units / 10^from, divided by coeff / 10^scale, in units of
        // 10^-target: units * 10^(target + scale) / (coeff * 10^from),
        // with the powers of ten that both sides share taken out.
        // In 256 bits (v0.71).
        let up = target.places + rate.scale;
        let from = self.currency.places;
        let (units, coeff) = (self.units.unsigned_abs(), rate.coeff.unsigned_abs());
        let (n, d) = if up >= from {
            (
                U256::product(units, 10u128.pow(up - from)),
                U256::from(coeff),
            )
        } else {
            (
                U256::from(units),
                U256::product(coeff, 10u128.pow(from - up)),
            )
        };
        Ok(Money {
            units: wide_quotient(self.units < 0, n, d, rounding)?,
            currency: target,
        })
    }

    /// Parts in proportion to `ratios` that add up exactly to `self`. Each
    /// part gets the whole minor units of its exact share; the units left
    /// over go one each to the parts with the largest remainders, the
    /// earlier part first on a tie. A negative amount is allocated as its
    /// absolute value, and every part negated.
    pub fn allocate(self, ratios: &[i64]) -> MoneyResult<Vec<Money>> {
        if let Some(r) = ratios.iter().find(|r| **r < 0) {
            return Err(negative_ratio(&r.to_string()));
        }
        self.allocate_by(ratios.iter().map(|r| i128::from(*r)).collect())
    }

    /// [`Money::allocate`] with `decimal` weights (v0.70), computed
    /// exactly: the weights are whole numbers of their smallest unit.
    pub fn allocate_decimals(self, weights: &[Dec]) -> MoneyResult<Vec<Money>> {
        if let Some(w) = weights.iter().find(|w| w.coeff < 0) {
            return Err(negative_ratio(&w.to_text()));
        }
        let scale = weights.iter().map(|w| w.scale).max().unwrap_or(0);
        let mut whole = Vec::with_capacity(weights.len());
        for w in weights {
            let coeff = w
                .coeff
                .checked_mul(pow10(scale - w.scale)?)
                .ok_or(MoneyError::Overflow)?;
            whole.push(coeff);
        }
        self.allocate_by(whole)
    }

    /// [`Money::allocate`] with amounts as weights (v0.70), in one
    /// currency, which need not be this amount's.
    pub fn allocate_money(self, weights: &[Money]) -> MoneyResult<Vec<Money>> {
        for pair in weights.windows(2) {
            pair[0].same_currency(pair[1])?;
        }
        if let Some(w) = weights.iter().find(|w| w.units < 0) {
            return Err(negative_ratio(&w.to_text()));
        }
        self.allocate_by(weights.iter().map(|w| w.units).collect())
    }

    /// The largest-remainder method, for weights of zero or more.
    fn allocate_by(self, mut ratios: Vec<i128>) -> MoneyResult<Vec<Money>> {
        if ratios.is_empty() {
            return Err(MoneyError::Invalid(
                "`allocate` needs at least one ratio, found `[]`".into(),
            ));
        }
        // Only the proportions count, so a common factor is taken out:
        // weights such as `[EUR 70000.00, EUR 30000.00]` stay small.
        let common = ratios.iter().fold(0, |a, b| gcd(a, *b));
        if common == 0 {
            return Err(MoneyError::Invalid(
                "`allocate` needs at least one ratio above zero".into(),
            ));
        }
        for r in &mut ratios {
            *r /= common;
        }
        let mut total: i128 = 0;
        for r in &ratios {
            total = total.checked_add(*r).ok_or(MoneyError::Overflow)?;
        }
        // In `u128`, so that the smallest amount, whose size is one more
        // than the largest, is shared too (v0.71). The ratios and their
        // total are zero or more.
        let whole = self.units.unsigned_abs();
        let total = total.unsigned_abs();
        let mut parts: Vec<u128> = Vec::with_capacity(ratios.len());
        let mut remainders = Vec::with_capacity(ratios.len());
        for r in &ratios {
            // In 256 bits: each part is at most `whole`, but its product
            // with the ratio need not fit in 128.
            let share = U256::product(whole, r.unsigned_abs());
            let (part, rest) = share.div_rem(U256::from(total));
            parts.push(part.to_u128().ok_or(MoneyError::Overflow)?);
            remainders.push(rest);
        }
        let given: u128 = parts.iter().sum();
        // Less than the number of parts, since each remainder is below one unit.
        let left = usize::try_from(whole - given).map_err(|_| MoneyError::Overflow)?;
        let mut order: Vec<usize> = (0..ratios.len()).collect();
        order.sort_by(|a, b| remainders[*b].cmp(&remainders[*a]));
        for i in order.into_iter().take(left) {
            parts[i] += 1;
        }
        let negative = self.units < 0;
        parts
            .into_iter()
            .map(|units| {
                // A part is at most `whole`, so it fits with the sign of
                // `self`: `2^127` only when `self` is the smallest amount.
                let units = if negative {
                    0i128.checked_sub_unsigned(units)
                } else {
                    i128::try_from(units).ok()
                };
                units.ok_or(MoneyError::Overflow).map(|units| Money {
                    units,
                    currency: self.currency,
                })
            })
            .collect()
    }

    /// `n` parts that add up exactly to `self`. Every part starts as
    /// `self / n` rounded toward zero to the minor unit; the minor units
    /// left over, fewer than `n` and with the sign of `self`, go where
    /// `leftover` says (v0.70).
    pub fn split(self, n: i64, leftover: Leftover) -> MoneyResult<Vec<Money>> {
        if !(1..=MAX_PARTS).contains(&n) {
            return Err(MoneyError::Invalid(format!(
                "`split` makes 1 to {MAX_PARTS} parts, found {n}"
            )));
        }
        let count = usize::try_from(n).map_err(|_| MoneyError::Overflow)?;
        let n = i128::from(n);
        let base = self.units / n;
        let left = self.units % n;
        let one = left.signum();
        let extra = usize::try_from(left.unsigned_abs()).map_err(|_| MoneyError::Overflow)?;
        let mut units = vec![base; count];
        match leftover {
            Leftover::Spread => {
                for part in units.iter_mut().take(extra) {
                    *part += one;
                }
            }
            Leftover::First => units[0] += left,
            Leftover::Last => units[count - 1] += left,
        }
        Ok(units
            .into_iter()
            .map(|units| Money {
                units,
                currency: self.currency,
            })
            .collect())
    }
}

fn negative_ratio(found: &str) -> MoneyError {
    MoneyError::Invalid(format!(
        "`allocate` needs ratios of zero or more, found {found}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(text: &str) -> Money {
        Money::parse(text).unwrap()
    }

    fn texts(parts: &[Money]) -> Vec<String> {
        parts.iter().map(|p| p.to_text()).collect()
    }

    #[test]
    fn the_table_is_sorted_unique_and_iso_shaped() {
        for pair in CURRENCIES.windows(2) {
            assert!(
                pair[0].code < pair[1].code,
                "{} {}",
                pair[0].code,
                pair[1].code
            );
        }
        for c in CURRENCIES {
            assert_eq!(c.code.len(), 3);
            assert!(c.code.bytes().all(|b| b.is_ascii_uppercase()));
            assert!(c.places <= 3);
            assert_eq!(find_currency(c.code), Some(c));
        }
        assert_eq!(find_currency("usd"), None);
        assert_eq!(find_currency("XYZ"), None);
    }

    #[test]
    fn the_table_is_the_one_documented() {
        let docs = include_str!("../../../docs/grammar.md");
        for c in CURRENCIES {
            let row = format!("| `{}` | {} |", c.code, c.places);
            assert!(docs.contains(&row), "docs/grammar.md is missing `{row}`");
        }
        let rows = docs
            .lines()
            .filter(|l| {
                l.starts_with("| `")
                    && l.get(3..6)
                        .is_some_and(|code| code.bytes().all(|b| b.is_ascii_uppercase()))
                    && l.get(6..).is_some_and(|rest| rest.starts_with("` | "))
            })
            .count();
        assert_eq!(
            rows,
            CURRENCIES.len(),
            "docs/grammar.md lists another number of currencies"
        );
    }

    // v0.46's half-even helper is `Rounding::HalfEven` since v0.70; the
    // same ties, through the one rounding function money uses.
    #[test]
    fn half_even_rounds_ties_to_the_even_unit() {
        let half_even = |n, d| div_rounded(n, d, Rounding::HalfEven).unwrap();
        assert_eq!(half_even(25, 10), 2);
        assert_eq!(half_even(35, 10), 4);
        assert_eq!(half_even(-25, 10), -2);
        assert_eq!(half_even(-35, 10), -4);
        assert_eq!(half_even(26, 10), 3);
        assert_eq!(half_even(-24, 10), -2);
        assert_eq!(half_even(5, 10), 0);
        assert_eq!(half_even(15, 10), 2);
        assert_eq!(
            div_rounded(1, 0, Rounding::HalfEven),
            Err(MoneyError::DivByZero)
        );
        assert_eq!(
            div_rounded(i128::MIN, -1, Rounding::HalfEven),
            Err(MoneyError::Overflow)
        );
    }

    #[test]
    fn building_checks_places_but_allows_trailing_zeros() {
        assert_eq!(m("USD 5").to_text(), "USD 5.00");
        assert_eq!(m("USD 5.000").to_text(), "USD 5.00");
        assert_eq!(m("JPY 500").to_text(), "JPY 500");
        assert_eq!(m("KWD -1.5").to_text(), "KWD -1.500");
        assert!(matches!(
            Money::new(Dec::parse("1.001").unwrap(), "USD"),
            Err(MoneyError::TooManyPlaces { places: 2, .. })
        ));
        assert_eq!(
            Money::new(Dec::from_int(1), "XYZ"),
            Err(MoneyError::UnknownCurrency("XYZ".into()))
        );
        assert!(Money::parse("USD 1.999").is_err());
        assert!(Money::parse("USD").is_err());
        assert!(Money::parse("USD  1").is_err());
    }

    #[test]
    fn arithmetic_needs_one_currency() {
        assert_eq!(
            m("USD 1.10").checked_add(m("USD 2.20")).unwrap().to_text(),
            "USD 3.30"
        );
        assert_eq!(
            m("USD 1").checked_add(m("EUR 1")),
            Err(MoneyError::Mismatch("USD", "EUR"))
        );
        assert_eq!(
            m("USD 1").compare(m("EUR 1")),
            Err(MoneyError::Mismatch("USD", "EUR"))
        );
        // 29.985: a tie, to the even 8 or away from zero to 9.
        let by = Dec::parse("1.5").unwrap();
        assert_eq!(
            m("USD 19.99")
                .times(by, Rounding::HalfEven)
                .unwrap()
                .to_text(),
            "USD 29.98"
        );
        assert_eq!(
            m("USD 19.99")
                .times(by, Rounding::HalfUp)
                .unwrap()
                .to_text(),
            "USD 29.99"
        );
        let max = Money {
            units: i128::MAX,
            currency: find_currency("USD").unwrap(),
        };
        assert_eq!(max.checked_add(m("USD 0.01")), Err(MoneyError::Overflow));
        assert_eq!(max.times_int(2), Err(MoneyError::Overflow));
    }

    #[test]
    fn allocation_always_adds_up() {
        let ratio_sets: &[&[i64]] = &[
            &[1],
            &[1, 1, 1],
            &[1, 2],
            &[3, 0, 5, 2],
            &[0, 1],
            &[97, 2, 1],
        ];
        for units in -1000..=1000 {
            let whole = Money {
                units,
                currency: find_currency("USD").unwrap(),
            };
            for ratios in ratio_sets {
                let parts = whole.allocate(ratios).unwrap();
                assert_eq!(parts.len(), ratios.len());
                assert_eq!(parts.iter().map(|p| p.units).sum::<i128>(), units);
                for (part, ratio) in parts.iter().zip(ratios.iter()) {
                    if *ratio == 0 {
                        assert_eq!({ part.units }, 0);
                    }
                    assert!(part.units == 0 || part.units.signum() == units.signum());
                }
            }
            for n in 1..10 {
                let parts = whole.split(n, Leftover::Spread).unwrap();
                assert_eq!(parts.iter().map(|p| p.units).sum::<i128>(), units);
                let most = parts.iter().map(|p| p.units.abs()).max().unwrap();
                let least = parts.iter().map(|p| p.units.abs()).min().unwrap();
                assert!(most - least <= 1);
                // v0.46's `split` was `allocate` with equal ratios;
                // `Leftover::Spread` gives the same parts.
                let equal = vec![1; n as usize];
                assert_eq!(parts, whole.allocate(&equal).unwrap());
            }
        }
        assert_eq!(
            texts(&m("USD 1").allocate(&[1, 2]).unwrap()),
            ["USD 0.33", "USD 0.67"]
        );
        assert!(m("USD 1").allocate(&[]).is_err());
        assert!(m("USD 1").allocate(&[0]).is_err());
        assert!(m("USD 1").allocate(&[2, -1]).is_err());
        for leftover in Leftover::ALL {
            assert!(m("USD 1").split(0, leftover).is_err());
            assert!(m("USD 1").split(MAX_PARTS + 1, leftover).is_err());
            assert_eq!(Leftover::from_name(leftover.name()), Some(leftover));
        }
    }

    #[test]
    fn split_puts_the_left_over_units_where_it_is_told() {
        let currency = find_currency("USD").unwrap();
        for units in -500..=500i128 {
            let whole = Money { units, currency };
            for n in 1..=12i128 {
                let base = units / n;
                let left = units - base * n;
                assert!(left.abs() < n && (left == 0 || left.signum() == units.signum()));
                for leftover in Leftover::ALL {
                    let parts: Vec<i128> = whole
                        .split(n as i64, leftover)
                        .unwrap()
                        .iter()
                        .map(|p| p.units)
                        .collect();
                    assert_eq!(parts.len(), n as usize);
                    assert_eq!(
                        parts.iter().sum::<i128>(),
                        units,
                        "{units} {n} {leftover:?}"
                    );
                    let expected: Vec<i128> = (0..n)
                        .map(|i| match leftover {
                            Leftover::Spread if i < left.abs() => base + left.signum(),
                            Leftover::First if i == 0 => base + left,
                            Leftover::Last if i == n - 1 => base + left,
                            _ => base,
                        })
                        .collect();
                    assert_eq!(parts, expected, "{units} {n} {leftover:?}");
                }
            }
        }
        // The largest and smallest amounts split without overflow.
        for units in [i128::MAX, i128::MIN, i128::MIN + 1] {
            let whole = Money { units, currency };
            for leftover in Leftover::ALL {
                let parts = whole.split(7, leftover).unwrap();
                let mut sum = 0i128;
                for p in &parts {
                    sum = sum.checked_add(p.units).unwrap();
                }
                assert_eq!(sum, units);
            }
        }
    }

    #[test]
    fn the_smallest_amount_allocates_without_overflow() {
        // A review of v0.70: `checked_abs` of the smallest amount was
        // SFR-E0020.
        let currency = Money::new(Dec::from_int(1), "USD").unwrap().currency;
        for units in [i128::MIN, i128::MIN + 1, i128::MAX] {
            let whole = Money { units, currency };
            for ratios in [vec![1, 1], vec![1], vec![3, 1, 2], vec![0, 5], vec![70, 1]] {
                let parts = whole.allocate(&ratios).unwrap();
                let mut sum = 0i128;
                for p in &parts {
                    sum = sum.checked_add(p.units).unwrap();
                }
                assert_eq!(sum, units, "{ratios:?}");
            }
        }
    }

    #[test]
    fn decimal_and_money_weights_allocate_like_whole_numbers() {
        let d = |t: &str| Dec::parse(t).unwrap();
        let currency = find_currency("EUR").unwrap();
        for units in -300..=300 {
            let whole = Money { units, currency };
            let by_ints = whole.allocate(&[3, 0, 5, 2]).unwrap();
            assert_eq!(
                whole
                    .allocate_decimals(&[d("0.3"), d("0"), d("0.50"), d("0.2")])
                    .unwrap(),
                by_ints
            );
            assert_eq!(
                whole
                    .allocate_money(&[m("JPY 300"), m("JPY 0"), m("JPY 500"), m("JPY 200")])
                    .unwrap(),
                by_ints
            );
            // A common factor changes nothing.
            assert_eq!(whole.allocate(&[3000, 0, 5000, 2000]).unwrap(), by_ints);
        }
        // Weights that would overflow as they are, but not in lowest terms.
        let huge = i64::MAX - i64::MAX % 3;
        let whole = Money {
            units: i128::MAX / 4,
            currency,
        };
        assert_eq!(
            texts(&whole.allocate(&[huge, huge, huge]).unwrap()),
            texts(&whole.allocate(&[1, 1, 1]).unwrap())
        );
        // v0.71: the shares are formed in 256 bits, so weights that do not
        // reduce no longer overflow; the parts add up exactly.
        let parts = whole.allocate(&[i64::MAX, i64::MAX - 1]).unwrap();
        assert_eq!(parts[0].units + parts[1].units, { whole.units });
        assert!(parts[0].units > parts[1].units);
        assert_eq!(
            m("EUR 1").allocate_money(&[m("EUR 1"), m("USD 1")]),
            Err(MoneyError::Mismatch("EUR", "USD"))
        );
        assert!(m("EUR 1").allocate_decimals(&[]).is_err());
        assert!(m("EUR 1").allocate_decimals(&[d("0.0")]).is_err());
        assert!(m("EUR 1").allocate_decimals(&[d("1"), d("-0.1")]).is_err());
        assert!(m("EUR 1").allocate_money(&[m("EUR -1")]).is_err());
    }

    #[test]
    fn products_and_quotients_are_exact_before_the_one_rounding() {
        let d = |t: &str| Dec::parse(t).unwrap();
        // 1 / 8.000000000000000001 is just under 0.125.
        assert_eq!(
            m("EUR 1")
                .divided_by(d("8.000000000000000001"), Rounding::HalfUp)
                .unwrap()
                .to_text(),
            "EUR 0.12"
        );
        assert_eq!(
            m("EUR 1")
                .divided_by(d("7.999999999999999999"), Rounding::HalfDown)
                .unwrap()
                .to_text(),
            "EUR 0.13"
        );
        assert_eq!(
            m("EUR 10").divided_by(d("0"), Rounding::HalfUp),
            Err(MoneyError::DivByZero)
        );
        assert_eq!(
            m("EUR 10").prorate(1, 0, Rounding::HalfUp),
            Err(MoneyError::DivByZero)
        );
        assert_eq!(
            m("EUR 10").prorate_decimal(d("1"), d("0.000"), Rounding::HalfUp),
            Err(MoneyError::DivByZero)
        );
        assert_eq!(
            m("EUR 10").prorate_money(m("USD 1"), m("USD 0"), Rounding::HalfUp),
            Err(MoneyError::DivByZero)
        );
        assert_eq!(
            m("EUR 10").prorate_money(m("USD 1"), m("EUR 2"), Rounding::HalfUp),
            Err(MoneyError::Mismatch("USD", "EUR"))
        );
        assert_eq!(
            m("EUR 1000")
                .prorate(15, 31, Rounding::HalfUp)
                .unwrap()
                .to_text(),
            "EUR 483.87"
        );
        let half_up = Rounding::HalfUp;
        assert_eq!(
            m("EUR 1").ratio(m("EUR 3"), 18, half_up).unwrap().to_text(),
            "0.333333333333333333"
        );
        assert_eq!(
            m("EUR 2")
                .ratio(m("EUR 3"), 2, Rounding::Down)
                .unwrap()
                .to_text(),
            "0.66"
        );
        assert_eq!(
            m("EUR 1").ratio(m("USD 3"), 2, half_up),
            Err(MoneyError::Mismatch("EUR", "USD"))
        );
        assert_eq!(
            m("EUR 1").ratio(m("EUR 0"), 2, half_up),
            Err(MoneyError::DivByZero)
        );
        assert!(m("EUR 1").ratio(m("EUR 3"), 19, half_up).is_err());
        assert!(m("EUR 1").ratio(m("EUR 3"), -1, half_up).is_err());
        assert_eq!(m("EUR -0.01").signum(), -1);
        assert_eq!(m("JPY 0").signum(), 0);
        // An exact product that does not fit is an error, never a wrapped
        // amount.
        let max = Money {
            units: i128::MAX,
            currency: find_currency("USD").unwrap(),
        };
        for rounding in Rounding::ALL {
            assert_eq!(max.times(d("1.01"), rounding), Err(MoneyError::Overflow));
            assert_eq!(
                max.divided_by(d("0.5"), rounding),
                Err(MoneyError::Overflow)
            );
            assert_eq!(max.prorate(3, 2, rounding), Err(MoneyError::Overflow));
            assert_eq!(max.times(d("1"), rounding), Ok(max));
            assert_eq!(max.round_to(2, rounding), Ok(max));
        }
        assert_eq!(max.round_to(0, Rounding::Up), Err(MoneyError::Overflow));
        assert_eq!(
            { max.round_to(0, Rounding::Down).unwrap().units },
            i128::MAX - 27
        );
    }

    #[test]
    fn rounding_into_a_currency_and_to_a_coarser_unit() {
        let d = |t: &str| Dec::parse(t).unwrap();
        let rounded = |t: &str, code: &str, r| Money::rounded(d(t), code, r).unwrap().to_text();
        assert_eq!(rounded("2.345", "EUR", Rounding::HalfUp), "EUR 2.35");
        assert_eq!(rounded("2.345", "EUR", Rounding::HalfEven), "EUR 2.34");
        assert_eq!(rounded("0.5", "JPY", Rounding::HalfEven), "JPY 0");
        assert_eq!(rounded("-0.0005", "KWD", Rounding::Floor), "KWD -0.001");
        assert_eq!(rounded("7", "KWD", Rounding::Up), "KWD 7.000");
        assert!(Money::rounded(d("1"), "XYZ", Rounding::Up).is_err());
        let to = |t: &str, places, r| m(t).round_to(places, r).unwrap().to_text();
        assert_eq!(to("EUR 12.50", 0, Rounding::HalfUp), "EUR 13.00");
        assert_eq!(to("EUR 12.50", 0, Rounding::HalfEven), "EUR 12.00");
        assert_eq!(to("EUR -12.34", 1, Rounding::Up), "EUR -12.40");
        assert_eq!(to("KWD 1.235", 2, Rounding::HalfEven), "KWD 1.240");
        assert_eq!(to("JPY 5", 0, Rounding::Up), "JPY 5");
        assert!(m("EUR 1").round_to(3, Rounding::Up).is_err());
        assert!(m("EUR 1").round_to(-1, Rounding::Up).is_err());
        assert!(m("JPY 1").round_to(1, Rounding::Up).is_err());
    }

    #[test]
    fn convert_rounds_half_even_into_the_target() {
        let rate = |t: &str| Dec::parse(t).unwrap();
        let even = Rounding::HalfEven;
        assert_eq!(
            m("USD 100")
                .convert("JPY", rate("151.235"), even)
                .unwrap()
                .to_text(),
            "JPY 15124"
        );
        assert_eq!(
            m("JPY 500")
                .convert("USD", rate("0.0065"), even)
                .unwrap()
                .to_text(),
            "USD 3.25"
        );
        assert_eq!(
            m("JPY 5")
                .convert("KWD", rate("2"), even)
                .unwrap()
                .to_text(),
            "KWD 10.000"
        );
        assert!(m("USD 1").convert("EUR", rate("0"), even).is_err());
        assert!(m("USD 1").convert("XYZ", rate("1"), even).is_err());
        // v0.70: the rounding is the caller's. USD 0.01 at 0.5 is half a
        // cent.
        let half = |r| {
            m("USD 0.01")
                .convert("EUR", rate("0.5"), r)
                .unwrap()
                .to_text()
        };
        assert_eq!(half(Rounding::HalfEven), "EUR 0.00");
        assert_eq!(half(Rounding::HalfUp), "EUR 0.01");
        assert_eq!(half(Rounding::Down), "EUR 0.00");
        assert_eq!(half(Rounding::Ceiling), "EUR 0.01");
    }

    #[test]
    fn convert_div_divides_exactly_into_the_target() {
        let rate = |t: &str| Dec::parse(t).unwrap();
        let div = |from: &str, to: &str, by: &str, r| {
            m(from).convert_div(to, rate(by), r).unwrap().to_text()
        };
        // 100 / 1.085 = 92.1658...; 1 / 8 = 0.125, a tie.
        assert_eq!(
            div("USD 100", "EUR", "1.0850", Rounding::HalfUp),
            "EUR 92.17"
        );
        assert_eq!(div("USD 1", "EUR", "8", Rounding::HalfUp), "EUR 0.13");
        assert_eq!(div("USD 1", "EUR", "8", Rounding::HalfEven), "EUR 0.12");
        assert_eq!(div("USD -1", "EUR", "8", Rounding::Floor), "EUR -0.13");
        // Each pair of minor units: 0 to 2, 2 to 0, 2 to 3, 3 to 2, 0 to 3.
        assert_eq!(div("JPY 500", "EUR", "160", Rounding::HalfUp), "EUR 3.13");
        assert_eq!(
            div("EUR 12.34", "JPY", "0.008", Rounding::HalfEven),
            "JPY 1542"
        );
        assert_eq!(div("USD 12.34", "KWD", "8", Rounding::HalfUp), "KWD 1.543");
        assert_eq!(div("KWD 1.000", "USD", "0.4", Rounding::HalfUp), "USD 2.50");
        assert_eq!(div("JPY 5", "KWD", "2", Rounding::HalfUp), "KWD 2.500");
        assert_eq!(div("KWD 2.500", "JPY", "2", Rounding::HalfDown), "JPY 1");
        // Exact before the one rounding.
        assert_eq!(
            div("USD 1", "EUR", "8.000000000000000001", Rounding::HalfUp),
            "EUR 0.12"
        );
        assert_eq!(
            div("USD 1", "EUR", "7.999999999999999999", Rounding::HalfDown),
            "EUR 0.13"
        );
        // Dividing by the rate undoes multiplying by it, when both are exact.
        let there = m("EUR 100")
            .convert("USD", rate("1.0850"), Rounding::HalfUp)
            .unwrap();
        assert_eq!(there.to_text(), "USD 108.50");
        assert_eq!(
            there.convert_div("EUR", rate("1.0850"), Rounding::HalfUp),
            Ok(m("EUR 100"))
        );
        for bad in ["0", "0.000", "-1.5"] {
            assert!(matches!(
                m("USD 1").convert_div("EUR", rate(bad), Rounding::HalfUp),
                Err(MoneyError::Invalid(why)) if why.contains("`convert_div` needs a rate above zero")
            ));
        }
        assert_eq!(
            m("USD 1").convert_div("XYZ", rate("1"), Rounding::HalfUp),
            Err(MoneyError::UnknownCurrency("XYZ".into()))
        );
        let max = Money {
            units: i128::MAX,
            currency: find_currency("USD").unwrap(),
        };
        for rounding in Rounding::ALL {
            assert_eq!(
                max.convert_div("EUR", rate("0.5"), rounding),
                Err(MoneyError::Overflow)
            );
            assert_eq!(
                max.convert_div("KWD", rate("1"), rounding),
                Err(MoneyError::Overflow)
            );
            assert_eq!(
                max.convert_div("EUR", rate("1"), rounding).map(|e| e.units),
                Ok(i128::MAX)
            );
        }
    }
}
