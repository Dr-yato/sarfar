//! Rust counterpart of `bench/fib.sfr`: the naive doubly recursive
//! Fibonacci number.

fn fib(n: i64) -> i64 {
    if n < 2 {
        n
    } else {
        fib(n - 1) + fib(n - 2)
    }
}

fn main() {
    let n: i64 = std::env::args()
        .nth(1)
        .map_or(29, |s| s.parse().expect("the size is an integer"));
    println!("{}", fib(n));
}
