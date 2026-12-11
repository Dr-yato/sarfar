//! Rust counterpart of `bench/maps.sfr`: counts pseudo-random keys in ordered
//! maps and a set, looks keys up, and walks them in key order. SARFAR's maps
//! and sets keep their keys in order, so this uses `BTreeMap` and `BTreeSet`.

use std::collections::{BTreeMap, BTreeSet};

const MODULUS: i64 = 1_000_000_007;

fn main() {
    let n: i64 = std::env::args()
        .nth(1)
        .map_or(100_000, |s| s.parse().expect("the size is an integer"));
    let mut counts: BTreeMap<i64, i64> = BTreeMap::new();
    let mut names: BTreeMap<String, i64> = BTreeMap::new();
    let mut seen: BTreeSet<i64> = BTreeSet::new();
    let mut seed: i64 = 7;
    let mut hits = 0;
    for i in 0..n {
        seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648;
        *counts.entry(seed % 5003).or_insert(0) += 1;
        *names.entry(format!("k{}", seed % 997)).or_insert(0) += i % 10;
        if !seen.insert(seed % 20011) {
            hits += 1;
        }
        if counts.contains_key(&(i % 5003)) {
            hits += 1;
        }
    }
    let mut check = 0;
    for (key, count) in &counts {
        check = (check * 31 + key * count) % MODULUS;
    }
    for (name, total) in &names {
        check = (check * 31 + name.chars().count() as i64 + total) % MODULUS;
    }
    for value in &seen {
        check = (check + value) % MODULUS;
    }
    println!(
        "{} {} {} {hits} {check}",
        counts.len(),
        names.len(),
        seen.len()
    );
}
