//! Rust counterpart of `bench/closures.sfr`: ten rounds of `map`, `filter`,
//! `fold`, and a count over n numbers, with closures that capture the round.
//! The mapped and filtered arrays are collected, as SARFAR's `map` and
//! `filter` return arrays.

const MODULUS: i64 = 1_000_000_007;

fn main() {
    let n: i64 = std::env::args()
        .nth(1)
        .map_or(20_000, |s| s.parse().expect("the size is an integer"));
    let xs: Vec<i64> = (0..n).collect();
    let mut total = 0;
    for round in 0..10 {
        let scaled: Vec<i64> = xs.iter().map(|x| x * 3 + round).collect();
        let odd: Vec<i64> = scaled.iter().copied().filter(|x| x % 2 == 1).collect();
        let sum = odd.iter().fold(0, |acc, x| (acc + x * round) % MODULUS);
        let big = scaled.iter().filter(|&&x| x > n).count() as i64;
        total = (total + sum + big) % MODULUS;
    }
    println!("{total}");
}
