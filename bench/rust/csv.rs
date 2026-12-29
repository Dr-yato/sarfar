//! Rust counterpart of `bench/csv.sfr`: a text of n rows is taken apart, row by
//! row and field by field, checked, and written as another text. Amounts are whole
//! cents, read and written by hand, since Rust's standard library has no decimal
//! type.

struct Payment {
    id: i64,
    name: String,
    amount: i64,
    status: String,
}

fn cents(text: &str) -> Result<i64, String> {
    let (whole, part) = text.split_once('.').ok_or("no point")?;
    let whole: i64 = whole.parse().map_err(|_| "not a number")?;
    let part: i64 = part.parse().map_err(|_| "not a number")?;
    Ok(whole * 100 + part)
}

fn shown(cents: i64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

fn row(text: &str) -> Result<Payment, String> {
    let fields: Vec<&str> = text.split(';').collect();
    if fields.len() != 4 {
        return Err("4 fields expected".to_string());
    }
    let id = fields[0].trim().parse().map_err(|_| "not an integer")?;
    let amount = cents(fields[2])?;
    Ok(Payment {
        id,
        name: fields[1].trim().to_string(),
        amount,
        status: fields[3].to_lowercase(),
    })
}

fn main() {
    let n: i64 = std::env::args()
        .nth(1)
        .map_or(30_000, |s| s.parse().expect("the size is an integer"));
    let states = ["Paid", "OPEN", "failed"];
    let mut rows = vec!["id;name;amount;status".to_string()];
    let mut seed: i64 = 9;
    for i in 0..n {
        seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648;
        rows.push(if seed % 50 == 0 {
            format!("{i};broken")
        } else {
            format!(
                "{i}; Customer {} ;{}.{};{}",
                seed % 1000,
                seed % 9000,
                seed / 9000 % 90 + 10,
                states[(seed / 11 % 3) as usize]
            )
        });
    }
    let text = rows.join("\n");
    let mut out = "id,name,amount,balance\n".to_string();
    let (mut total, mut bad, mut skipped) = (0, 0, 0);
    for line in text.split('\n').skip(1) {
        match row(line) {
            Ok(payment) if payment.status == "failed" => skipped += 1,
            Ok(payment) => {
                total += payment.amount;
                out.push_str(&format!(
                    "{},{},{},{}\n",
                    payment.id,
                    payment.name,
                    shown(payment.amount),
                    shown(total)
                ));
            }
            Err(_) => bad += 1,
        }
    }
    println!(
        "{} {} {} {bad} {skipped}",
        text.chars().count(),
        out.chars().count(),
        shown(total)
    );
}
