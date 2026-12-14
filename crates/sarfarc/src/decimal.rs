//! Exact decimal numbers (v0.30): `coeff / 10^scale` with an `i128`
//! coefficient and at most [`MAX_SCALE`] places. Addition, subtraction,
//! multiplication, and remainder are exact; division is rounded to
//! [`MAX_SCALE`] places, half away from zero. Every operation is checked:
//! a result that does not fit is an error, never a wrapped or rounded value.

use std::cmp::Ordering;

/// Most places after the point a `decimal` keeps.
pub const MAX_SCALE: u32 = 18;

/// A decimal number. The scale is part of the value as written (`1.50` has
/// scale 2) and is kept by `+`, `-`, and `*`; `==` and `<` compare numbers,
/// so `1.50 == 1.5`. Derived `PartialEq` is structural and is only used to
/// compare syntax trees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dec {
    pub coeff: i128,
    pub scale: u32,
}

/// Why an operation has no `decimal` result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecError {
    Overflow,
    DivByZero,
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
        // `r` is below `d` in size, so twice it fits in a `u128`.
        let half = (r.unsigned_abs() * 2).cmp(&d.unsigned_abs());
        let away = match self {
            Rounding::Up => true,
            Rounding::Down => false,
            Rounding::Floor => negative,
            Rounding::Ceiling => !negative,
            Rounding::HalfUp => half != Ordering::Less,
            Rounding::HalfDown => half == Ordering::Greater,
            Rounding::HalfEven => match half {
                Ordering::Greater => true,
                Ordering::Equal => q % 2 != 0,
                Ordering::Less => false,
            },
        };
        if !away {
            Some(q)
        } else if negative {
            q.checked_sub(1)
        } else {
            q.checked_add(1)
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

    pub fn checked_add(self, other: Dec) -> DecResult {
        let (a, b, scale) = self.aligned(other)?;
        let coeff = a.checked_add(b).ok_or(DecError::Overflow)?;
        Ok(Dec { coeff, scale })
    }

    pub fn checked_sub(self, other: Dec) -> DecResult {
        let (a, b, scale) = self.aligned(other)?;
        let coeff = a.checked_sub(b).ok_or(DecError::Overflow)?;
        Ok(Dec { coeff, scale })
    }

    /// The places add up; beyond [`MAX_SCALE`] the product is rounded.
    pub fn checked_mul(self, other: Dec) -> DecResult {
        let mut coeff = self
            .coeff
            .checked_mul(other.coeff)
            .ok_or(DecError::Overflow)?;
        let mut scale = self.scale + other.scale;
        if scale > MAX_SCALE {
            let p = pow10(scale - MAX_SCALE).ok_or(DecError::Overflow)?;
            coeff = div_round(coeff, p);
            scale = MAX_SCALE;
        }
        Ok(Dec { coeff, scale })
    }

    /// Rounded to [`MAX_SCALE`] places, half away from zero, then written
    /// without trailing zeros: `1 / 4` is `0.25`, `10 / 3` is
    /// `3.333333333333333333`.
    pub fn checked_div(self, other: Dec) -> DecResult {
        if other.coeff == 0 {
            return Err(DecError::DivByZero);
        }
        let (a, b, _) = self.aligned(other)?;
        let negative = (a < 0) != (b < 0);
        let (a, b) = (a.unsigned_abs(), b.unsigned_abs());
        let mut q = a / b;
        let mut r = a % b;
        let step = |q: u128, r: u128| -> Result<(u128, u128), DecError> {
            let r10 = r.checked_mul(10).ok_or(DecError::Overflow)?;
            let q10 = q
                .checked_mul(10)
                .and_then(|q| q.checked_add(r10 / b))
                .ok_or(DecError::Overflow)?;
            Ok((q10, r10 % b))
        };
        for _ in 0..MAX_SCALE {
            (q, r) = step(q, r)?;
        }
        let next = r.checked_mul(10).ok_or(DecError::Overflow)? / b;
        if next >= 5 {
            q = q.checked_add(1).ok_or(DecError::Overflow)?;
        }
        let magnitude = i128::try_from(q).map_err(|_| DecError::Overflow)?;
        let coeff = if negative { -magnitude } else { magnitude };
        Ok(Dec {
            coeff,
            scale: MAX_SCALE,
        }
        .normalized())
    }

    /// Takes the sign of the dividend, like `%` on `int`s.
    pub fn checked_rem(self, other: Dec) -> DecResult {
        if other.coeff == 0 {
            return Err(DecError::DivByZero);
        }
        let (a, b, scale) = self.aligned(other)?;
        let coeff = a.checked_rem(b).ok_or(DecError::Overflow)?;
        Ok(Dec { coeff, scale })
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

    /// Without trailing zeros after the point.
    fn normalized(mut self) -> Dec {
        while self.scale > 0 && self.coeff % 10 == 0 {
            self.coeff /= 10;
            self.scale -= 1;
        }
        self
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
        assert_eq!(
            d("2").checked_div(d("3")).unwrap().to_text(),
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
        assert!(Dec::parse("0.1234567890123456789").is_err());
    }
}
