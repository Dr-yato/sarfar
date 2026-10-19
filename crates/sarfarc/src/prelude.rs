//! The prelude (v0.17): `Option` and `Result` with their methods, written in
//! SARFAR (`prelude.sfr`) and declared before every program.
//!
//! The prelude is lexed starting at [`PRELUDE_FIRST_LINE`], so none of its
//! spans can equal a span of the program. Passes key types and rewrites by
//! span, and analysis output leaves the prelude out by line.

use crate::ast::{Item, Program};
use crate::lexer::lex_at;
use crate::parser::parse;

/// First line number of prelude spans: far beyond any real source file.
pub const PRELUDE_FIRST_LINE: u32 = 1_000_000_000;

const SOURCE: &str = include_str!("prelude.sfr");

/// `program` with the prelude's items in front.
pub fn with_prelude(program: Program) -> Program {
    let lexed = lex_at("<prelude>", SOURCE, PRELUDE_FIRST_LINE);
    let parsed = parse("<prelude>", SOURCE, lexed.tokens);
    debug_assert!(
        lexed.diagnostics.is_empty() && parsed.diagnostics.is_empty(),
        "the prelude must parse"
    );
    let mut items: Vec<Item> = parsed.program.items;
    items.extend(program.items);
    Program { items }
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
