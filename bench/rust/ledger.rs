//! Rust counterpart of `bench/ledger.sfr`: n entries are booked to the accounts
//! of a `BTreeMap`, which is ordered by key as SARFAR's maps are, and grouped by
//! quarter in another whose values are structs. Amounts are whole cents.

use std::collections::BTreeMap;

struct Entry {
    day: i64,
    debit: String,
    credit: String,
    amount: i64,
}

#[derive(Clone, Copy)]
struct Balance {
    debit: i64,
    credit: i64,
}

fn account(seed: i64) -> String {
    format!("{}", 1000 + seed % 90 * 10)
}

fn usd(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    format!("USD {sign}{}.{:02}", cents.abs() / 100, cents.abs() % 100)
}

fn main() {
    let n: i64 = std::env::args()
        .nth(1)
        .map_or(60_000, |s| s.parse().expect("the size is an integer"));
    let mut entries = Vec::new();
    let mut seed: i64 = 3;
    for i in 0..n {
        seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648;
        entries.push(Entry {
            day: i % 365,
            debit: account(seed),
            credit: account(seed / 97),
            amount: seed % 900_000,
        });
    }
    let mut balances: BTreeMap<String, i64> = BTreeMap::new();
    let mut counts: BTreeMap<String, i64> = BTreeMap::new();
    let mut quarters: BTreeMap<i64, Balance> = BTreeMap::new();
    for entry in &entries {
        *balances.entry(entry.debit.clone()).or_insert(0) += entry.amount;
        *balances.entry(entry.credit.clone()).or_insert(0) -= entry.amount;
        *counts.entry(entry.debit.clone()).or_insert(0) += 1;
        let quarter = entry.day / 92;
        let before = quarters.get(&quarter).copied().unwrap_or(Balance {
            debit: 0,
            credit: 0,
        });
        let after = if entry.amount > 450_000 {
            Balance {
                debit: before.debit + entry.amount,
                credit: before.credit,
            }
        } else {
            Balance {
                debit: before.debit,
                credit: before.credit + entry.amount,
            }
        };
        quarters.insert(quarter, after);
    }
    let (mut total, mut highest, mut busiest) = (0, 0, 0);
    for (name, balance) in &balances {
        total += balance;
        highest = highest.max(*balance);
        busiest = busiest.max(counts.get(name).copied().unwrap_or(0));
    }
    let (mut large, mut small) = (0, 0);
    for balance in quarters.values() {
        large += balance.debit;
        small += balance.credit;
    }
    println!(
        "{} {} {} {busiest} {} {}",
        balances.len(),
        usd(total),
        usd(highest),
        usd(large),
        usd(small)
    );
}
