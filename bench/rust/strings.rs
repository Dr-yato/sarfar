//! Rust counterpart of `bench/strings.sfr`: n `name:value` records joined
//! into one text, split apart again, and parsed.

fn main() {
    let n: i64 = std::env::args()
        .nth(1)
        .map_or(300_000, |s| s.parse().expect("the size is an integer"));
    let records: Vec<String> = (0..n)
        .map(|i| format!("item{i}:{}", i * 7919 % 10007))
        .collect();
    let text = records.join(",");
    let mut total: i64 = 0;
    let mut sevens = 0;
    let mut longest = String::new();
    for record in text.split(',') {
        let parts: Vec<&str> = record.split(':').collect();
        total += parts[1].parse::<i64>().expect("a number");
        if parts[0].contains('7') {
            sevens += 1;
        }
        if parts[0].chars().count() > longest.chars().count() {
            longest = parts[0].to_uppercase();
        }
    }
    println!("{} {total} {sevens} {longest}", text.chars().count());
}
