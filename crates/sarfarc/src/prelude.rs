//! The prelude (v0.17): `Option` and `Result` with their methods, since
//! v0.25 `map`, `filter`, `fold`, `any`, and `all`, since v0.33 `count`,
//! `position`, and `sort_by`, since v0.35 combinator methods on
//! `Option` and `Result`, and since v0.61 `hex`, `oct`, and `bin`, written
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
/// prelude's types, `Option` and `Result`, are always there.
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

    #[test]
    fn the_prelude_parses_cleanly() {
        let lexed = lex_at("<prelude>", SOURCE, PRELUDE_FIRST_LINE);
        assert!(lexed.diagnostics.is_empty(), "{:?}", lexed.diagnostics);
        let parsed = parse("<prelude>", SOURCE, lexed.tokens);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    }
}
