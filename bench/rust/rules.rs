//! Rust counterpart of `bench/rules.sfr`: n orders are held against a list of
//! rules, an enum, told apart with `match`. Amounts are whole cents and rates
//! whole hundredths.

enum Rule {
    MaxAmount { limit: i64 },
    Country { code: String },
    MinAge { days: i64 },
    Discount { from: i64, rate: i64 },
    Blocked { customer: i64 },
}

enum Decision {
    Pass,
    Review(usize),
    Reduce(i64),
    Reject,
}

struct Order {
    customer: i64,
    country: String,
    age: i64,
    amount: i64,
}

fn decide(rule: &Rule, order: &Order) -> Decision {
    match rule {
        Rule::MaxAmount { limit } if order.amount > *limit => Decision::Review(1),
        Rule::Country { code } if order.country == *code => Decision::Review(2),
        Rule::MinAge { days } if order.age < *days => Decision::Review(3),
        // Rounded half away from zero; no amount is below zero.
        Rule::Discount { from, rate } if order.amount >= *from => {
            Decision::Reduce((order.amount * rate * 2 + 100) / 200)
        }
        Rule::Blocked { customer } if *customer == order.customer => Decision::Reject,
        _ => Decision::Pass,
    }
}

fn main() {
    let n: i64 = std::env::args()
        .nth(1)
        .map_or(30_000, |s| s.parse().expect("the size is an integer"));
    let rules = [
        Rule::Blocked { customer: 13 },
        Rule::Country {
            code: "XX".to_string(),
        },
        Rule::MinAge { days: 14 },
        Rule::MaxAmount { limit: 90_000 },
        Rule::Discount {
            from: 20_000,
            rate: 3,
        },
        Rule::Blocked { customer: 77 },
    ];
    let countries = ["DE", "FR", "XX", "IT", "ES"];
    let mut reviews = [0; 4];
    let (mut rejected, mut passed, mut sum) = (0, 0, 0);
    let mut seed: i64 = 17;
    for _ in 0..n {
        seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648;
        let order = Order {
            customer: seed % 500,
            country: countries[(seed / 500 % 5) as usize].to_string(),
            age: seed / 2500 % 365,
            amount: seed / 1000 % 100_000,
        };
        let mut due = order.amount;
        let mut good = true;
        for rule in &rules {
            match decide(rule, &order) {
                Decision::Pass => passed += 1,
                Decision::Review(reason) => reviews[reason] += 1,
                Decision::Reduce(by) => due -= by,
                Decision::Reject => {
                    rejected += 1;
                    good = false;
                    break;
                }
            }
        }
        if good {
            sum += due;
        }
    }
    println!(
        "{passed} {} {} {} {rejected} EUR {}.{:02}",
        reviews[1],
        reviews[2],
        reviews[3],
        sum / 100,
        sum % 100
    );
}
