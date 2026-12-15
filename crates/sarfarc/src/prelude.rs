//! The prelude (v0.17): `Option` and `Result` with their methods, since
//! v0.25 `map`, `filter`, `fold`, `any`, and `all`, since v0.33 `count`,
//! `position`, and `sort_by`, since v0.35 combinator methods on
//! `Option` and `Result`, since v0.61 `hex`, `oct`, and `bin`, since
//! v0.70 the `Rounding` and `Leftover` enums of money arithmetic, and since
//! v0.73 the `MonthEnd` and `DayCount` enums of date arithmetic, written
//! in SARFAR (`prelude.sfr`) and declared before every program.
//!
//! The prelude is lexed starting at [`PRELUDE_FIRST_LINE`], so none of its
//! spans can equal a span of the program. Passes key types and rewrites by
//! span, and analysis output leaves the prelude out by line.

use std::collections::HashSet;

use crate::ast::{Item, Program};
use crate::lexer::lex_at;
use crate::parser::parse;

/// First line number of prelude spans: far beyond any real source file.
pub const PRELUDE_FIRST_LINE: u32 = 1_000_000_000;

const SOURCE: &str = include_str!("prelude.sfr");

/// `program` with the prelude's items in front. A prelude function whose
/// name the program declares itself, as a function, type, or trait, is left
/// out, so adding one to the prelude never breaks a program (v0.25). The
/// prelude's types, `Option`, `Result`, `Rounding`, `Leftover`, `MonthEnd`,
/// and `DayCount`, are always there.
pub fn with_prelude(program: Program) -> Program {
    let lexed = lex_at("<prelude>", SOURCE, PRELUDE_FIRST_LINE);
    let parsed = parse("<prelude>", SOURCE, lexed.tokens);
    debug_assert!(
        lexed.diagnostics.is_empty() && parsed.diagnostics.is_empty(),
        "the prelude must parse"
    );
    let taken: HashSet<&str> = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Function(f) => Some(f.name.as_str()),
            Item::Struct(s) => Some(s.name.as_str()),
            Item::Enum(e) => Some(e.name.as_str()),
            Item::Trait(t) => Some(t.name.as_str()),
            Item::Const(c) => Some(c.name.as_str()),
            _ => None,
        })
        .collect();
    // Methods a program adds to `Option` or `Result` replace the prelude's
    // methods of the same name (v0.35).
    let own_methods: HashSet<(&str, &str)> = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Impl(block) => Some(block),
            _ => None,
        })
        .flat_map(|block| {
            block
                .methods
                .iter()
                .map(move |m| (block.type_name.as_str(), m.name.as_str()))
        })
        .collect();
    let mut items: Vec<Item> = parsed
        .program
        .items
        .into_iter()
        .filter(|item| !matches!(item, Item::Function(f) if taken.contains(f.name.as_str())))
        .map(|item| match item {
            Item::Impl(mut block) if block.trait_name.is_none() => {
                let type_name = block.type_name.clone();
                block
                    .methods
                    .retain(|m| !own_methods.contains(&(type_name.as_str(), m.name.as_str())));
                Item::Impl(block)
            }
            other => other,
        })
        .collect();
    items.extend(program.items);
    Program { items }
}

/// The prelude's items, as they are before any program is added.
pub(crate) fn items() -> Vec<Item> {
    let lexed = lex_at("<prelude>", SOURCE, PRELUDE_FIRST_LINE);
    parse("<prelude>", SOURCE, lexed.tokens).program.items
}

/// True for a line that belongs to the prelude.
pub fn in_prelude(line: u32) -> bool {
    line >= PRELUDE_FIRST_LINE
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The variants of the prelude enum `name`, in order.
    fn variants(name: &str) -> Vec<String> {
        items()
            .into_iter()
            .find_map(|item| match item {
                Item::Enum(e) if e.name == name => Some(e),
                _ => None,
            })
            .unwrap_or_else(|| panic!("the prelude has no enum `{name}`"))
            .variants
            .iter()
            .map(|v| {
                assert!(v.fields.is_empty(), "`{name}.{}` holds a value", v.name);
                v.name.clone()
            })
            .collect()
    }

    #[test]
    fn rounding_and_leftover_are_the_enums_the_built_ins_read() {
        // The interpreter reads a `Rounding` by its variant's name, and the
        // ownership checker copies these two enums because they hold
        // nothing: both must stay true of the prelude's text.
        let rounding: Vec<&str> = crate::decimal::Rounding::ALL
            .iter()
            .map(|r| r.name())
            .collect();
        assert_eq!(variants("Rounding"), rounding);
        let leftover: Vec<&str> = crate::money::Leftover::ALL
            .iter()
            .map(|l| l.name())
            .collect();
        assert_eq!(variants("Leftover"), leftover);
        for name in ["Rounding", "Leftover"] {
            assert!(crate::ast::is_rounding_enum(name));
            let generic = items().into_iter().any(
                |item| matches!(item, Item::Enum(e) if e.name == name && !e.type_params.is_empty()),
            );
            assert!(!generic, "`{name}` takes a type parameter");
        }
        assert!(!crate::ast::is_rounding_enum("Option"));
    }

    #[test]
    fn month_end_and_day_count_are_the_enums_the_date_built_ins_read() {
        // v0.73: read by variant name at run time, and copied because they
        // hold nothing.
        let month_end: Vec<&str> = crate::date::MonthEnd::ALL
            .iter()
            .map(|r| r.name())
            .collect();
        assert_eq!(variants("MonthEnd"), month_end);
        let day_count: Vec<&str> = crate::date::DayCount::ALL
            .iter()
            .map(|c| c.name())
            .collect();
        assert_eq!(variants("DayCount"), day_count);
        for name in ["MonthEnd", "DayCount"] {
            assert!(crate::ast::is_rounding_enum(name));
            assert!(crate::ast::Type::Enum(name.into(), Vec::new()).is_copy());
        }
        assert!(crate::ast::Type::Named("date".into(), Vec::new()).is_copy());
        assert!(crate::ast::Type::Date.is_copy());
    }

    #[test]
    fn the_prelude_parses_cleanly() {
        let lexed = lex_at("<prelude>", SOURCE, PRELUDE_FIRST_LINE);
        assert!(lexed.diagnostics.is_empty(), "{:?}", lexed.diagnostics);
        let parsed = parse("<prelude>", SOURCE, lexed.tokens);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    }
}
