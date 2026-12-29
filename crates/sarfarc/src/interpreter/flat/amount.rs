//! `decimal` and `money` in registers (v0.93).
//!
//! A register is 8 bytes, and a `decimal` is a coefficient of 128 bits with
//! its number of places. One whose coefficient fits in 59 bits is kept as that
//! coefficient with the places in the 5 bits below it, and an amount whose
//! minor units fit in 58 bits as those units with the currency's place in the
//! table in the 6 bits below: up to a quadrillion euros. Every register says
//! itself how many places or which currency it has, so nothing about them is a
//! guess: two currencies never meet in an addition here, and `1.50` stays
//! `1.50`.
//!
//! Each function answers what the operation in [`crate::decimal`] or
//! [`crate::money`] answers, or `None`: for an error, for a result that does
//! not fit in a register, and wherever the exact way would not fit in the
//! numbers used here. Then the ops do it. The tests below compare each of them
//! with those operations.

use std::cmp::Ordering;

use crate::ast::BinOp;
use crate::decimal::{Dec, Rounding, MAX_SCALE};
use crate::money::{Money, CURRENCIES};

/// The bits of the places of a `decimal`, and of the currency of an amount.
const SCALE_BITS: u32 = 5;
const SCALE: i64 = (1 << SCALE_BITS) - 1;
const CODE_BITS: u32 = 6;
const CODE: i64 = (1 << CODE_BITS) - 1;

const _: () = assert!(MAX_SCALE as i64 <= SCALE && CURRENCIES.len() as i64 <= CODE + 1);

/// The powers of ten that fit in an `i64`.
const POW10: [i64; 19] = {
    let mut powers = [1i64; 19];
    let mut i = 1;
    while i < 19 {
        powers[i] = powers[i - 1] * 10;
        i += 1;
    }
    powers
};

#[inline(always)]
fn pow10(n: u32) -> Option<i64> {
    POW10.get(n as usize).copied()
}

/// `n` above `low`, when it fits there.
#[inline(always)]
fn pack(n: i64, bits: u32, low: i64) -> Option<i64> {
    let cell = n << bits;
    (cell >> bits == n).then_some(cell | low)
}

#[inline(always)]
fn dec_cell(coeff: i64, scale: u32) -> Option<i64> {
    pack(coeff, SCALE_BITS, i64::from(scale))
}

#[inline(always)]
fn parts(cell: i64) -> (i64, u32) {
    (cell >> SCALE_BITS, (cell & SCALE) as u32)
}

#[inline(always)]
pub(super) fn of_dec(d: Dec) -> Option<i64> {
    let (coeff, scale) = (d.coeff, d.scale);
    if scale > MAX_SCALE {
        return None;
    }
    dec_cell(i64::try_from(coeff).ok()?, scale)
}

#[inline(always)]
pub(super) fn dec(cell: i64) -> Dec {
    let (coeff, scale) = parts(cell);
    Dec {
        coeff: i128::from(coeff),
        scale,
    }
}

#[inline(always)]
pub(super) fn of_money(m: Money) -> Option<i64> {
    let (units, at) = m.parts();
    pack(i64::try_from(units).ok()?, CODE_BITS, i64::from(at))
}

/// The amount in a register. One that no amount was put in is read as in the
/// first currency, which nothing does.
#[inline(always)]
pub(super) fn money(cell: i64) -> Money {
    Money::from_parts(i128::from(cell >> CODE_BITS), currency_of(cell))
}

/// The place in the table of the currency of an amount.
#[inline(always)]
pub(super) fn currency_of(cell: i64) -> u8 {
    (cell & CODE) as u8
}

/// `n / d` rounded as `rounding` says, for `d` above zero.
#[inline(always)]
fn rounded(n: i64, d: i64, rounding: Rounding) -> i64 {
    let (q, r) = (n / d, n % d);
    if r == 0 {
        return q;
    }
    // Below `2^63`, so twice it fits.
    let half = (r.unsigned_abs() * 2).cmp(&d.unsigned_abs());
    if !rounding.away_by(n < 0, half, q % 2 != 0) {
        q
    } else if n < 0 {
        q - 1
    } else {
        q + 1
    }
}

/// The same for a number of 128 bits.
#[inline(always)]
fn rounded_wide(n: i128, d: i64, rounding: Rounding) -> Option<i64> {
    match i64::try_from(n) {
        Ok(n) => Some(rounded(n, d, rounding)),
        Err(_) => i64::try_from(rounding.div(n, i128::from(d))?).ok(),
    }
}

/// `a + b`, or `a - b`.
#[inline(always)]
pub(super) fn dec_add(a: i64, b: i64) -> Option<i64> {
    if (a ^ b) & SCALE == 0 {
        // The places once.
        return a.checked_add(b & !SCALE);
    }
    let (a, b, scale) = aligned(a, b)?;
    dec_cell(a.checked_add(b)?, scale)
}

#[inline(always)]
pub(super) fn dec_sub(a: i64, b: i64) -> Option<i64> {
    if (a ^ b) & SCALE == 0 {
        return a.checked_sub(b & !SCALE);
    }
    let (a, b, scale) = aligned(a, b)?;
    dec_cell(a.checked_sub(b)?, scale)
}

/// Both written with the places of the one that has more.
#[inline(always)]
fn aligned(a: i64, b: i64) -> Option<(i64, i64, u32)> {
    let ((a, a_scale), (b, b_scale)) = (parts(a), parts(b));
    let scale = a_scale.max(b_scale);
    Some((
        a.checked_mul(pow10(scale - a_scale)?)?,
        b.checked_mul(pow10(scale - b_scale)?)?,
        scale,
    ))
}

#[inline(always)]
pub(super) fn dec_mul(a: i64, b: i64) -> Option<i64> {
    let ((a, a_scale), (b, b_scale)) = (parts(a), parts(b));
    let scale = a_scale + b_scale;
    // With more places the product is exact only when it ends in zeros.
    if scale > MAX_SCALE {
        return None;
    }
    dec_cell(a.checked_mul(b)?, scale)
}

/// The exact quotient, written without zeros at its end.
pub(super) fn dec_div(a: i64, b: i64) -> Option<i64> {
    let ((a, a_scale), (b, b_scale)) = (parts(a), parts(b));
    if b == 0 {
        return None;
    }
    // At 18 places, as the exact way does.
    let n = i128::from(a).checked_mul(10i128.checked_pow(b_scale + MAX_SCALE - a_scale)?)?;
    let d = i128::from(b);
    if n % d != 0 {
        return None;
    }
    let (mut q, mut scale) = (n / d, MAX_SCALE);
    while scale > 0 && q % 10 == 0 {
        // Whole numbers of 64 bits are divided much faster.
        if let Ok(mut small) = i64::try_from(q) {
            while scale > 0 && small % 10 == 0 {
                small /= 10;
                scale -= 1;
            }
            return dec_cell(small, scale);
        }
        q /= 10;
        scale -= 1;
    }
    dec_cell(i64::try_from(q).ok()?, scale)
}

pub(super) fn dec_rem(a: i64, b: i64) -> Option<i64> {
    let (a, b, scale) = aligned(a, b)?;
    dec_cell(a.checked_rem(b)?, scale)
}

#[inline(always)]
pub(super) fn dec_cmp(a: i64, b: i64) -> Ordering {
    if (a ^ b) & SCALE == 0 {
        return a.cmp(&b);
    }
    let ((a, a_scale), (b, b_scale)) = (parts(a), parts(b));
    let scale = a_scale.max(b_scale);
    // 59 bits and at most 18 places more: below 2^119.
    let at = |n: i64, from: u32| i128::from(n) * i128::from(pow10(scale - from).unwrap_or(1));
    at(a, a_scale).cmp(&at(b, b_scale))
}

/// The order of two amounts, in one currency.
#[inline(always)]
pub(super) fn money_cmp(a: i64, b: i64) -> Option<Ordering> {
    ((a ^ b) & CODE == 0).then(|| a.cmp(&b))
}

/// Whether two numbers in that order are as `op` says.
#[inline(always)]
pub(super) fn ordered(op: BinOp, order: Ordering) -> bool {
    match op {
        BinOp::Eq => order.is_eq(),
        BinOp::NotEq => order.is_ne(),
        BinOp::Lt => order.is_lt(),
        BinOp::LtEq => order.is_le(),
        BinOp::Gt => order.is_gt(),
        _ => order.is_ge(),
    }
}

#[inline(always)]
pub(super) fn money_add(a: i64, b: i64) -> Option<i64> {
    if (a ^ b) & CODE != 0 {
        return None;
    }
    a.checked_add(b & !CODE)
}

#[inline(always)]
pub(super) fn money_sub(a: i64, b: i64) -> Option<i64> {
    if (a ^ b) & CODE != 0 {
        return None;
    }
    a.checked_sub(b & !CODE)
}

/// An amount times an `int`.
#[inline(always)]
pub(super) fn money_times(m: i64, n: i64) -> Option<i64> {
    Some((m & !CODE).checked_mul(n)? | m & CODE)
}

/// `mul(m, by, rounding)`.
#[inline(always)]
pub(super) fn money_mul(m: i64, by: i64, rounding: Rounding) -> Option<i64> {
    let (coeff, scale) = parts(by);
    let d = pow10(scale)?;
    let units = m >> CODE_BITS;
    let units = match units.checked_mul(coeff) {
        Some(n) => rounded(n, d, rounding),
        None => rounded_wide(i128::from(units) * i128::from(coeff), d, rounding)?,
    };
    pack(units, CODE_BITS, m & CODE)
}

/// `div(m, by, rounding)`.
pub(super) fn money_div(m: i64, by: i64, rounding: Rounding) -> Option<i64> {
    let (coeff, scale) = parts(by);
    if coeff == 0 {
        return None;
    }
    let n = i128::from(m >> CODE_BITS) * i128::from(pow10(scale)?);
    // The divisor above zero, its sign on the other number.
    let n = if coeff < 0 { -n } else { n };
    let units = rounded_wide(n, coeff.checked_abs()?, rounding)?;
    pack(units, CODE_BITS, m & CODE)
}

/// `money(d, code)`, and with a rounding `money(d, code, rounding)`, for the
/// currency at `at`.
#[inline(always)]
pub(super) fn money_of(d: i64, at: u8, rounding: Option<Rounding>) -> Option<i64> {
    let (coeff, scale) = parts(d);
    let places = CURRENCIES.get(at as usize)?.places;
    let units = if scale == places {
        coeff
    } else if scale < places {
        coeff.checked_mul(pow10(places - scale)?)?
    } else {
        let step = pow10(scale - places)?;
        match rounding {
            Some(rounding) => rounded(coeff, step, rounding),
            None if coeff % step != 0 => return None,
            None => coeff / step,
        }
    };
    pack(units, CODE_BITS, i64::from(at))
}

/// `amount(m)`.
#[inline(always)]
pub(super) fn amount(m: i64) -> Option<i64> {
    let places = CURRENCIES.get(currency_of(m) as usize)?.places;
    dec_cell(m >> CODE_BITS, places)
}

/// `to_decimal(n)`.
#[inline(always)]
pub(super) fn dec_of_int(n: i64) -> Option<i64> {
    dec_cell(n, 0)
}

/// `round_to(d, places, rounding)`.
#[inline(always)]
pub(super) fn dec_round(d: i64, places: u8, rounding: Rounding) -> Option<i64> {
    let (coeff, scale) = parts(d);
    let places = u32::from(places);
    if places > MAX_SCALE {
        return None;
    }
    let coeff = if places >= scale {
        coeff.checked_mul(pow10(places - scale)?)?
    } else {
        rounded(coeff, pow10(scale - places)?, rounding)
    };
    dec_cell(coeff, places)
}

/// `round_to(m, places, rounding)` of an amount.
pub(super) fn money_round(m: i64, places: u8, rounding: Rounding) -> Option<i64> {
    let most = CURRENCIES.get(currency_of(m) as usize)?.places;
    let step = pow10(most.checked_sub(u32::from(places))?)?;
    let steps = rounded(m >> CODE_BITS, step, rounding);
    pack(steps.checked_mul(step)?, CODE_BITS, m & CODE)
}

/// `mul(a, b, places, rounding)` of two decimals.
pub(super) fn dec_mul_round(a: i64, b: i64, places: u8, rounding: Rounding) -> Option<i64> {
    let ((a, a_scale), (b, b_scale)) = (parts(a), parts(b));
    let (scale, places) = (a_scale + b_scale, u32::from(places));
    if places > MAX_SCALE {
        return None;
    }
    let coeff = if places >= scale {
        a.checked_mul(b)?.checked_mul(pow10(places - scale)?)?
    } else {
        let n = i128::from(a) * i128::from(b);
        rounded_wide(n, pow10(scale - places)?, rounding)?
    };
    dec_cell(coeff, places)
}

/// `div(a, b, places, rounding)` of two decimals.
pub(super) fn dec_div_round(a: i64, b: i64, places: u8, rounding: Rounding) -> Option<i64> {
    let ((a, a_scale), (b, b_scale)) = (parts(a), parts(b));
    let places = u32::from(places);
    if b == 0 || places > MAX_SCALE {
        return None;
    }
    // `a * 10^(b_scale + places) / (b * 10^a_scale)`, with the powers of ten
    // that both have taken out.
    let (n, d) = (i128::from(a), i128::from(b));
    let (n, d) = if b_scale + places >= a_scale {
        let up = 10i128.checked_pow(b_scale + places - a_scale)?;
        (n.checked_mul(up)?, d)
    } else {
        let up = 10i128.checked_pow(a_scale - b_scale - places)?;
        (n, d.checked_mul(up)?)
    };
    let coeff = match (i64::try_from(n), i64::try_from(d)) {
        (Ok(n), Ok(d)) if d > 0 => rounded(n, d, rounding),
        _ => i64::try_from(rounding.div(n, d)?).ok()?,
    };
    dec_cell(coeff, places)
}

/// `prorate(m, part, whole, rounding)` of two `int`s.
pub(super) fn prorate(m: i64, part: i64, whole: i64, rounding: Rounding) -> Option<i64> {
    let n = i128::from(m >> CODE_BITS).checked_mul(i128::from(part))?;
    let units = i64::try_from(rounding.div(n, i128::from(whole))?).ok()?;
    pack(units, CODE_BITS, m & CODE)
}

/// Turn the sign, of a `decimal` and of an amount.
#[inline(always)]
pub(super) fn dec_neg(d: i64) -> Option<i64> {
    Some((d & !SCALE).checked_neg()? | d & SCALE)
}

#[inline(always)]
pub(super) fn money_neg(m: i64) -> Option<i64> {
    Some((m & !CODE).checked_neg()? | m & CODE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::money::find_currency;

    /// Numbers of every size, more of them at the ends.
    struct Numbers(u64);

    impl Numbers {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ z >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ z >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ z >> 31
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }

        fn int(&mut self) -> i64 {
            let n = self.next() as i64 >> self.below(64);
            let near = self.below(5) as i64 - 2;
            match self.below(8) {
                0 => near,
                1 => (1i64 << self.below(62)).wrapping_add(near),
                2 => (1i64 << self.below(62)).wrapping_add(near).wrapping_neg(),
                3 => POW10[self.below(19) as usize].wrapping_add(near),
                4 => n / 1000 * 1000 + 500,
                5 => i64::MAX - self.below(3) as i64,
                6 => i64::MIN + self.below(3) as i64,
                _ => n,
            }
        }

        fn dec(&mut self) -> (i64, Dec) {
            loop {
                let d = Dec {
                    coeff: i128::from(self.int()),
                    scale: self.below(19) as u32,
                };
                if let Some(cell) = of_dec(d) {
                    assert_eq!(dec(cell), d);
                    return (cell, d);
                }
            }
        }

        fn money(&mut self) -> (i64, Money) {
            loop {
                let at = [30, 31, 31, 31, 16, 18][self.below(6) as usize];
                let m = Money::from_parts(i128::from(self.int()), at);
                if let Some(cell) = of_money(m) {
                    assert_eq!(money(cell), m);
                    return (cell, m);
                }
            }
        }

        fn rounding(&mut self) -> Rounding {
            Rounding::ALL[self.below(7) as usize]
        }
    }

    /// What is found is what the exact way finds. `fits` says whether that
    /// fits in a register: most of what fits must be found.
    #[derive(Default)]
    struct Tally {
        found: u32,
        missed: u32,
    }

    impl Tally {
        #[track_caller]
        fn see(&mut self, cell: Option<i64>, exact: Option<i64>) {
            match cell {
                Some(_) => {
                    assert_eq!(cell, exact);
                    self.found += 1;
                }
                None => self.missed += u32::from(exact.is_some()),
            }
        }

        #[track_caller]
        fn mostly(&self) {
            assert!(self.found > 20 * self.missed, "{self:?}");
            assert!(self.found > 1000, "{self:?}");
        }
    }

    impl std::fmt::Debug for Tally {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "{} found, {} missed", self.found, self.missed)
        }
    }

    const ROUNDS: usize = 200_000;

    #[test]
    fn decimals_as_the_exact_ones() {
        let mut numbers = Numbers(1);
        let mut tallies: [Tally; 8] = Default::default();
        for _ in 0..ROUNDS {
            let ((a, x), (b, y)) = (numbers.dec(), numbers.dec());
            let to = |d: Result<Dec, _>| d.ok().and_then(of_dec);
            let r = numbers.rounding();
            let places = numbers.below(20) as u8;
            let at = u32::from(places);
            let kept = |d| (at <= MAX_SCALE).then_some(d).flatten();
            tallies[0].see(dec_add(a, b), to(x.checked_add(y)));
            tallies[1].see(dec_sub(a, b), to(x.checked_sub(y)));
            tallies[2].see(dec_mul(a, b), to(x.checked_mul(y)));
            tallies[3].see(dec_div(a, b), to(x.checked_div(y)));
            tallies[4].see(dec_rem(a, b), to(x.checked_rem(y)));
            tallies[5].see(
                dec_round(a, places, r),
                kept(to(x.round_to_with(at.min(18), r))),
            );
            tallies[6].see(
                dec_mul_round(a, b, places, r),
                kept(to(x.mul_rounded(y, at.min(18), r))),
            );
            tallies[7].see(
                dec_div_round(a, b, places, r),
                kept(to(x.div_rounded(y, at.min(18), r))),
            );
            assert_eq!(dec_cmp(a, b), x.compare(y));
            assert_eq!(dec_neg(a), to(x.checked_neg()));
            let n = numbers.int();
            assert_eq!(dec_of_int(n), of_dec(Dec::from_int(n)));
        }
        for tally in &tallies[..2] {
            tally.mostly();
        }
        for tally in &tallies {
            assert!(tally.found > 1000, "{tallies:?}");
        }
    }

    #[test]
    fn amounts_as_the_exact_ones() {
        let mut numbers = Numbers(2);
        let mut tallies: [Tally; 9] = Default::default();
        for _ in 0..ROUNDS {
            let ((a, x), (b, y), (d, z)) = (numbers.money(), numbers.money(), numbers.dec());
            let to = |m: Result<Money, _>| m.ok().and_then(of_money);
            let (r, n, whole) = (numbers.rounding(), numbers.int(), numbers.int());
            let places = numbers.below(5) as u8;
            let at = [30u8, 31, 16, 18][numbers.below(4) as usize];
            let code = CURRENCIES[at as usize].code;
            assert_eq!(find_currency(code), Some(&CURRENCIES[at as usize]));
            tallies[0].see(money_add(a, b), to(x.checked_add(y)));
            tallies[1].see(money_sub(a, b), to(x.checked_sub(y)));
            tallies[2].see(money_times(a, n), to(x.times_int(n)));
            tallies[3].see(money_mul(a, d, r), to(x.times(z, r)));
            tallies[4].see(money_div(a, d, r), to(x.divided_by(z, r)));
            tallies[5].see(money_of(d, at, None), to(Money::new(z, code)));
            tallies[6].see(money_of(d, at, Some(r)), to(Money::rounded(z, code, r)));
            tallies[7].see(
                money_round(a, places, r),
                to(x.round_to(i64::from(places), r)),
            );
            tallies[8].see(prorate(a, n, whole, r), to(x.prorate(n, whole, r)));
            assert_eq!(money_cmp(a, b), x.compare(y).ok());
            assert_eq!(money_neg(a), to(x.checked_neg()));
            assert_eq!(amount(a), of_dec(x.amount()));
            assert_eq!(currency_of(a), x.parts().1);
        }
        for tally in &tallies[..3] {
            tally.mostly();
        }
        for tally in &tallies {
            assert!(tally.found > 1000, "{tallies:?}");
        }
    }
}
