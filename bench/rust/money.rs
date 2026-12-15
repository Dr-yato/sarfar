//! Rust counterpart of `bench/money.sfr`: n invoice lines in USD. Rust has no
//! decimal or money type in its standard library, so this keeps whole cents
//! in an `i64` and writes out the rounding SARFAR does: half away from zero
//! for `round_to`, half to even for `mul(m, d, Rounding.HalfEven)` (written
//! `m * d` before v0.70), and largest remainder for `allocate`.

/// `units * numerator / denominator`, rounded half away from zero, for
/// amounts of zero or more.
fn round_half_up(units: i64, numerator: i64, denominator: i64) -> i64 {
    (units * numerator * 2 + denominator) / (denominator * 2)
}

/// `units * numerator / denominator`, rounded half to even, for amounts of
/// zero or more.
fn round_half_even(units: i64, numerator: i64, denominator: i64) -> i64 {
    let exact = units * numerator;
    let (quotient, remainder) = (exact / denominator, exact % denominator);
    if remainder * 2 > denominator || (remainder * 2 == denominator && quotient % 2 == 1) {
        quotient + 1
    } else {
        quotient
    }
}

/// Parts in proportion to `ratios` by the largest-remainder method, the
/// earlier part first on a tie.
fn allocate(units: i64, ratios: &[i64]) -> Vec<i64> {
    let sum: i64 = ratios.iter().sum();
    let mut parts: Vec<i64> = ratios.iter().map(|r| units * r / sum).collect();
    let mut order: Vec<usize> = (0..ratios.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(units * ratios[i] % sum));
    let left = units - parts.iter().sum::<i64>();
    for &i in order.iter().take(left as usize) {
        parts[i] += 1;
    }
    parts
}

/// `n` equal parts, the first ones a cent larger when needed.
fn split(units: i64, n: i64) -> Vec<i64> {
    (0..n)
        .map(|i| units / n + i64::from(i < units % n))
        .collect()
}

fn usd(cents: i64) -> String {
    format!("USD {}.{:02}", cents / 100, cents % 100)
}

fn main() {
    let n: i64 = std::env::args()
        .nth(1)
        .map_or(200_000, |s| s.parse().expect("the size is an integer"));
    let mut subtotal = 0;
    let mut discounts = 0;
    let mut tax = 0;
    let mut seed: i64 = 11;
    for _ in 0..n {
        seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648;
        let price = seed % 100_000;
        let line = price * (seed / 100_000 % 7 + 1);
        let discount = round_half_up(line, 15, 100);
        let net = line - discount;
        subtotal += net;
        discounts += discount;
        tax += round_half_even(net, 825, 10_000);
    }
    let total = subtotal + tax;
    let shares = allocate(total, &[5, 3, 2]);
    let guests = split(total, 7);
    println!(
        "{} {} {} {} {} {} {} {} {}",
        usd(subtotal),
        usd(discounts),
        usd(tax),
        usd(total),
        usd(shares[0]),
        usd(shares[1]),
        usd(shares[2]),
        usd(guests[0]),
        usd(guests[6])
    );
}
