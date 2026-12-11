//! Rust counterpart of `bench/loops.sfr`: the total number of Collatz steps
//! for every start from 1 to n, and the longest run.

fn main() {
    let n: i64 = std::env::args()
        .nth(1)
        .map_or(10_000, |s| s.parse().expect("the size is an integer"));
    let mut total: i64 = 0;
    let mut longest: i64 = 0;
    for start in 1..=n {
        let mut x = start;
        let mut steps = 0;
        while x != 1 {
            x = if x % 2 == 0 { x / 2 } else { 3 * x + 1 };
            steps += 1;
        }
        total += steps;
        longest = longest.max(steps);
    }
    println!("{total} {longest}");
}
