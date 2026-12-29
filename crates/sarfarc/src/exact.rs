//! Exact rational numbers for the audit log (v0.79): the unrounded value of
//! a rounding, the difference the rounding made, and their sums. A value
//! is written as a full decimal when it has one (`3.7981`, `-0.005`) and as
//! a fraction in lowest terms when it does not (`10/3`, `-1/300`), so
//! nothing in the log or its summary is rounded.

use std::borrow::Cow;
use std::cmp::Ordering;

/// A whole number of any size. One below 2^128, which is nearly every
/// number of a log, is a machine number and needs no allocation; the
/// arithmetic goes to limbs only when a result does not fit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BigUint {
    Small(u128),
    /// From 2^128 on: base 2^32, least significant limb first, with no zero
    /// limbs at the top, so five or more. A number has one form only.
    Big(Vec<u32>),
}

use BigUint::{Big, Small};

/// The limbs of `n`, without the zero ones at the top.
fn limbs_of(mut n: u128) -> Vec<u32> {
    let mut limbs = Vec::with_capacity(4);
    while n != 0 {
        limbs.push(n as u32);
        n >>= 32;
    }
    limbs
}

/// `a / b` and the remainder, for `b` above zero: a 64-bit division when
/// both fit one.
fn divrem_u128(a: u128, b: u128) -> (u128, u128) {
    match (u64::try_from(a), u64::try_from(b)) {
        (Ok(a), Ok(b)) => (u128::from(a / b), u128::from(a % b)),
        _ => (a / b, a % b),
    }
}

/// The greatest common divisor of two numbers above zero.
fn gcd_u128(mut a: u128, mut b: u128) -> u128 {
    // By division until both fit 64 bits, then by the binary method.
    loop {
        if let (Ok(a), Ok(b)) = (u64::try_from(a), u64::try_from(b)) {
            return u128::from(gcd_u64(a, b));
        }
        if a < b {
            std::mem::swap(&mut a, &mut b);
        }
        a %= b;
        if a == 0 {
            return b;
        }
    }
}

fn gcd_u64(a: u64, b: u64) -> u64 {
    let (mut a, mut b) = if a < b { (b, a) } else { (a, b) };
    if b == 1 {
        return 1;
    }
    // One division first: the two are often of very different sizes.
    a %= b;
    if a == 0 {
        return b;
    }
    let shift = (a | b).trailing_zeros();
    a >>= a.trailing_zeros();
    loop {
        b >>= b.trailing_zeros();
        if a == b {
            return a << shift;
        }
        (a, b) = (a.min(b), a.abs_diff(b));
    }
}

/// Write `n` in decimal.
fn push_u128(out: &mut Vec<u8>, n: u128) {
    /// The largest power of ten below 2^64.
    const TEN19: u128 = 10_000_000_000_000_000_000;
    match u64::try_from(n) {
        Ok(n) => push_u64(out, n),
        Err(_) => {
            push_u128(out, n / TEN19);
            let digits = digits_of((n % TEN19) as u64);
            // All nineteen, the zeros before them too.
            out.extend_from_slice(&digits[1..]);
        }
    }
}

/// Write `n` in decimal.
pub(crate) fn push_u64(out: &mut Vec<u8>, n: u64) {
    let digits = digits_of(n);
    let start = digits.iter().position(|d| *d != b'0').unwrap_or(19);
    out.extend_from_slice(&digits[start..]);
}

/// The digits of `n`, with zeros before them.
fn digits_of(mut n: u64) -> [u8; 20] {
    let mut digits = [b'0'; 20];
    let mut at = 20;
    while n != 0 {
        at -= 1;
        digits[at] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    digits
}

impl BigUint {
    pub(crate) fn zero() -> BigUint {
        Small(0)
    }

    pub(crate) fn from_u128(n: u128) -> BigUint {
        Small(n)
    }

    /// The number with these limbs.
    fn from_limbs(mut limbs: Vec<u32>) -> BigUint {
        while limbs.last() == Some(&0) {
            limbs.pop();
        }
        if limbs.len() > 4 {
            return Big(limbs);
        }
        Small(
            limbs
                .iter()
                .rev()
                .fold(0, |n, &limb| n << 32 | u128::from(limb)),
        )
    }

    fn limbs(&self) -> Cow<'_, [u32]> {
        match self {
            Small(n) => Cow::Owned(limbs_of(*n)),
            Big(limbs) => Cow::Borrowed(limbs),
        }
    }

    pub(crate) fn is_zero(&self) -> bool {
        *self == Small(0)
    }

    fn is_one(&self) -> bool {
        *self == Small(1)
    }

    fn cmp_big(&self, other: &BigUint) -> Ordering {
        match (self, other) {
            (Small(a), Small(b)) => a.cmp(b),
            (Small(_), Big(_)) => Ordering::Less,
            (Big(_), Small(_)) => Ordering::Greater,
            (Big(a), Big(b)) => a
                .len()
                .cmp(&b.len())
                .then_with(|| a.iter().rev().cmp(b.iter().rev())),
        }
    }

    fn add(&self, other: &BigUint) -> BigUint {
        if let (Small(a), Small(b)) = (self, other) {
            if let Some(sum) = a.checked_add(*b) {
                return Small(sum);
            }
        }
        let (a, b) = (self.limbs(), other.limbs());
        let mut out = Vec::with_capacity(a.len().max(b.len()) + 1);
        let mut carry = 0u64;
        for i in 0..a.len().max(b.len()) {
            let sum =
                u64::from(*a.get(i).unwrap_or(&0)) + u64::from(*b.get(i).unwrap_or(&0)) + carry;
            out.push(sum as u32);
            carry = sum >> 32;
        }
        if carry != 0 {
            out.push(carry as u32);
        }
        BigUint::from_limbs(out)
    }

    /// `self - other`, for `self >= other`.
    fn sub(&self, other: &BigUint) -> BigUint {
        if let (Small(a), Small(b)) = (self, other) {
            debug_assert!(a >= b);
            return Small(a.wrapping_sub(*b));
        }
        let (a, b) = (self.limbs(), other.limbs());
        let mut out = Vec::with_capacity(a.len());
        let mut borrow = 0i64;
        for (i, limb) in a.iter().enumerate() {
            let mut diff = i64::from(*limb) - i64::from(*b.get(i).unwrap_or(&0)) - borrow;
            borrow = 0;
            if diff < 0 {
                diff += 1 << 32;
                borrow = 1;
            }
            out.push(diff as u32);
        }
        BigUint::from_limbs(out)
    }

    pub(crate) fn mul(&self, other: &BigUint) -> BigUint {
        if let (Small(a), Small(b)) = (self, other) {
            if let Some(product) = a.checked_mul(*b) {
                return Small(product);
            }
        }
        let (x, y) = (self.limbs(), other.limbs());
        let mut out = vec![0u32; x.len() + y.len()];
        for (i, &a) in x.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &b) in y.iter().enumerate() {
                let t = u64::from(a) * u64::from(b) + u64::from(out[i + j]) + carry;
                out[i + j] = t as u32;
                carry = t >> 32;
            }
            let mut k = i + y.len();
            while carry != 0 {
                let t = u64::from(out[k]) + carry;
                out[k] = t as u32;
                carry = t >> 32;
                k += 1;
            }
        }
        BigUint::from_limbs(out)
    }

    fn mul_small(&self, m: u32) -> BigUint {
        self.mul(&BigUint::from_u128(u128::from(m)))
    }

    /// `10^exponent`.
    fn power_of_ten(exponent: u64) -> BigUint {
        // 10^38 is the last below 2^128.
        let small = exponent.min(38);
        (small..exponent).fold(Small(10u128.pow(small as u32)), |p, _| p.mul_small(10))
    }

    /// `self / d` and the remainder, for a small `d` above zero.
    fn divrem_small(&self, d: u32) -> (BigUint, u32) {
        let limbs = match self {
            Small(n) => {
                let (q, r) = divrem_u128(*n, u128::from(d));
                return (Small(q), r as u32);
            }
            Big(limbs) => limbs,
        };
        let mut out = vec![0u32; limbs.len()];
        let mut rem = 0u64;
        for i in (0..limbs.len()).rev() {
            let cur = (rem << 32) | u64::from(limbs[i]);
            out[i] = (cur / u64::from(d)) as u32;
            rem = cur % u64::from(d);
        }
        (BigUint::from_limbs(out), rem as u32)
    }

    fn bits(&self) -> usize {
        match self {
            Small(n) => 128 - n.leading_zeros() as usize,
            Big(limbs) => {
                limbs.len() * 32 - limbs.last().map_or(0, |top| top.leading_zeros() as usize)
            }
        }
    }

    fn shr(&self, n: usize) -> BigUint {
        let all = match self {
            Small(small) => return Small(if n < 128 { small >> n } else { 0 }),
            Big(limbs) => limbs,
        };
        let (limbs, bits) = (n / 32, n % 32);
        if limbs >= all.len() {
            return BigUint::zero();
        }
        let rest = &all[limbs..];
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
        BigUint::from_limbs(out)
    }

    fn shl(&self, n: usize) -> BigUint {
        if let Small(small) = self {
            if n <= small.leading_zeros() as usize && n < 128 {
                return Small(small << n);
            }
        }
        let (limbs, bits) = (n / 32, n % 32);
        let mut out = vec![0u32; limbs];
        let mut carry = 0u32;
        for &limb in self.limbs().iter() {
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
        BigUint::from_limbs(out)
    }

    /// The zero bits at the bottom; 0 for zero.
    fn trailing_zeros(&self) -> usize {
        match self {
            Small(0) => 0,
            Small(n) => n.trailing_zeros() as usize,
            Big(limbs) => {
                let zeros = limbs.iter().take_while(|limb| **limb == 0).count();
                zeros * 32
                    + limbs
                        .get(zeros)
                        .map_or(0, |limb| limb.trailing_zeros() as usize)
            }
        }
    }

    /// `self / d` and the remainder, for `d` above zero: past 2^128 bit by
    /// bit. The remainder is shifted and reduced in place: no allocation
    /// per bit.
    fn divrem(&self, d: &BigUint) -> (BigUint, BigUint) {
        match (self, d) {
            (Small(a), Small(b)) => {
                let (q, r) = divrem_u128(*a, *b);
                return (Small(q), Small(r));
            }
            (Small(_), Big(_)) => return (BigUint::zero(), self.clone()),
            (Big(_), Small(b)) => {
                if let Ok(d) = u32::try_from(*b) {
                    let (q, r) = self.divrem_small(d);
                    return (q, Small(u128::from(r)));
                }
            }
            (Big(_), Big(_)) => {}
        }
        let (all, d) = (self.limbs(), d.limbs());
        let width = d.len() + 1;
        let mut q = vec![0u32; all.len()];
        let mut r = vec![0u32; width];
        let at_least = |r: &[u32]| -> bool {
            for i in (0..width).rev() {
                let di = d.get(i).copied().unwrap_or(0);
                if r[i] != di {
                    return r[i] > di;
                }
            }
            true
        };
        for i in (0..self.bits()).rev() {
            let mut carry = (all[i / 32] >> (i % 32)) & 1;
            for limb in r.iter_mut() {
                let next = *limb >> 31;
                *limb = (*limb << 1) | carry;
                carry = next;
            }
            if at_least(&r) {
                let mut borrow = 0i64;
                for (j, limb) in r.iter_mut().enumerate() {
                    let mut t =
                        i64::from(*limb) - i64::from(d.get(j).copied().unwrap_or(0)) - borrow;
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
        (BigUint::from_limbs(q), BigUint::from_limbs(r))
    }

    /// The greatest common divisor, by the binary method.
    fn gcd(&self, other: &BigUint) -> BigUint {
        if self.is_zero() {
            return other.clone();
        }
        if other.is_zero() {
            return self.clone();
        }
        if let (Small(a), Small(b)) = (self, other) {
            return Small(gcd_u128(*a, *b));
        }
        let (mut a, mut b) = (self.clone(), other.clone());
        let shift = a.trailing_zeros().min(b.trailing_zeros());
        a = a.shr(a.trailing_zeros());
        loop {
            b = b.shr(b.trailing_zeros());
            if let (Small(a), Small(b)) = (&a, &b) {
                return Small(gcd_u128(*a, *b)).shl(shift);
            }
            if a.cmp_big(&b) == Ordering::Greater {
                std::mem::swap(&mut a, &mut b);
            }
            b = b.sub(&a);
            if b.is_zero() {
                return a.shl(shift);
            }
        }
    }

    /// Write the number in decimal.
    fn push_decimal(&self, out: &mut Vec<u8>) {
        if let Small(n) = self {
            return push_u128(out, *n);
        }
        let mut parts = Vec::new();
        let mut n = self.clone();
        while !n.is_zero() {
            let (q, r) = n.divrem_small(1_000_000_000);
            parts.push(r);
            n = q;
        }
        push_u64(out, u64::from(parts.pop().unwrap_or(0)));
        for part in parts.iter().rev() {
            out.extend_from_slice(&digits_of(u64::from(*part))[11..]);
        }
    }

    /// Write `self / 10^places` with all of its places: `3.80`.
    fn push_scaled(&self, out: &mut Vec<u8>, places: usize) {
        let start = out.len();
        self.push_decimal(out);
        if places == 0 {
            return;
        }
        // At least one digit before the point.
        let missing = (places + 1).saturating_sub(out.len() - start);
        out.splice(start..start, std::iter::repeat_n(b'0', missing));
        out.insert(out.len() - places, b'.');
    }

    fn parse_decimal(digits: &str) -> Option<BigUint> {
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        // 38 digits always fit 128 bits.
        if digits.len() <= 38 {
            return digits.parse().ok().map(Small);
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

/// `bytes`, which are ASCII, as text.
fn ascii(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).expect("digits and signs")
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
        Ratio {
            negative: n < 0,
            num: BigUint::from_u128(n.unsigned_abs()),
            den: BigUint::from_u128(1),
        }
    }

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

    /// `coeff / 10^scale`: a `decimal`.
    pub fn from_scaled(coeff: i128, scale: u32) -> Ratio {
        Ratio::new(
            coeff < 0,
            BigUint::from_u128(coeff.unsigned_abs()),
            BigUint::power_of_ten(u64::from(scale)),
        )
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
        self.plus(other, other.negative)
    }

    pub fn sub(&self, other: &Ratio) -> Ratio {
        self.plus(other, !other.negative)
    }

    /// `self` plus `other` with the sign `negative` in place of its own.
    fn plus(&self, other: &Ratio, negative: bool) -> Ratio {
        let a = self.num.mul(&other.den);
        let b = other.num.mul(&self.den);
        let (negative, num) = if self.negative == negative {
            (negative, a.add(&b))
        } else if a.cmp_big(&b) == Ordering::Less {
            (negative, b.sub(&a))
        } else {
            (self.negative, a.sub(&b))
        };
        // `n/d` and a whole number `w`: `n + w d` has no factor of `d` that
        // `n` has not, so the sum is in lowest terms.
        if self.den.is_one() || other.den.is_one() {
            return Ratio {
                negative: negative && !num.is_zero(),
                num,
                den: self.den.mul(&other.den),
            };
        }
        Ratio::new(negative, num, self.den.mul(&other.den))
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
        let power = BigUint::power_of_ten(exponent.unsigned_abs());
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
        let mut out = Vec::new();
        self.write_text(&mut out);
        ascii(out)
    }

    /// Write [`Ratio::to_text`]: ASCII digits, `-`, `.`, and `/`.
    pub(crate) fn write_text(&self, out: &mut Vec<u8>) {
        if self.negative {
            out.push(b'-');
        }
        if self.den.is_one() {
            return self.num.push_decimal(out);
        }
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
            self.num.push_decimal(out);
            out.push(b'/');
            return self.den.push_decimal(out);
        }
        let places = twos.max(fives);
        // num / (2^a 5^b) = num * 2^(k-a) * 5^(k-b) / 10^k.
        let mut scaled = self.num.shl(places - twos);
        for _ in 0..places - fives {
            scaled = scaled.mul_small(5);
        }
        scaled.push_scaled(out, places);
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
        let den = BigUint::power_of_ten(frac.len() as u64);
        Some(Ratio::new(negative, num, den))
    }
}

/// How many places a difference that does not end in a decimal (`1/3`)
/// keeps when `sarfar audit summarize` adds it up (v0.79).
pub const SUM_PLACES: u32 = 40;

/// The longest number `audit summarize` reads (limits): a float's exact
/// value has at most about 1,100 digits.
pub const MAX_SUM_TEXT: usize = 4096;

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
            let scaled = num.mul(&BigUint::power_of_ten(u64::from(SUM_PLACES)));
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
        if scale <= self.scale {
            return self.digits.clone();
        }
        let power = BigUint::power_of_ten(u64::from(scale - self.scale));
        self.digits.mul(&power)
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
            let power = BigUint::power_of_ten(u64::from(n.scale - self.scale));
            self.above = self.above.mul(&power);
            self.below = self.below.mul(&power);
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
        let mut out = Vec::new();
        if negative {
            out.push(b'-');
        }
        digits.push_scaled(&mut out, self.scale as usize);
        ascii(out)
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

    /// Numbers around the places where one more bit or digit changes how
    /// they are held, and some in between.
    fn numbers() -> Vec<u128> {
        let mut out = vec![0, 1, 2, 3, 5, 7, 10, 12, 1_000_000_000, 6_250_000];
        for power in [31, 32, 33, 63, 64, 65, 95, 96, 126, 127] {
            out.extend([(1 << power) - 1, 1 << power, (1 << power) + 1]);
        }
        for power in [9, 18, 19, 20, 27, 37, 38] {
            let ten = 10u128.pow(power);
            out.extend([ten - 1, ten, ten + 7]);
        }
        out.extend([u128::MAX - 1, u128::MAX, u128::MAX / 3, u128::MAX / 5 * 4]);
        let mut n = 88_172_645_463_325_252u128;
        for i in 0..20 {
            n = n
                .wrapping_mul(0x2360_ED05_1FC6_5DA4_4385_DF64_9FCC_F645)
                .wrapping_add(1);
            out.push(n >> (i * 6));
        }
        out
    }

    /// Arithmetic below 2^128 agrees with that on limbs: each result is
    /// compared with one worked out from numbers 2^140 times as large.
    #[test]
    fn machine_numbers_and_limbs_agree() {
        const UP: usize = 140;
        let one = Small(1);
        let is_canonical = |n: &BigUint| match n {
            Small(_) => true,
            Big(limbs) => limbs.len() > 4 && limbs.last() != Some(&0),
        };
        let numbers = numbers();
        for &a in &numbers {
            let (x, high_x) = (Small(a), Small(a).shl(UP));
            assert!(is_canonical(&high_x));
            assert_eq!(high_x.shr(UP), x);
            assert_eq!(
                x.trailing_zeros() + UP * usize::from(a != 0),
                high_x.trailing_zeros()
            );
            assert_eq!(x.bits() + UP * usize::from(a != 0), high_x.bits());
            let mut digits = Vec::new();
            x.push_decimal(&mut digits);
            assert_eq!(ascii(digits), a.to_string());
            assert_eq!(BigUint::parse_decimal(&a.to_string()), Some(x.clone()));
            for n in [0, 1, 31, 32, 64, 100, 127, 128, 200] {
                let shifted = x.shl(n);
                assert!(is_canonical(&shifted));
                assert_eq!(shifted.shr(n), x, "{a} << {n}");
                assert_eq!(high_x.shr(n + UP), x.shr(n), "{a} >> {n}");
            }
            for &b in &numbers {
                let (y, high_y) = (Small(b), Small(b).shl(UP));
                assert_eq!(x.cmp_big(&y), a.cmp(&b));
                assert_eq!(high_x.cmp_big(&high_y), a.cmp(&b));
                let sum = x.add(&y);
                assert!(is_canonical(&sum));
                assert_eq!(high_x.add(&high_y).shr(UP), sum, "{a} + {b}");
                assert_eq!(sum.sub(&y), x, "{a} + {b} - {b}");
                let product = x.mul(&y);
                assert!(is_canonical(&product));
                assert_eq!(high_x.mul(&y).shr(UP), product, "{a} * {b}");
                if a >= b {
                    assert_eq!(high_x.sub(&high_y).shr(UP), x.sub(&y), "{a} - {b}");
                }
                assert_eq!(high_x.gcd(&high_y), x.gcd(&y).shl(UP), "gcd({a}, {b})");
                if b == 0 {
                    continue;
                }
                assert_eq!(product.divrem(&y), (x.clone(), Small(0)), "{a} * {b} / {b}");
                let (q, r) = x.divrem(&y);
                assert_eq!((q.clone(), r.clone()), (Small(a / b), Small(a % b)));
                assert_eq!(high_x.divrem(&high_y), (q, r.shl(UP)), "{a} / {b}");
                let past = product.add(&one).divrem(&y);
                let rest = if b == 1 { 0 } else { 1 };
                assert_eq!(past.1, Small(rest), "({a} * {b} + 1) % {b}");
            }
        }
    }

    /// The greatest common divisor as Euclid worked it out.
    #[test]
    fn divisors_agree_with_euclid() {
        for &a in &numbers() {
            for &b in &numbers() {
                let (mut x, mut y) = (a, b);
                while y != 0 {
                    (x, y) = (y, x % y);
                }
                assert_eq!(Small(a).gcd(&Small(b)), Small(x), "gcd({a}, {b})");
            }
        }
    }

    /// Values whose parts pass 2^128 on the way, worked out with Python's
    /// `fractions` and `decimal`.
    #[test]
    fn values_past_128_bits_are_written_exactly() {
        let max = Ratio::from_int(i128::MAX);
        let tiny = Ratio::from_scaled(1, 18);
        assert_eq!(
            max.mul(&tiny).to_text(),
            "170141183460469231731.687303715884105727"
        );
        assert_eq!(
            max.mul(&tiny).mul(&tiny).to_text(),
            "170.141183460469231731687303715884105727"
        );
        assert_eq!(
            max.sub(&max.mul(&tiny)).to_text(),
            "170141183460469231561546120255414873995.312696284115894273"
        );
        assert_eq!(
            Ratio::from_int(i128::MIN).to_text(),
            "-170141183460469231731687303715884105728"
        );
        assert_eq!(
            max.add(&max).add(&max).to_text(),
            "510423550381407695195061911147652317181"
        );
        assert_eq!(max.sub(&max).to_text(), "0");
        assert_eq!(max.sub(&max), Ratio::zero());
        // A whole number and a fraction, either way round, in lowest terms.
        let sixth = r("1/6");
        assert_eq!(Ratio::from_int(-1).add(&sixth).to_text(), "-5/6");
        assert_eq!(sixth.sub(&Ratio::from_int(1)).to_text(), "-5/6");
        assert_eq!(sixth.sub(&sixth), Ratio::zero());
        assert_eq!(sixth.add(&r("1/3")).to_text(), "0.5");
        assert_eq!(
            Ratio::from_scaled(5, 40).to_text(),
            format!("0.{}5", "0".repeat(39))
        );
    }
}
