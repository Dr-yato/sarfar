//! Rust counterpart of `bench/sort.sfr`: n pseudo-random numbers, one copy
//! sorted by value and one stably by the last three digits, then a checksum
//! over both.

const MODULUS: i64 = 1_000_000_007;

fn main() {
    let n: usize = std::env::args()
        .nth(1)
        .map_or(20_000, |s| s.parse().expect("the size is an integer"));
    let mut xs: Vec<i64> = Vec::new();
    let mut seed: i64 = 42;
    for _ in 0..n {
        seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648;
        xs.push(seed % 1_000_000);
    }
    let mut by_digits = xs.clone();
    xs.sort_unstable();
    by_digits.sort_by_key(|x| x % 1000);
    let mut check = 0;
    for x in &xs {
        check = (check * 31 + x) % MODULUS;
    }
    for (i, x) in by_digits.iter().enumerate() {
        check = (check * 31 + x + i as i64) % MODULUS;
    }
    println!("{} {} {check}", xs[0], xs[n - 1]);
}
