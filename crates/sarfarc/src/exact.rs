//! Exact rational numbers for the audit log (v0.79): the unrounded value of
//! a rounding, the difference the rounding made, and their sums. A value
//! is written as a full decimal when it has one (`3.7981`, `-0.005`) and as
//! a fraction in lowest terms when it does not (`10/3`, `-1/300`), so
//! nothing in the log or its summary is rounded.

use std::cmp::Ordering;

/// A whole number of any size, in base 2^32, least significant limb first,
/// with no zero limbs at the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BigUint {
    limbs: Vec<u32>,
}

impl BigUint {
    pub(crate) fn zero() -> BigUint {
        BigUint { limbs: Vec::new() }
    }

    pub(crate) fn from_u128(mut n: u128) -> BigUint {
        let mut limbs = Vec::new();
        while n != 0 {
            limbs.push(n as u32);
            n >>= 32;
        }
        BigUint { limbs }
    }

    fn trim(mut self) -> BigUint {
        while self.limbs.last() == Some(&0) {
            self.limbs.pop();
        }
        self
    }

    pub(crate) fn is_zero(&self) -> bool {
        self.limbs.is_empty()
    }

    fn is_one(&self) -> bool {
        self.limbs == [1]
    }

    fn cmp_big(&self, other: &BigUint) -> Ordering {
        self.limbs
            .len()
            .cmp(&other.limbs.len())
            .then_with(|| self.limbs.iter().rev().cmp(other.limbs.iter().rev()))
    }

    fn add(&self, other: &BigUint) -> BigUint {
        let mut out = Vec::with_capacity(self.limbs.len().max(other.limbs.len()) + 1);
        let mut carry = 0u64;
        for i in 0..self.limbs.len().max(other.limbs.len()) {
            let sum = u64::from(*self.limbs.get(i).unwrap_or(&0))
                + u64::from(*other.limbs.get(i).unwrap_or(&0))
                + carry;
            out.push(sum as u32);
            carry = sum >> 32;
        }
        if carry != 0 {
            out.push(carry as u32);
        }
        BigUint { limbs: out }.trim()
    }

    /// `self - other`, for `self >= other`.
    fn sub(&self, other: &BigUint) -> BigUint {
        let mut out = Vec::with_capacity(self.limbs.len());
        let mut borrow = 0i64;
        for (i, limb) in self.limbs.iter().enumerate() {
            let mut diff = i64::from(*limb) - i64::from(*other.limbs.get(i).unwrap_or(&0)) - borrow;
            borrow = 0;
            if diff < 0 {
                diff += 1 << 32;
                borrow = 1;
            }
            out.push(diff as u32);
        }
        BigUint { limbs: out }.trim()
    }

    pub(crate) fn mul(&self, other: &BigUint) -> BigUint {
        if self.is_zero() || other.is_zero() {
            return BigUint::zero();
        }
        let mut out = vec![0u32; self.limbs.len() + other.limbs.len()];
        for (i, &a) in self.limbs.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &b) in other.limbs.iter().enumerate() {
                let t = u64::from(a) * u64::from(b) + u64::from(out[i + j]) + carry;
                out[i + j] = t as u32;
                carry = t >> 32;
            }
            let mut k = i + other.limbs.len();
            while carry != 0 {
                let t = u64::from(out[k]) + carry;
                out[k] = t as u32;
                carry = t >> 32;
                k += 1;
            }
        }
        BigUint { limbs: out }.trim()
    }

    fn mul_small(&self, m: u32) -> BigUint {
        self.mul(&BigUint::from_u128(u128::from(m)))
    }

    /// `self / d` and the remainder, for a small `d` above zero.
    fn divrem_small(&self, d: u32) -> (BigUint, u32) {
        let mut out = vec![0u32; self.limbs.len()];
        let mut rem = 0u64;
        for i in (0..self.limbs.len()).rev() {
            let cur = (rem << 32) | u64::from(self.limbs[i]);
            out[i] = (cur / u64::from(d)) as u32;
            rem = cur % u64::from(d);
        }
        (BigUint { limbs: out }.trim(), rem as u32)
    }

    fn bits(&self) -> usize {
        match self.limbs.last() {
            None => 0,
            Some(top) => (self.limbs.len() - 1) * 32 + (32 - top.leading_zeros() as usize),
        }
    }

    fn bit(&self, i: usize) -> bool {
        self.limbs
            .get(i / 32)
            .is_some_and(|limb| (limb >> (i % 32)) & 1 == 1)
    }

    fn shr(&self, n: usize) -> BigUint {
        let (limbs, bits) = (n / 32, n % 32);
        if limbs >= self.limbs.len() {
            return BigUint::zero();
        }
        let rest = &self.limbs[limbs..];
        let mut out = Vec::with_capacity(rest.len());
        for i in 0..rest.len() {
            let low = rest[i] >> bits;
            let high = if bits == 0 {
                0
            } else {
                rest.get(i + 1).map_or(0, |next| next << (32 - bits))
            };
            out.push(low | high);
        }
        BigUint { limbs: out }.trim()
    }

    fn shl(&self, n: usize) -> BigUint {
        let (limbs, bits) = (n / 32, n % 32);
        let mut out = vec![0u32; limbs];
        let mut carry = 0u32;
        for &limb in &self.limbs {
            if bits == 0 {
                out.push(limb);
            } else {
                out.push((limb << bits) | carry);
                carry = limb >> (32 - bits);
            }
        }
        if carry != 0 {
            out.push(carry);
        }
        BigUint { limbs: out }.trim()
    }

    fn trailing_zeros(&self) -> usize {
        let mut n = 0;
        for &limb in &self.limbs {
            if limb == 0 {
                n += 32;
            } else {
                return n + limb.trailing_zeros() as usize;
            }
        }
        n
    }

    /// `self / d` and the remainder, bit by bit, for `d` above zero. The
    /// remainder is shifted and reduced in place: no allocation per bit.
    fn divrem(&self, d: &BigUint) -> (BigUint, BigUint) {
        if d.limbs.len() == 1 {
            let (q, r) = self.divrem_small(d.limbs[0]);
            return (q, BigUint::from_u128(u128::from(r)));
        }
        let width = d.limbs.len() + 1;
        let mut q = vec![0u32; self.limbs.len()];
        let mut r = vec![0u32; width];
        let at_least = |r: &[u32]| -> bool {
            for i in (0..width).rev() {
                let di = d.limbs.get(i).copied().unwrap_or(0);
                if r[i] != di {
                    return r[i] > di;
                }
            }
            true
        };
        for i in (0..self.bits()).rev() {
            let mut carry = u32::from(self.bit(i));
            for limb in r.iter_mut() {
                let next = *limb >> 31;
                *limb = (*limb << 1) | carry;
                carry = next;
            }
            if at_least(&r) {
                let mut borrow = 0i64;
                for (j, limb) in r.iter_mut().enumerate() {
                    let mut t =
                        i64::from(*limb) - i64::from(d.limbs.get(j).copied().unwrap_or(0)) - borrow;
                    borrow = 0;
                    if t < 0 {
                        t += 1 << 32;
                        borrow = 1;
                    }
                    *limb = t as u32;
                }
                q[i / 32] |= 1 << (i % 32);
            }
        }
        (BigUint { limbs: q }.trim(), BigUint { limbs: r }.trim())
    }

    /// The greatest common divisor, by the binary method.
    fn gcd(&self, other: &BigUint) -> BigUint {
        if self.is_zero() {
            return other.clone();
        }
        if other.is_zero() {
            return self.clone();
        }
        let (mut a, mut b) = (self.clone(), other.clone());
        let shift = a.trailing_zeros().min(b.trailing_zeros());
        a = a.shr(a.trailing_zeros());
        loop {
            b = b.shr(b.trailing_zeros());
            if a.cmp_big(&b) == Ordering::Greater {
                std::mem::swap(&mut a, &mut b);
            }
            b = b.sub(&a);
            if b.is_zero() {
                return a.shl(shift);
            }
        }
    }

    fn to_decimal(&self) -> String {
        if self.is_zero() {
            return "0".to_string();
        }
        let mut parts = Vec::new();
        let mut n = self.clone();
        while !n.is_zero() {
            let (q, r) = n.divrem_small(1_000_000_000);
            parts.push(r);
            n = q;
        }
        let mut out = parts.pop().unwrap_or(0).to_string();
        for part in parts.iter().rev() {
            out.push_str(&format!("{part:09}"));
        }
        out
    }

    fn parse_decimal(digits: &str) -> Option<BigUint> {
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let mut n = BigUint::zero();
        for b in digits.bytes() {
            n = n
                .mul_small(10)
                .add(&BigUint::from_u128(u128::from(b - b'0')));
        }
        Some(n)
    }
}

/// An exact rational number in lowest terms, with a denominator above zero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ratio {
    negative: bool,
    num: BigUint,
    den: BigUint,
}

impl Ratio {
    pub fn zero() -> Ratio {
        Ratio::from_int(0)
    }

    pub fn from_int(n: i128) -> Ratio {
        Ratio::new(
            n < 0,
            BigUint::from_u128(n.unsigned_abs()),
            BigUint::from_u128(1),
        )
    }

    /// `coeff / 10^scale`: a `decimal`.
    /// The exact value of a finite float: every float is a whole number
    /// times a power of two (v0.79).
    pub fn from_f64(x: f64) -> Option<Ratio> {
        if !x.is_finite() {
            return None;
        }
        let bits = x.to_bits();
        let negative = bits >> 63 == 1;
        let exp = ((bits >> 52) & 0x7ff) as i64;
        let frac = bits & ((1u64 << 52) - 1);
        let (mantissa, power) = if exp == 0 {
            (frac, -1074)
        } else {
            (frac | (1u64 << 52), exp - 1075)
        };
        let m = BigUint::from_u128(u128::from(mantissa));
        let one = BigUint::from_u128(1);
        let (num, den) = if power >= 0 {
            (m.shl(power as usize), one)
        } else {
            (m, one.shl((-power) as usize))
        };
        Some(Ratio::new(negative && mantissa != 0, num, den))
    }

    pub fn from_scaled(coeff: i128, scale: u32) -> Ratio {
        let den = (0..scale).fold(BigUint::from_u128(1), |d, _| d.mul_small(10));
        Ratio::new(coeff < 0, BigUint::from_u128(coeff.unsigned_abs()), den)
    }

    fn new(negative: bool, num: BigUint, den: BigUint) -> Ratio {
        let g = num.gcd(&den);
        let (num, den) = if g.is_zero() || g.is_one() {
            (num, den)
        } else {
            (num.divrem(&g).0, den.divrem(&g).0)
        };
        Ratio {
            negative: negative && !num.is_zero(),
            num,
            den,
        }
    }

    pub fn is_zero(&self) -> bool {
        self.num.is_zero()
    }

    pub fn neg(&self) -> Ratio {
        Ratio {
            negative: !self.negative && !self.num.is_zero(),
            ..self.clone()
        }
    }

    pub fn abs(&self) -> Ratio {
        Ratio {
            negative: false,
            ..self.clone()
        }
    }

    pub fn add(&self, other: &Ratio) -> Ratio {
        let a = self.num.mul(&other.den);
        let b = other.num.mul(&self.den);
        let den = self.den.mul(&other.den);
        if self.negative == other.negative {
            return Ratio::new(self.negative, a.add(&b), den);
        }
        match a.cmp_big(&b) {
            Ordering::Less => Ratio::new(other.negative, b.sub(&a), den),
            _ => Ratio::new(self.negative, a.sub(&b), den),
        }
    }

    pub fn sub(&self, other: &Ratio) -> Ratio {
        self.add(&other.neg())
    }

    pub fn mul(&self, other: &Ratio) -> Ratio {
        Ratio::new(
            self.negative != other.negative,
            self.num.mul(&other.num),
            self.den.mul(&other.den),
        )
    }

    /// `self / other`, for `other` not zero.
    pub fn div(&self, other: &Ratio) -> Ratio {
        Ratio::new(
            self.negative != other.negative,
            self.num.mul(&other.den),
            self.den.mul(&other.num),
        )
    }

    /// The bits of the numerator and the denominator together (v0.79):
    /// what the arithmetic on this value costs grows with it.
    pub fn bits(&self) -> u64 {
        (self.num.bits() + self.den.bits()) as u64
    }

    /// `self * 10^exponent`, reduced once (v0.79, second review: reducing
    /// after each factor of ten cost a cube of the digits).
    pub fn times_power_of_ten(&self, exponent: i64) -> Ratio {
        let power =
            (0..exponent.unsigned_abs()).fold(BigUint::from_u128(1), |p, _| p.mul_small(10));
        if exponent >= 0 {
            Ratio::new(self.negative, self.num.mul(&power), self.den.clone())
        } else {
            Ratio::new(self.negative, self.num.clone(), self.den.mul(&power))
        }
    }

    /// Order by size, the sign left out.
    pub fn cmp_abs(&self, other: &Ratio) -> Ordering {
        self.num.mul(&other.den).cmp_big(&other.num.mul(&self.den))
    }

    /// The value as the audit log writes it: a full decimal when the
    /// denominator has no prime factor but 2 and 5, else `num/den`.
    pub fn to_text(&self) -> String {
        let sign = if self.negative { "-" } else { "" };
        let twos = self.den.trailing_zeros();
        let mut rest = self.den.shr(twos);
        let mut fives = 0;
        loop {
            let (q, r) = rest.divrem_small(5);
            if r != 0 || rest.is_one() {
                break;
            }
            rest = q;
            fives += 1;
        }
        if !rest.is_one() {
            return format!("{sign}{}/{}", self.num.to_decimal(), self.den.to_decimal());
        }
        let places = twos.max(fives);
        // num / (2^a 5^b) = num * 2^(k-a) * 5^(k-b) / 10^k.
        let mut scaled = self.num.shl(places - twos);
        for _ in 0..places - fives {
            scaled = scaled.mul_small(5);
        }
        let digits = scaled.to_decimal();
        if places == 0 {
            return format!("{sign}{digits}");
        }
        let digits = pad_left(&digits, places + 1);
        let (whole, frac) = digits.split_at(digits.len() - places);
        format!("{sign}{whole}.{frac}")
    }

    /// Read what [`Ratio::to_text`] writes: `-12.5`, `7`, or `-1/300`.
    pub fn parse(text: &str) -> Option<Ratio> {
        let (negative, rest) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        if let Some((num, den)) = rest.split_once('/') {
            let den = BigUint::parse_decimal(den)?;
            if den.is_zero() {
                return None;
            }
            return Some(Ratio::new(negative, BigUint::parse_decimal(num)?, den));
        }
        let (whole, frac) = rest.split_once('.').unwrap_or((rest, ""));
        if rest.ends_with('.') {
            return None;
        }
        let num = BigUint::parse_decimal(&format!("{whole}{frac}"))?;
        let den = (0..frac.len()).fold(BigUint::from_u128(1), |d, _| d.mul_small(10));
        Some(Ratio::new(negative, num, den))
    }
}

/// How many places a difference that does not end in a decimal (`1/3`)
/// keeps when `sarfar audit summarize` adds it up (v0.79).
pub const SUM_PLACES: u32 = 40;

/// The longest number `audit summarize` reads (limits): a float's exact
/// value has at most about 1,100 digits.
pub const MAX_SUM_TEXT: usize = 4096;

/// `digits` with zeros before it up to `width`, for any width (a format
/// width over 65,535 panicked).
fn pad_left(digits: &str, width: usize) -> String {
    let mut out = "0".repeat(width.saturating_sub(digits.len()));
    out.push_str(digits);
    out
}

/// A number of the audit log as a scaled integer: `digits / 10^scale`.
/// A fraction `n/d` whose decimal does not end is cut toward zero at
/// [`SUM_PLACES`] places, and says so (`exact` false). Adding such
/// numbers takes time in proportion to their digits, where adding the
/// fractions exactly made the denominators grow with every record.
#[derive(Debug, Clone)]
pub struct Scaled {
    negative: bool,
    digits: BigUint,
    scale: u32,
    exact: bool,
}

impl Scaled {
    /// Read what [`Ratio::to_text`] writes.
    pub fn parse(text: &str) -> Option<Scaled> {
        // A number of more than [`MAX_SUM_TEXT`] characters is not read
        // (limits): the interpreter writes none that long, and adding one
        // hand-edited to millions of digits took minutes.
        if text.len() > MAX_SUM_TEXT {
            return None;
        }
        let (negative, rest) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        if let Some((num, den)) = rest.split_once('/') {
            let num = BigUint::parse_decimal(num)?;
            let den = BigUint::parse_decimal(den)?;
            if den.is_zero() {
                return None;
            }
            let mut scaled = num;
            for _ in 0..SUM_PLACES {
                scaled = scaled.mul_small(10);
            }
            let (q, r) = scaled.divrem(&den);
            return Some(Scaled {
                negative,
                digits: q,
                scale: SUM_PLACES,
                exact: r.is_zero(),
            });
        }
        if rest.ends_with('.') || rest.starts_with('.') {
            return None;
        }
        let (whole, frac) = rest.split_once('.').unwrap_or((rest, ""));
        // Places past [`SUM_PLACES`] are cut toward zero, as a fraction's
        // are, and the sum says it is not exact (limits: a difference of
        // 1,075 places made each addition slow).
        let (frac, exact) = if frac.len() > SUM_PLACES as usize {
            if !frac.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let cut = &frac[..SUM_PLACES as usize];
            (cut, frac[SUM_PLACES as usize..].bytes().all(|b| b == b'0'))
        } else {
            (frac, true)
        };
        Some(Scaled {
            negative,
            digits: BigUint::parse_decimal(&format!("{whole}{frac}"))?,
            scale: u32::try_from(frac.len()).ok()?,
            exact,
        })
    }

    pub fn exact(&self) -> bool {
        self.exact
    }

    fn at(&self, scale: u32) -> BigUint {
        let mut digits = self.digits.clone();
        for _ in self.scale..scale {
            digits = digits.mul_small(10);
        }
        digits
    }

    /// Compare sizes, `|self|` with `|other|`.
    pub fn cmp_abs(&self, other: &Scaled) -> Ordering {
        let scale = self.scale.max(other.scale);
        self.at(scale).cmp_big(&other.at(scale))
    }

    pub fn abs(&self) -> Scaled {
        Scaled {
            negative: false,
            ..self.clone()
        }
    }
}

/// A running sum of [`Scaled`] numbers: what is added above zero and
/// what below, at the largest scale seen.
#[derive(Debug, Clone)]
pub struct Sum {
    above: BigUint,
    below: BigUint,
    scale: u32,
    exact: bool,
}

impl Default for Sum {
    fn default() -> Self {
        Sum::new()
    }
}

impl Sum {
    pub fn new() -> Sum {
        Sum {
            above: BigUint::zero(),
            below: BigUint::zero(),
            scale: 0,
            exact: true,
        }
    }

    pub fn add(&mut self, n: &Scaled) {
        if n.scale > self.scale {
            for _ in self.scale..n.scale {
                self.above = self.above.mul_small(10);
                self.below = self.below.mul_small(10);
            }
            self.scale = n.scale;
        }
        let digits = n.at(self.scale);
        if n.negative {
            self.below = self.below.add(&digits);
        } else {
            self.above = self.above.add(&digits);
        }
        self.exact &= n.exact;
    }

    /// Whether no number added was cut.
    pub fn exact(&self) -> bool {
        self.exact
    }

    /// The sum as a decimal with every place it has.
    pub fn to_text(&self) -> String {
        let (negative, digits) = match self.above.cmp_big(&self.below) {
            Ordering::Less => (true, self.below.sub(&self.above)),
            _ => (false, self.above.sub(&self.below)),
        };
        let sign = if negative { "-" } else { "" };
        let digits = digits.to_decimal();
        let places = self.scale as usize;
        if places == 0 {
            return format!("{sign}{digits}");
        }
        let digits = pad_left(&digits, places + 1);
        let (whole, frac) = digits.split_at(digits.len() - places);
        format!("{sign}{whole}.{frac}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(text: &str) -> Ratio {
        Ratio::parse(text).unwrap()
    }

    #[test]
    fn floats_are_read_exactly() {
        assert_eq!(Ratio::from_f64(0.5).unwrap().to_text(), "0.5");
        assert_eq!(Ratio::from_f64(-3.0).unwrap().to_text(), "-3");
        assert_eq!(
            Ratio::from_f64(0.1).unwrap().to_text(),
            "0.1000000000000000055511151231257827021181583404541015625"
        );
        assert_eq!(
            Ratio::from_f64(2f64.powi(70)).unwrap().to_text(),
            "1180591620717411303424"
        );
        assert!(Ratio::from_f64(f64::NAN).is_none());
        assert!(Ratio::from_f64(-0.0).unwrap().is_zero());
    }

    #[test]
    fn sums_are_exact_for_decimals_and_cut_for_fractions() {
        let mut sum = Sum::new();
        for text in ["0.005", "-0.0049", "1"] {
            sum.add(&Scaled::parse(text).unwrap());
        }
        assert_eq!(sum.to_text(), "1.0001");
        assert!(sum.exact());
        sum.add(&Scaled::parse("-1/3").unwrap());
        assert!(!sum.exact());
        assert!(sum.to_text().starts_with("0.66676666"), "{}", sum.to_text());
        assert!(Scaled::parse("2/4").unwrap().exact());
        let mut negative = Sum::new();
        negative.add(&Scaled::parse("-2.50").unwrap());
        assert_eq!(negative.to_text(), "-2.50");
        assert!(Scaled::parse("1/0").is_none() && Scaled::parse(".5").is_none());
    }

    #[test]
    fn values_are_written_exactly() {
        assert_eq!(Ratio::from_scaled(37981, 4).to_text(), "3.7981");
        assert_eq!(Ratio::from_scaled(-5, 3).to_text(), "-0.005");
        assert_eq!(Ratio::from_scaled(1300, 2).to_text(), "13");
        assert_eq!(r("10").div(&r("3")).to_text(), "10/3");
        assert_eq!(r("3.33").sub(&r("10/3")).to_text(), "-1/300");
        assert_eq!(r("0.0019").add(&r("-1/300")).to_text(), "-43/30000");
        assert_eq!(r("1/8").to_text(), "0.125");
        assert_eq!(Ratio::zero().to_text(), "0");
        assert_eq!(r("-0").to_text(), "0");
    }

    #[test]
    fn big_values_stay_exact() {
        let big = Ratio::from_int(i128::MAX).mul(&Ratio::from_int(i128::MAX));
        let back = big.div(&Ratio::from_int(i128::MAX));
        assert_eq!(back, Ratio::from_int(i128::MAX));
        assert_eq!(Ratio::parse(&big.to_text()).unwrap(), big);
        let third = r("1/3").mul(&Ratio::from_scaled(1, 18));
        assert_eq!(third.to_text(), "1/3000000000000000000");
    }

    #[test]
    fn parsing_refuses_what_is_not_a_number() {
        for bad in ["", "-", "1.", ".5x", "1/0", "a/b", "1//2"] {
            assert!(Ratio::parse(bad).is_none(), "{bad}");
        }
        assert_eq!(r(".5").to_text(), "0.5");
        assert_eq!(r("2.50").cmp_abs(&r("-2.5")), Ordering::Equal);
    }
}
