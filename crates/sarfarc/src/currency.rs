//! The currency in the type (v0.75): what the type checker hands the
//! interpreter for every place where an amount whose currency is known
//! only while the program runs enters a `money[X]` place.
//!
//! The type checker decides where such a check is needed
//! (`types::currency`), and describes it here as a [`CurrencyCheck`]: the
//! parts of the value that must be in a currency, and the words of the
//! diagnostic. The interpreter runs it on the value, right after the
//! expression that made it, and stops the program with `SFR-E0108` when a
//! part is in another currency. Nothing else in the program can see the
//! value between the two.

use std::collections::HashMap;

use crate::span::Span;

/// Every run-time currency check of a program, by the span of the
/// expression whose value is checked.
pub type CurrencyChecks = HashMap<Span, CurrencyCheck>;

/// One run-time check: the value of an expression, which the type checker
/// knows only as plain `money` in some part, goes to a place whose type
/// names the currency of that part.
#[derive(Debug, Clone, PartialEq)]
pub struct CurrencyCheck {
    /// The parts of the value, [`CurrencyCheck::root`] first among them.
    /// A table, not a tree: a type that holds itself (`struct Node {
    /// kids: [Node] }`) is one entry that names itself.
    pub shapes: Vec<Shape>,
    pub root: usize,
    /// The place the value goes: "parameter `fee` of `payout`".
    pub place: String,
    /// The type of that place: `money[EUR]`, `[money[EUR]]`.
    pub wanted: String,
    /// The expression as written, for the fix.
    pub value: String,
    /// What to write so that the place takes any currency (`fee: money`),
    /// when the place is one the program declares.
    pub plain: Option<String>,
}

/// What a part of a checked value must be.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// Nothing in this part needs a check.
    Any,
    /// An amount in this currency.
    Money(&'static str),
    /// Every element of an array, or every value of a map.
    Each(usize),
    /// A tuple or a struct: each field by position, with its name.
    Fields(Vec<(String, usize)>),
    /// An enum: for each variant, by the name of its run-time shape
    /// (`Option.Some`), its fields by position.
    Variants(Vec<(String, Vec<(String, usize)>)>),
}

/// One step from a checked value to a part of it.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// An element of an array, by position.
    Element(usize),
    /// A value of a map, by its key as `echo` prints it.
    Value(String),
    /// A field of a struct or of a variant, or an element of a tuple.
    Field(String),
}

/// The words of `SFR-E0108`, which the interpreter and the tests share.
/// `path` is where in the value the amount was found, from the value
/// inwards: empty for the value itself.
///
/// For the value itself the fix is the conversion to write around it. For
/// a part of a larger value there is no such call: a part cannot always
/// be written (`m["rent"]` is not SARFAR), and converting one element does
/// not make a `[money]` a `[money[EUR]]`. The message then says which
/// part it is, and the fix that the data must be converted before it gets
/// here.
pub fn wrong_currency(
    check: &CurrencyCheck,
    wanted: &str,
    found: &str,
    path: &[Step],
) -> (String, String) {
    let mut part = String::new();
    for step in path.iter().rev() {
        part.push_str(&match step {
            Step::Element(index) => format!("element {index} of "),
            Step::Value(key) => format!("the value at {key} of "),
            Step::Field(name) if name.chars().all(|c| c.is_ascii_digit()) => {
                format!("part `.{name}` of ")
            }
            Step::Field(name) => format!("field `{name}` of "),
        });
    }
    let amount = if path.is_empty() {
        "this amount".to_string()
    } else {
        format!("{part}`{}`", check.value)
    };
    let message = format!(
        "wrong currency: {} is `{}`, and {amount} is in `{found}`",
        check.place, check.wanted
    );
    let mut fix = if path.is_empty() {
        format!(
            "SARFAR never converts on its own. Convert the amount before it gets here, with a rate you supply: {}. Or refuse the record where it is read.",
            conversions(&check.value, found, wanted, |call| call)
        )
    } else {
        format!(
            "SARFAR never converts on its own. Every amount of `{}` must be in {wanted} before it gets here: where each amount is read or made, convert the ones in another currency with `convert` or `convert_div` and a rate you supply, or refuse the record.",
            check.value
        )
    };
    if let Some(plain) = &check.plain {
        fix.push_str(&format!(
            " If {} is meant to hold any currency, declare it {plain}.",
            check.place
        ));
    }
    (message, fix)
}

/// The two calls that turn `value`, an amount in `from`, into `to`, each
/// put into the whole expression by `whole`. The rate is written as a
/// placeholder that is no expression, so a fix pasted without a rate does
/// not compile, and cannot pick up a variable named `rate` that means
/// something else.
pub fn conversions(value: &str, from: &str, to: &str, whole: impl Fn(String) -> String) -> String {
    let by_mul = whole(format!(
        "convert({value}, \"{to}\", <{to} for 1 {from}>, Rounding.HalfUp)"
    ));
    let by_div = whole(format!(
        "convert_div({value}, \"{to}\", <{from} for 1 {to}>, Rounding.HalfUp)"
    ));
    format!(
        "`{by_mul}` multiplies by the rate (how many {to} one {from} buys), and `{by_div}` divides by it (how many {from} one {to} costs)"
    )
}
