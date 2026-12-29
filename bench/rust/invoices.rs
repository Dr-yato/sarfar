//! Rust counterpart of `bench/invoices.sfr`: n orders become invoices, a struct
//! with a `Vec` of lines, whose totals functions compute. Rust has no decimal or
//! money type in its standard library, so amounts are whole cents in an `i64`,
//! rates whole hundredths, and the rounding is written out.

struct Line {
    #[allow(dead_code)]
    item: String,
    price: i64,
    quantity: i64,
    vat: i64,
}

struct Invoice {
    #[allow(dead_code)]
    number: i64,
    #[allow(dead_code)]
    customer: i64,
    lines: Vec<Line>,
    paid: bool,
}

struct Totals {
    net: i64,
    vat: i64,
    gross: i64,
}

/// `cents * hundredths / 100`, rounded half away from zero, for amounts of zero
/// or more.
fn half_up(cents: i64, hundredths: i64) -> i64 {
    (cents * hundredths * 2 + 100) / 200
}

/// The same, rounded half to even.
fn half_even(cents: i64, hundredths: i64) -> i64 {
    let exact = cents * hundredths;
    let (quotient, remainder) = (exact / 100, exact % 100);
    if remainder > 50 || (remainder == 50 && quotient % 2 == 1) {
        quotient + 1
    } else {
        quotient
    }
}

fn line_net(line: &Line) -> i64 {
    let full = line.price * line.quantity;
    if line.quantity >= 10 {
        return full - half_up(full, 5);
    }
    full
}

fn totals_of(invoice: &Invoice) -> Totals {
    let mut net = 0;
    let mut vat = 0;
    for line in &invoice.lines {
        let amount = line_net(line);
        net += amount;
        vat += half_even(amount, line.vat);
    }
    Totals {
        net,
        vat,
        gross: net + vat,
    }
}

fn eur(cents: i64) -> String {
    format!("EUR {}.{:02}", cents / 100, cents % 100)
}

fn main() {
    let n: i64 = std::env::args()
        .nth(1)
        .map_or(12_000, |s| s.parse().expect("the size is an integer"));
    let rates = [19, 7, 0];
    let mut invoices = Vec::new();
    let mut seed: i64 = 5;
    for number in 0..n {
        let mut lines = Vec::new();
        for _ in 0..number % 5 + 2 {
            seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648;
            lines.push(Line {
                item: format!("article {}", seed % 400),
                price: seed % 50_000,
                quantity: seed / 50_000 % 12 + 1,
                vat: rates[(seed / 7 % 3) as usize],
            });
        }
        invoices.push(Invoice {
            number,
            customer: seed % 300,
            lines,
            paid: seed % 4 == 0,
        });
    }
    let (mut net, mut vat, mut open, mut largest, mut reminders) = (0, 0, 0, 0, 0);
    for invoice in &invoices {
        let totals = totals_of(invoice);
        net += totals.net;
        vat += totals.vat;
        if !invoice.paid {
            open += totals.gross;
            if totals.gross > 250_000 {
                reminders += 1;
            }
        }
        largest = largest.max(totals.gross);
    }
    println!(
        "{} {} {} {} {} {reminders}",
        invoices.len(),
        eur(net),
        eur(vat),
        eur(open),
        eur(largest)
    );
}
