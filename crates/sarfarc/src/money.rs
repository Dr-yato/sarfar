//! Money (v0.46): an exact amount in one currency.
//!
//! A [`Money`] is a whole number of its currency's minor units (cents for
//! `USD`, yen for `JPY`, fils for `KWD`) and a currency from the fixed
//! [`CURRENCIES`] table. Adding, subtracting, and multiplying by an `int`
//! are exact. Multiplying by a `decimal` and converting round half to even
//! to the minor unit. Nothing else rounds: an amount finer than the minor
//! unit is an error, not a rounded value. Every operation is checked, so a
//! result that does not fit is an error too.

use std::cmp::Ordering;

use crate::decimal::Dec;

/// A currency of the table: its ISO 4217 code and its number of minor-unit
/// places (`2` for cents).
#[derive(Debug, PartialEq, Eq)]
pub struct Currency {
    pub code: &'static str,
    pub places: u32,
}

const fn cur(code: &'static str, places: u32) -> Currency {
    Currency { code, places }
}

/// The currencies `money` knows, sorted by code. A fixed table written from
/// ISO 4217, not live ISO data: a currency that is missing or that changes
/// needs a new release. `docs/grammar.md` lists the same table.
pub const CURRENCIES: &[Currency] = &[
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
];

/// Most parts `split` makes, so one call cannot exhaust memory.
pub const MAX_PARTS: i64 = 1_000_000;

/// The currency with this exact code.
pub fn find_currency(code: &str) -> Option<&'static Currency> {
    CURRENCIES
        .binary_search_by(|c| c.code.cmp(code))
        .ok()
        .map(|i| &CURRENCIES[i])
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
    /// A bad ratio list, part count, or rate, with the reason (`SFR-E0047`).
    Invalid(String),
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
            MoneyError::Invalid(why) => why.clone(),
        }
    }
}

type MoneyResult<T> = Result<T, MoneyError>;

fn pow10(n: u32) -> MoneyResult<i128> {
    10i128.checked_pow(n).ok_or(MoneyError::Overflow)
}

/// `n / d` rounded half to even, for `d > 0`.
fn div_half_even(n: i128, d: i128) -> i128 {
    let q = n / d;
    let r = (n % d).unsigned_abs();
    let half = d.unsigned_abs();
    let away = match (r * 2).cmp(&half) {
        Ordering::Greater => true,
        Ordering::Equal => q % 2 != 0,
        Ordering::Less => false,
    };
    if away {
        q + n.signum()
    } else {
        q
    }
}

/// An exact amount of one currency. Derived `PartialEq` compares amount and
/// currency; [`Money::compare`] refuses two currencies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

    fn of(amount: Dec, currency: &'static Currency) -> MoneyResult<Money> {
        let places = currency.places;
        let units = if amount.scale <= places {
            amount
                .coeff
                .checked_mul(pow10(places - amount.scale)?)
                .ok_or(MoneyError::Overflow)?
        } else {
            let p = pow10(amount.scale - places)?;
            if amount.coeff % p != 0 {
                return Err(MoneyError::TooManyPlaces {
                    amount,
                    code: currency.code,
                    places,
                });
            }
            amount.coeff / p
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

    fn same_currency(self, other: Money) -> MoneyResult<()> {
        if self.currency == other.currency {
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

    /// Rounded half to even to the minor unit.
    pub fn times(self, factor: Dec) -> MoneyResult<Money> {
        let product = self
            .units
            .checked_mul(factor.coeff)
            .ok_or(MoneyError::Overflow)?;
        let units = div_half_even(product, pow10(factor.scale)?);
        self.with_units(Some(units))
    }

    /// Order within one currency.
    pub fn compare(self, other: Money) -> MoneyResult<Ordering> {
        self.same_currency(other)?;
        Ok(self.units.cmp(&other.units))
    }

    /// `rate` units of `to` for each unit of this currency, rounded half to
    /// even to `to`'s minor unit. `rate` must be above zero.
    pub fn convert(self, to: &str, rate: Dec) -> MoneyResult<Money> {
        let target =
            find_currency(to).ok_or_else(|| MoneyError::UnknownCurrency(to.to_string()))?;
        if rate.coeff <= 0 {
            return Err(MoneyError::Invalid(format!(
                "`convert` needs a rate above zero, found {}",
                rate.to_text()
            )));
        }
        let product = self
            .units
            .checked_mul(rate.coeff)
            .ok_or(MoneyError::Overflow)?;
        // The product is in units of 10^-(from + rate places) of the amount;
        // the target wants 10^-(target places).
        let from = self.currency.places + rate.scale;
        let units = if target.places >= from {
            product
                .checked_mul(pow10(target.places - from)?)
                .ok_or(MoneyError::Overflow)?
        } else {
            div_half_even(product, pow10(from - target.places)?)
        };
        Ok(Money {
            units,
            currency: target,
        })
    }

    /// Parts in proportion to `ratios` that add up exactly to `self`. Each
    /// part gets the whole minor units of its exact share; the units left
    /// over go one each to the parts with the largest remainders, the
    /// earlier part first on a tie. A negative amount is allocated as its
    /// absolute value, and every part negated.
    pub fn allocate(self, ratios: &[i64]) -> MoneyResult<Vec<Money>> {
        if ratios.is_empty() {
            return Err(MoneyError::Invalid(
                "`allocate` needs at least one ratio, found `[]`".into(),
            ));
        }
        if let Some(r) = ratios.iter().find(|r| **r < 0) {
            return Err(MoneyError::Invalid(format!(
                "`allocate` needs ratios of zero or more, found {r}"
            )));
        }
        let total: i128 = ratios.iter().map(|r| i128::from(*r)).sum();
        if total == 0 {
            return Err(MoneyError::Invalid(
                "`allocate` needs at least one ratio above zero".into(),
            ));
        }
        let whole = self.units.checked_abs().ok_or(MoneyError::Overflow)?;
        let mut parts = Vec::with_capacity(ratios.len());
        let mut remainders = Vec::with_capacity(ratios.len());
        for r in ratios {
            let share = whole
                .checked_mul(i128::from(*r))
                .ok_or(MoneyError::Overflow)?;
            parts.push(share / total);
            remainders.push(share % total);
        }
        let given: i128 = parts.iter().sum();
        // Less than the number of parts, since each remainder is below one unit.
        let left = usize::try_from(whole - given).map_err(|_| MoneyError::Overflow)?;
        let mut order: Vec<usize> = (0..ratios.len()).collect();
        order.sort_by(|a, b| remainders[*b].cmp(&remainders[*a]));
        for i in order.into_iter().take(left) {
            parts[i] += 1;
        }
        let sign = if self.units < 0 { -1 } else { 1 };
        Ok(parts
            .into_iter()
            .map(|units| Money {
                units: units * sign,
                currency: self.currency,
            })
            .collect())
    }

    /// `n` equal parts, the first ones a minor unit larger when the amount
    /// does not divide evenly: [`Money::allocate`] with `n` equal ratios.
    pub fn split(self, n: i64) -> MoneyResult<Vec<Money>> {
        if !(1..=MAX_PARTS).contains(&n) {
            return Err(MoneyError::Invalid(format!(
                "`split` makes 1 to {MAX_PARTS} parts, found {n}"
            )));
        }
        let count = usize::try_from(n).map_err(|_| MoneyError::Overflow)?;
        self.allocate(&vec![1; count])
    }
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

    #[test]
    fn half_even_rounds_ties_to_the_even_unit() {
        assert_eq!(div_half_even(25, 10), 2);
        assert_eq!(div_half_even(35, 10), 4);
        assert_eq!(div_half_even(-25, 10), -2);
        assert_eq!(div_half_even(-35, 10), -4);
        assert_eq!(div_half_even(26, 10), 3);
        assert_eq!(div_half_even(-24, 10), -2);
        assert_eq!(div_half_even(5, 10), 0);
        assert_eq!(div_half_even(15, 10), 2);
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
        assert_eq!(
            m("USD 19.99")
                .times(Dec::parse("1.5").unwrap())
                .unwrap()
                .to_text(),
            "USD 29.98"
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
                        assert_eq!(part.units, 0);
                    }
                    assert!(part.units == 0 || part.units.signum() == units.signum());
                }
            }
            for n in 1..10 {
                let parts = whole.split(n).unwrap();
                assert_eq!(parts.iter().map(|p| p.units).sum::<i128>(), units);
                let most = parts.iter().map(|p| p.units.abs()).max().unwrap();
                let least = parts.iter().map(|p| p.units.abs()).min().unwrap();
                assert!(most - least <= 1);
            }
        }
        assert_eq!(
            texts(&m("USD 1").allocate(&[1, 2]).unwrap()),
            ["USD 0.33", "USD 0.67"]
        );
        assert!(m("USD 1").allocate(&[]).is_err());
        assert!(m("USD 1").allocate(&[0]).is_err());
        assert!(m("USD 1").allocate(&[2, -1]).is_err());
        assert!(m("USD 1").split(0).is_err());
        assert!(m("USD 1").split(MAX_PARTS + 1).is_err());
    }

    #[test]
    fn convert_rounds_half_even_into_the_target() {
        let rate = |t: &str| Dec::parse(t).unwrap();
        assert_eq!(
            m("USD 100")
                .convert("JPY", rate("151.235"))
                .unwrap()
                .to_text(),
            "JPY 15124"
        );
        assert_eq!(
            m("JPY 500")
                .convert("USD", rate("0.0065"))
                .unwrap()
                .to_text(),
            "USD 3.25"
        );
        assert_eq!(
            m("JPY 5").convert("KWD", rate("2")).unwrap().to_text(),
            "KWD 10.000"
        );
        assert!(m("USD 1").convert("EUR", rate("0")).is_err());
        assert!(m("USD 1").convert("XYZ", rate("1")).is_err());
    }
}
