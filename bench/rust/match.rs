//! Rust counterpart of `bench/match.sfr`: n pseudo-random account events,
//! each applied with a `match` with guards, nested and or-patterns, and
//! ranges.

#[derive(Clone, Copy)]
enum Channel {
    Cash,
    Card,
    Wire,
}

enum Event {
    Deposit { amount: i64, channel: Channel },
    Withdraw { amount: i64 },
    Fee { amount: i64 },
    Interest { rate: i64 },
    Freeze,
    Thaw,
}

fn channel_of(seed: i64) -> Channel {
    match seed % 3 {
        0 => Channel::Cash,
        1 => Channel::Card,
        _ => Channel::Wire,
    }
}

fn event_of(seed: i64) -> Event {
    let amount = seed / 7 % 1000;
    match seed % 13 {
        0..=3 => Event::Deposit {
            amount,
            channel: channel_of(seed / 11),
        },
        4..=7 => Event::Withdraw { amount },
        8 | 9 => Event::Fee {
            amount: amount % 50,
        },
        10 => Event::Interest { rate: amount % 40 },
        11 => Event::Freeze,
        _ => Event::Thaw,
    }
}

fn main() {
    let n: i64 = std::env::args()
        .nth(1)
        .map_or(150_000, |s| s.parse().expect("the size is an integer"));
    let mut balance: i64 = 0;
    let mut frozen = false;
    let mut rejected = 0;
    let mut wire_fees = 0;
    let mut seed: i64 = 1;
    for _ in 0..n {
        seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648;
        match event_of(seed) {
            Event::Deposit {
                amount,
                channel: Channel::Wire,
            } if !frozen => {
                balance += amount - 5;
                wire_fees += 5;
            }
            Event::Deposit {
                amount,
                channel: Channel::Cash | Channel::Card,
            } if !frozen => balance += amount,
            Event::Withdraw { amount } if !frozen && amount <= balance => balance -= amount,
            Event::Deposit { .. } | Event::Withdraw { .. } => rejected += 1,
            Event::Fee { amount: 0 } => {}
            Event::Fee { amount } => balance -= amount.min(balance),
            Event::Interest { rate } => balance += balance.min(1_000_000) * rate / 10_000,
            Event::Freeze => frozen = true,
            Event::Thaw => frozen = false,
        }
    }
    println!("{balance} {rejected} {wire_fees} {frozen}");
}
