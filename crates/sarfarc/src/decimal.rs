//! Exact decimal numbers (v0.30): `coeff / 10^scale` with an `i128`
//! coefficient and at most [`MAX_SCALE`] places. Addition, subtraction,
//! and remainder are exact. Since v0.71 so are multiplication and
//! division: a product or quotient that would need more than
//! [`MAX_SCALE`] places is [`DecError::Inexact`] (before v0.71 a product
//! rounded half away from zero to 18 places without a word), and
//! [`Dec::mul_rounded`] and [`Dec::div_rounded`] are the product and the
//! quotient rounded once, the way their caller names. Every operation
//! is checked: a result that does not fit is an error, never a wrapped or
//! rounded value.

use std::cmp::Ordering;

/// Most places after the point a `decimal` keeps.
pub const MAX_SCALE: u32 = 18;

/// A decimal number. The scale is part of the value as written (`1.50` has
/// scale 2) and is kept by `+`, `-`, and `*`; `==` and `<` compare numbers,
/// so `1.50 == 1.5`. Derived `PartialEq` is structural and is only used to
/// compare syntax trees.
///
/// Laid out for 8-byte places (v0.83), so that a run-time value that holds
/// one takes 32 bytes and not 48. Its fields are read by copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C, packed(8))]
pub struct Dec {
    pub coeff: i128,
    pub scale: u32,
}

/// Why an operation has no `decimal` result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecError {
    Overflow,
    DivByZero,
    /// The exact result needs more than [`MAX_SCALE`] places (v0.71).
    Inexact,
}

type DecResult = Result<Dec, DecError>;

fn pow10(n: u32) -> Option<i128> {
    10i128.checked_pow(n)
}

/// `coeff` at scale `from`, written at the larger scale `to`.
fn rescale(coeff: i128, from: u32, to: u32) -> Result<i128, DecError> {
    pow10(to - from)
        .and_then(|p| coeff.checked_mul(p))
        .ok_or(DecError::Overflow)
}

/// How a number that falls between two steps is rounded (v0.70): the
/// variants of the prelude's `Rounding` enum, with the meanings of the
/// modes of Python's `decimal` module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    /// To the nearest; a tie goes away from zero. The commercial rule.
    HalfUp,
    /// To the nearest; a tie goes to the even neighbor. Banker's rounding.
    HalfEven,
    /// To the nearest; a tie goes toward zero.
    HalfDown,
    /// Away from zero.
    Up,
    /// Toward zero.
    Down,
    /// Toward negative infinity.
    Floor,
    /// Toward positive infinity.
    Ceiling,
}

impl Rounding {
    /// Every rounding, in the order the prelude declares them.
    pub const ALL: [Rounding; 7] = [
        Rounding::HalfUp,
        Rounding::HalfEven,
        Rounding::HalfDown,
        Rounding::Up,
        Rounding::Down,
        Rounding::Floor,
        Rounding::Ceiling,
    ];

    /// The variant's name in the prelude.
    pub fn name(self) -> &'static str {
        match self {
            Rounding::HalfUp => "HalfUp",
            Rounding::HalfEven => "HalfEven",
            Rounding::HalfDown => "HalfDown",
            Rounding::Up => "Up",
            Rounding::Down => "Down",
            Rounding::Floor => "Floor",
            Rounding::Ceiling => "Ceiling",
        }
    }

    pub fn from_name(name: &str) -> Option<Rounding> {
        Rounding::ALL.into_iter().find(|r| r.name() == name)
    }

    /// The whole number `n / d` rounds to, for any `d` but zero. `None`
    /// when `d` is zero or the result does not fit.
    pub fn div(self, n: i128, d: i128) -> Option<i128> {
        if d == 0 {
            return None;
        }
        let q = n.checked_div(d)?;
        let r = n.checked_rem(d)?;
        if r == 0 {
            return Some(q);
        }
        // The exact quotient is not whole, so it has a sign, and `q` is
        // the neighbor nearer zero.
        let negative = (n < 0) != (d < 0);
        let away = self.away(negative, r.unsigned_abs(), d.unsigned_abs(), q % 2 != 0);
        if !away {
            Some(q)
        } else if negative {
            q.checked_sub(1)
        } else {
            q.checked_add(1)
        }
    }
}

impl Rounding {
    /// Whether a quotient that is not whole goes to the neighbor away
    /// from zero: `negative` is its sign, `r` the remainder and `d` the
    /// divisor in size (`0 < r < d`), and `odd` whether the neighbor
    /// nearer zero is odd.
    fn away(self, negative: bool, r: u128, d: u128, odd: bool) -> bool {
        // `r` is below `d`, which fits in an `i128`, so twice it fits in
        // a `u128`.
        self.away_by(negative, (r * 2).cmp(&d), odd)
    }

    /// [`Rounding::away`] with the remainder already compared with half
    /// the divisor.
    pub(crate) fn away_by(self, negative: bool, half: Ordering, odd: bool) -> bool {
        match self {
            Rounding::Up => true,
            Rounding::Down => false,
            Rounding::Floor => negative,
            Rounding::Ceiling => !negative,
            Rounding::HalfUp => half != Ordering::Less,
            Rounding::HalfDown => half == Ordering::Greater,
            Rounding::HalfEven => match half {
                Ordering::Greater => true,
                Ordering::Equal => odd,
                Ordering::Less => false,
            },
        }
    }
}

/// `n / d` rounded half away from zero, for `d > 0`.
fn div_round(n: i128, d: i128) -> i128 {
    let q = n / d;
    let r = n % d;
    if r.unsigned_abs() * 2 >= d.unsigned_abs() {
        q + n.signum()
    } else {
        q
    }
}

impl Dec {
    pub fn from_int(n: i64) -> Dec {
        Dec {
            coeff: i128::from(n),
            scale: 0,
        }
    }

    /// Digits with an optional `.digits`, no sign: a literal's text.
    pub fn parse_unsigned(text: &str) -> Result<Dec, &'static str> {
        let (whole, frac) = match text.split_once('.') {
            Some((whole, frac)) => (whole, frac),
            None => (text, ""),
        };
        let ok = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if !ok(whole) || (text.contains('.') && !ok(frac)) {
            return Err("is not a decimal number");
        }
        let scale = frac.len() as u32;
        if scale > MAX_SCALE {
            return Err("has more than 18 places after the point");
        }
        let coeff = format!("{whole}{frac}")
            .parse::<i128>()
            .map_err(|_| "is too large for a decimal")?;
        Ok(Dec { coeff, scale })
    }

    /// An optional `-`, then [`Dec::parse_unsigned`].
    pub fn parse(text: &str) -> Result<Dec, &'static str> {
        match text.strip_prefix('-') {
            Some(rest) => {
                let d = Dec::parse_unsigned(rest)?;
                Ok(Dec {
                    coeff: -d.coeff,
                    scale: d.scale,
                })
            }
            None => Dec::parse_unsigned(text),
        }
    }

    fn aligned(self, other: Dec) -> Result<(i128, i128, u32), DecError> {
        let scale = self.scale.max(other.scale);
        Ok((
            rescale(self.coeff, self.scale, scale)?,
            rescale(other.coeff, other.scale, scale)?,
            scale,
        ))
    }

    /// The two magnitudes at the larger scale, in 256 bits (v0.71): the
    /// operand with fewer places may not fit in an `i128` written with
    /// more, while the result does.
    fn wide_aligned(self, other: Dec) -> (U256, U256, u32) {
        let scale = self.scale.max(other.scale);
        let at = |d: Dec| U256::product(d.coeff.unsigned_abs(), pow10_u(scale - d.scale));
        (at(self), at(other), scale)
    }

    pub fn checked_add(self, other: Dec) -> DecResult {
        self.sum(other, other.coeff < 0)
    }

    /// `-other` may not fit (the smallest coefficient), so the sign is
    /// turned on the magnitude.
    pub fn checked_sub(self, other: Dec) -> DecResult {
        self.sum(other, other.coeff > 0)
    }

    /// `self` plus the magnitude of `other` with the sign `other_negative`,
    /// in 256 bits (v0.71).
    fn sum(self, other: Dec, other_negative: bool) -> DecResult {
        let (a, b, scale) = self.wide_aligned(other);
        let negative = self.coeff < 0;
        let (negative, n) = if negative == other_negative {
            (negative, a.wrapping_add(b))
        } else if a >= b {
            (negative, a.wrapping_sub(b))
        } else {
            (other_negative, b.wrapping_sub(a))
        };
        Ok(Dec {
            coeff: signed(negative, n)?,
            scale,
        })
    }

    /// The places add up. Beyond [`MAX_SCALE`] the product is kept only
    /// when the places past it are zeros; otherwise it is
    /// [`DecError::Inexact`] (v0.71: before, it was rounded half away from
    /// zero without a word). The product of the coefficients is formed in
    /// 256 bits, so only a result that does not fit is an overflow.
    pub fn checked_mul(self, other: Dec) -> DecResult {
        let negative = (self.coeff < 0) != (other.coeff < 0);
        let mut n = U256::product(self.coeff.unsigned_abs(), other.coeff.unsigned_abs());
        let mut scale = self.scale + other.scale;
        if scale > MAX_SCALE {
            let (q, r) = n.div_rem(U256::from(pow10_u(scale - MAX_SCALE)));
            if !r.is_zero() {
                return Err(DecError::Inexact);
            }
            n = q;
            scale = MAX_SCALE;
        }
        Ok(Dec {
            coeff: signed(negative, n)?,
            scale,
        })
    }

    /// The exact quotient, written without trailing zeros: `1 / 4` is
    /// `0.25`. A quotient that needs more than [`MAX_SCALE`] places, such
    /// as `10 / 3`, is [`DecError::Inexact`] (v0.71: before, it was
    /// rounded to 18 places). `/` only reaches here with a divisor the
    /// checker knows is exact in general; [`Dec::div_rounded`] is the
    /// quotient that rounds.
    pub fn checked_div(self, other: Dec) -> DecResult {
        let (negative, n, d) = self.quotient_parts(other, MAX_SCALE)?;
        let (mut q, r) = n.div_rem(d);
        if !r.is_zero() {
            return Err(DecError::Inexact);
        }
        let mut scale = MAX_SCALE;
        let ten = U256::from(10);
        while scale > 0 {
            let (next, digit) = q.div_rem(ten);
            if !digit.is_zero() {
                break;
            }
            q = next;
            scale -= 1;
        }
        Ok(Dec {
            coeff: signed(negative, q)?,
            scale,
        })
    }

    /// The exact product rounded once to `places` places, at most
    /// [`MAX_SCALE`], as `rounding` says (v0.71): `mul(a, b, places, r)`.
    /// The product of the coefficients is formed whole, in 256 bits,
    /// before its one rounding.
    pub fn mul_rounded(self, other: Dec, places: u32, rounding: Rounding) -> DecResult {
        let negative = (self.coeff < 0) != (other.coeff < 0);
        let n = U256::product(self.coeff.unsigned_abs(), other.coeff.unsigned_abs());
        let scale = self.scale + other.scale;
        let coeff = if places >= scale {
            let n = n
                .checked_mul(pow10_u(places - scale))
                .ok_or(DecError::Overflow)?;
            signed(negative, n)?
        } else {
            rounded_quotient(negative, n, U256::from(pow10_u(scale - places)), rounding)?
        };
        Ok(Dec {
            coeff,
            scale: places,
        })
    }

    /// The exact quotient rounded once to `places` places, at most
    /// [`MAX_SCALE`], as `rounding` says (v0.71): `div(a, b, places, r)`.
    /// The result has exactly `places` places, as [`Dec::round_to`] pads.
    pub fn div_rounded(self, other: Dec, places: u32, rounding: Rounding) -> DecResult {
        let (negative, n, d) = self.quotient_parts(other, places)?;
        Ok(Dec {
            coeff: rounded_quotient(negative, n, d, rounding)?,
            scale: places,
        })
    }

    /// `self / other` as whole numbers `n / d` in units of `10^-places`:
    /// `a * 10^(other.scale + places) / (b * 10^self.scale)`, in 256 bits,
    /// so no scale is aligned in an `i128` first.
    fn quotient_parts(self, other: Dec, places: u32) -> Result<(bool, U256, U256), DecError> {
        if other.coeff == 0 {
            return Err(DecError::DivByZero);
        }
        let negative = (self.coeff < 0) != (other.coeff < 0);
        let n = U256::product(self.coeff.unsigned_abs(), pow10_u(other.scale + places));
        let d = U256::product(other.coeff.unsigned_abs(), pow10_u(self.scale));
        Ok((negative, n, d))
    }

    /// Whether every digit of `coeff` (as a whole number, sign left out)
    /// is made of the primes 2 and 5 only, and it is not zero: a divisor
    /// whose quotients always end (v0.71), such as `100`, `4`, `0.5`,
    /// `2.5`, `0.25`, or `1.6`. Dividing by it multiplies by a power of
    /// ten and then by such a number, so the exact quotient has finitely
    /// many places.
    pub fn is_exact_divisor(self) -> bool {
        let mut n = self.coeff.unsigned_abs();
        if n == 0 {
            return false;
        }
        while n % 2 == 0 {
            n /= 2;
        }
        while n % 5 == 0 {
            n /= 5;
        }
        n == 1
    }

    /// Takes the sign of the dividend, like `%` on `int`s.
    pub fn checked_rem(self, other: Dec) -> DecResult {
        if other.coeff == 0 {
            return Err(DecError::DivByZero);
        }
        // In 256 bits (v0.71): the remainder is below the divisor, but the
        // operands written at one scale may not fit in an `i128`.
        let (a, b, scale) = self.wide_aligned(other);
        let (_, r) = a.div_rem(b);
        Ok(Dec {
            coeff: signed(self.coeff < 0, r)?,
            scale,
        })
    }

    pub fn checked_neg(self) -> DecResult {
        let coeff = self.coeff.checked_neg().ok_or(DecError::Overflow)?;
        Ok(Dec {
            coeff,
            scale: self.scale,
        })
    }

    pub fn abs(self) -> DecResult {
        if self.coeff < 0 {
            self.checked_neg()
        } else {
            Ok(self)
        }
    }

    /// Exactly `places` places: rounded half away from zero, or padded.
    pub fn round_to(self, places: u32) -> DecResult {
        if places >= self.scale {
            let coeff = rescale(self.coeff, self.scale, places)?;
            return Ok(Dec {
                coeff,
                scale: places,
            });
        }
        let p = pow10(self.scale - places).ok_or(DecError::Overflow)?;
        Ok(Dec {
            coeff: div_round(self.coeff, p),
            scale: places,
        })
    }

    /// [`Dec::round_to`] with the rounding named (v0.70).
    pub fn round_to_with(self, places: u32, rounding: Rounding) -> DecResult {
        if places >= self.scale {
            return self.round_to(places);
        }
        let p = pow10(self.scale - places).ok_or(DecError::Overflow)?;
        let coeff = rounding.div(self.coeff, p).ok_or(DecError::Overflow)?;
        Ok(Dec {
            coeff,
            scale: places,
        })
    }

    /// This number and `other` as whole numbers of one unit, the smaller
    /// of their two (v0.70): `1.5` and `0.25` are `150` and `25`.
    pub fn aligned_coeffs(self, other: Dec) -> Result<(i128, i128), DecError> {
        let (a, b, _) = self.aligned(other)?;
        Ok((a, b))
    }

    /// -1, 0, or 1 (v0.70).
    pub fn signum(self) -> i64 {
        self.coeff.signum() as i64
    }

    /// The whole part, toward zero.
    pub fn trunc(self) -> i128 {
        match pow10(self.scale) {
            Some(p) => self.coeff / p,
            None => 0,
        }
    }

    /// The nearest `float`.
    pub fn to_f64(self) -> f64 {
        self.to_text().parse().unwrap_or(0.0)
    }

    /// Numeric order, whatever the scales. Never overflows: whole parts are
    /// compared first, then fractions at [`MAX_SCALE`] places.
    pub fn compare(self, other: Dec) -> Ordering {
        let whole = |d: Dec| d.trunc();
        let frac = |d: Dec| {
            let p = pow10(d.scale).unwrap_or(1);
            let f = d.coeff % p;
            f * pow10(MAX_SCALE - d.scale).unwrap_or(1)
        };
        whole(self)
            .cmp(&whole(other))
            .then_with(|| frac(self).cmp(&frac(other)))
    }

    /// `19.99`, `-0.50`, `7`: every place the value has, and no suffix.
    pub fn to_text(self) -> String {
        let sign = if self.coeff < 0 { "-" } else { "" };
        let magnitude = self.coeff.unsigned_abs();
        if self.scale == 0 {
            return format!("{sign}{magnitude}");
        }
        let p = 10u128.pow(self.scale);
        let width = self.scale as usize;
        format!("{sign}{}.{:0width$}", magnitude / p, magnitude % p)
    }
}

/// `10^n` for `n` up to 38, as a `u128`.
fn pow10_u(n: u32) -> u128 {
    10u128.pow(n)
}

/// A magnitude with a sign as an `i128`: `2^127` only when negative.
fn signed(negative: bool, n: U256) -> Result<i128, DecError> {
    let n = n.to_u128().ok_or(DecError::Overflow)?;
    let value = if negative {
        0i128.checked_sub_unsigned(n)
    } else {
        i128::try_from(n).ok()
    };
    value.ok_or(DecError::Overflow)
}

/// `n / d` with the sign `negative`, rounded once to a whole number as
/// `rounding` says (v0.71). Every rounding of a `decimal` or of `money`
/// that divides goes through here, with `n` and `d` in 256 bits, so an
/// intermediate never overflows when the result fits.
pub(crate) fn rounded_quotient(
    negative: bool,
    n: U256,
    d: U256,
    rounding: Rounding,
) -> Result<i128, DecError> {
    if d.is_zero() {
        return Err(DecError::DivByZero);
    }
    let (q, r) = n.div_rem(d);
    let mut q = q.to_u128().ok_or(DecError::Overflow)?;
    if !r.is_zero() {
        // `r < d`, so `d - r` does not wrap; `r` against `d - r` is twice
        // `r` against `d`.
        let half = r.cmp(&d.wrapping_sub(r));
        if rounding.away_by(negative, half, q % 2 != 0) {
            q = q.checked_add(1).ok_or(DecError::Overflow)?;
        }
    }
    signed(negative, U256::from(q))
}

/// A whole number of 256 bits, for the products and the scaled operands
/// of the roundings (v0.71): two `i128` coefficients and a power of ten up
/// to `10^36` always fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct U256 {
    hi: u128,
    lo: u128,
}

impl U256 {
    pub(crate) const fn from(n: u128) -> U256 {
        U256 { hi: 0, lo: n }
    }

    /// `a * b`, whole.
    pub(crate) fn product(a: u128, b: u128) -> U256 {
        const LOW: u128 = u64::MAX as u128;
        let (a1, a0) = (a >> 64, a & LOW);
        let (b1, b0) = (b >> 64, b & LOW);
        let (p00, p01, p10, p11) = (a0 * b0, a0 * b1, a1 * b0, a1 * b1);
        // Each part is below 2^64, so the sum is below 2^66.
        let mid = (p00 >> 64) + (p01 & LOW) + (p10 & LOW);
        U256 {
            hi: p11 + (p01 >> 64) + (p10 >> 64) + (mid >> 64),
            lo: (p00 & LOW) | (mid << 64),
        }
    }

    /// `self * b`, or `None` past 256 bits.
    pub(crate) fn checked_mul(self, b: u128) -> Option<U256> {
        let low = U256::product(self.lo, b);
        let high = U256::product(self.hi, b);
        if high.hi != 0 {
            return None;
        }
        Some(U256 {
            hi: low.hi.checked_add(high.lo)?,
            lo: low.lo,
        })
    }

    pub(crate) fn is_zero(self) -> bool {
        self.hi == 0 && self.lo == 0
    }

    pub(crate) fn to_u128(self) -> Option<u128> {
        (self.hi == 0).then_some(self.lo)
    }

    /// `self + other`; the callers' sums are far below 2^256.
    fn wrapping_add(self, other: U256) -> U256 {
        let (lo, carry) = self.lo.overflowing_add(other.lo);
        U256 {
            hi: self
                .hi
                .wrapping_add(other.hi)
                .wrapping_add(u128::from(carry)),
            lo,
        }
    }

    fn wrapping_sub(self, other: U256) -> U256 {
        let (lo, borrow) = self.lo.overflowing_sub(other.lo);
        U256 {
            hi: self
                .hi
                .wrapping_sub(other.hi)
                .wrapping_sub(u128::from(borrow)),
            lo,
        }
    }

    /// The quotient and the remainder, for `d` not zero: bit by bit,
    /// unless both fit in a `u128`.
    pub(crate) fn div_rem(self, d: U256) -> (U256, U256) {
        if self.hi == 0 && d.hi == 0 {
            return (U256::from(self.lo / d.lo), U256::from(self.lo % d.lo));
        }
        let mut q = U256::from(0);
        let mut r = U256::from(0);
        for i in (0..256).rev() {
            let bit = if i >= 128 {
                (self.hi >> (i - 128)) & 1
            } else {
                (self.lo >> i) & 1
            };
            // `r < d`, so the shift loses at most the top bit, and then
            // `r` is above `d`.
            let carry = r.hi >> 127 != 0;
            r = U256 {
                hi: (r.hi << 1) | (r.lo >> 127),
                lo: (r.lo << 1) | bit,
            };
            if carry || r >= d {
                r = r.wrapping_sub(d);
                if i >= 128 {
                    q.hi |= 1 << (i - 128);
                } else {
                    q.lo |= 1 << i;
                }
            }
        }
        (q, r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Dec {
        Dec::parse(text).unwrap()
    }

    #[test]
    fn exact_arithmetic_and_text() {
        assert_eq!(d("0.1").checked_add(d("0.2")).unwrap().to_text(), "0.3");
        assert_eq!(d("19.99").checked_mul(d("3")).unwrap().to_text(), "59.97");
        assert_eq!(d("2").checked_div(d("3")), Err(DecError::Inexact));
        assert_eq!(d("1").checked_div(d("4")).unwrap().to_text(), "0.25");
        assert_eq!(
            d("2")
                .div_rounded(d("3"), 18, Rounding::HalfUp)
                .unwrap()
                .to_text(),
            "0.666666666666666667"
        );
        assert_eq!(d("-7.5").checked_rem(d("2")).unwrap().to_text(), "-1.5");
        assert_eq!(d("-0.05").to_text(), "-0.05");
        assert_eq!(d("2.345").round_to(2).unwrap().to_text(), "2.35");
        assert_eq!(d("-2.345").round_to(2).unwrap().to_text(), "-2.35");
    }

    #[test]
    fn each_rounding_does_what_its_name_says() {
        use Rounding::*;
        // 2.5, 3.5, 2.4, 2.6, and their negatives, as tenths over 10.
        // Columns: HalfUp, HalfEven, HalfDown, Up, Down, Floor, Ceiling.
        let table: [(i128, [i128; 7]); 10] = [
            (25, [3, 2, 2, 3, 2, 2, 3]),
            (35, [4, 4, 3, 4, 3, 3, 4]),
            (24, [2, 2, 2, 3, 2, 2, 3]),
            (26, [3, 3, 3, 3, 2, 2, 3]),
            (-25, [-3, -2, -2, -3, -2, -3, -2]),
            (-35, [-4, -4, -3, -4, -3, -4, -3]),
            (-24, [-2, -2, -2, -3, -2, -3, -2]),
            (-26, [-3, -3, -3, -3, -2, -3, -2]),
            (20, [2, 2, 2, 2, 2, 2, 2]),
            (-5, [-1, 0, 0, -1, 0, -1, 0]),
        ];
        for (n, expected) in table {
            for (rounding, want) in Rounding::ALL.into_iter().zip(expected) {
                assert_eq!(rounding.div(n, 10), Some(want), "{n} {rounding:?}");
                // A negative divisor: the same quotient with the sign turned.
                assert_eq!(rounding.div(-n, -10), Some(want), "{n} {rounding:?}");
            }
        }
        assert_eq!(HalfUp.div(1, 0), None);
        assert_eq!(Down.div(i128::MIN, -1), None);
        assert_eq!(Up.div(i128::MAX, 2), Some(i128::MAX / 2 + 1));
        assert_eq!(Floor.div(i128::MIN + 1, 2), Some(i128::MIN / 2));
        // The largest remainder there is does not overflow the comparison.
        assert_eq!(HalfUp.div(i128::MAX - 1, i128::MAX), Some(1));
        assert_eq!(HalfUp.div(i128::MIN + 2, i128::MIN), Some(1));
        assert_eq!(Ceiling.div(i128::MAX, 1), Some(i128::MAX));
        for rounding in Rounding::ALL {
            assert_eq!(Rounding::from_name(rounding.name()), Some(rounding));
        }
        assert_eq!(Rounding::from_name("halfup"), None);
    }

    #[test]
    fn round_to_with_a_rounding() {
        let r = |text: &str, places, rounding| {
            d(text).round_to_with(places, rounding).unwrap().to_text()
        };
        assert_eq!(r("2.345", 2, Rounding::HalfUp), "2.35");
        assert_eq!(r("2.345", 2, Rounding::HalfEven), "2.34");
        assert_eq!(r("2.355", 2, Rounding::HalfEven), "2.36");
        assert_eq!(r("-2.345", 2, Rounding::Floor), "-2.35");
        assert_eq!(r("-2.345", 2, Rounding::Ceiling), "-2.34");
        assert_eq!(r("-0.001", 2, Rounding::Down), "0.00");
        assert_eq!(r("1.5", 3, Rounding::Up), "1.500");
        assert_eq!(d("1.50").aligned_coeffs(d("0.025")), Ok((1500, 25)));
        assert_eq!(d("-0.00").signum(), 0);
        assert_eq!(d("-0.01").signum(), -1);
        assert_eq!(d("7").signum(), 1);
    }

    #[test]
    fn exact_divisors_have_no_prime_factor_but_2_and_5() {
        for yes in [
            "100", "1000", "4", "0.5", "2.5", "0.25", "1.6", "1", "1024", "-8",
        ] {
            assert!(d(yes).is_exact_divisor(), "{yes}");
        }
        for no in ["0", "0.00", "3", "1200", "0.3", "7", "36500", "1.1", "-6"] {
            assert!(!d(no).is_exact_divisor(), "{no}");
        }
    }

    #[test]
    fn div_rounded_rounds_the_exact_quotient_once() {
        let q = |a: &str, b: &str, places, r| d(a).div_rounded(d(b), places, r).unwrap().to_text();
        assert_eq!(q("1", "8", 2, Rounding::HalfUp), "0.13");
        assert_eq!(q("1", "8", 2, Rounding::HalfEven), "0.12");
        assert_eq!(q("-1", "8", 2, Rounding::Floor), "-0.13");
        assert_eq!(q("-1", "8", 2, Rounding::Ceiling), "-0.12");
        assert_eq!(q("1", "4", 4, Rounding::Up), "0.2500");
        // No second rounding: 0.4999...95 is below the half.
        assert_eq!(q("0.999999999999999999", "2", 0, Rounding::HalfUp), "0");
        assert_eq!(q("24301.50", "1200", 3, Rounding::HalfUp), "20.251");
        // A divisor near 2^127 does not overflow the long division.
        let big = "170141183460469231731687303715884105.727";
        let less = "170141183460469231731687303715884105.726";
        assert_eq!(q(less, big, 2, Rounding::HalfUp), "1.00");
        assert_eq!(q(less, big, 18, Rounding::Down), "0.999999999999999999");
    }

    #[test]
    fn comparison_ignores_scale() {
        assert_eq!(d("1.50").compare(d("1.5")), Ordering::Equal);
        assert_eq!(d("-0.5").compare(d("0")), Ordering::Less);
        assert_eq!(d("-1.2").compare(d("-0.5")), Ordering::Less);
        assert_eq!(
            d("123456789.123").compare(d("123456789.12")),
            Ordering::Greater
        );
    }

    #[test]
    fn overflow_and_zero_are_errors() {
        let big = d("100000000000000000000");
        assert_eq!(
            big.checked_mul(big).and_then(|x| x.checked_mul(big)),
            Err(DecError::Overflow)
        );
        assert_eq!(d("1").checked_div(d("0.00")), Err(DecError::DivByZero));
        assert_eq!(
            d("1").div_rounded(d("0"), 2, Rounding::Up),
            Err(DecError::DivByZero)
        );
        // v0.71: past 18 places, a product or quotient stops.
        assert_eq!(
            d("0.0000000001").checked_mul(d("0.0000000003")),
            Err(DecError::Inexact)
        );
        assert_eq!(
            d("0.5000000000").checked_mul(d("0.5000000000")),
            Ok(Dec {
                coeff: 250_000_000_000_000_000,
                scale: 18
            })
        );
        assert_eq!(
            d("0.000000000000000001").checked_div(d("4")),
            Err(DecError::Inexact)
        );
        assert!(Dec::parse("0.1234567890123456789").is_err());
    }
}
