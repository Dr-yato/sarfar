//! A declaration as it stands in the source, with `mut` added (v0.81
//!), for the fixes of `SFR-E0005`, `SFR-E0012`, and `SFR-E0033`
//! that say to declare a binding `mut`: the line to write, not an example.

use crate::lines::LineIndex;

/// The longest line repeated in a fix.
const MAX_LINE: usize = 200;

/// Where and how to write the `mut` of the declaration of `name` on `line`
/// (1-based) of `source`, whose name is at `column`: the line as it is, its
/// comment and an open bracket included, so that it can be pasted over the
/// old one; or, for a line that is too long or holds more than the
/// declaration, where the word goes.
pub(crate) fn add_mut(source: &str, line: u32, column: u32, name: &str) -> String {
    match declaration(source, line, column) {
        Some(text) if text.len() <= MAX_LINE && !text.contains('`') => {
            format!("on line {line} write `mut {text}`")
        }
        _ => format!("on line {line} write `mut ` in front of the declaration of `{name}`"),
    }
}

/// The text of `line` of `source`, without its indentation, when it starts
/// with a declaration, `name := value` or `(a, b) := value`, that binds the
/// name at `column`: `None` for a parameter, a name in a `match` arm, or a
/// loop variable.
pub(crate) fn declaration(source: &str, line: u32, column: u32) -> Option<&str> {
    let text = LineIndex::new(source).line(line)?;
    let column = text
        .char_indices()
        .nth((column as usize).checked_sub(1)?)
        .map(|(at, _)| at)?;
    let assign = column + text[column..].find(":=")?;
    let start = text.len() - text.trim_start().len();
    let head = text[start..assign].trim_end();
    // Between the start of the line and the name: nothing, or the opening
    // of a pattern, `(a, b) := ...`, `Point(x, y) := ...`.
    let before = text[start..column].trim();
    let pattern = head.ends_with(')')
        && before.contains('(')
        && before
            .chars()
            .all(|c| c.is_alphanumeric() || "_.,:( )".contains(c));
    let plain = before.is_empty() || pattern;
    (plain && !head.contains(['{', '"', '='])).then(|| text[start..].trim_end())
}

#[cfg(test)]
mod tests {
    use super::{add_mut, declaration};

    fn found<'a>(line: &'a str, name: &str) -> Option<&'a str> {
        declaration(line, 1, line.find(name).unwrap() as u32 + 1)
    }

    #[test]
    fn a_declaration_is_the_line_as_it_is() {
        for (line, name, want) in [
            ("    x := 1", "x", "x := 1"),
            (
                "  t: money[EUR] := money(0d, \"EUR\")",
                "t",
                "t: money[EUR] := money(0d, \"EUR\")",
            ),
            ("x := 1 // one", "x", "x := 1 // one"),
            ("x := [", "x", "x := ["),
            ("(a, b) := t", "b", "(a, b) := t"),
            ("Point(x, y) := p", "y", "Point(x, y) := p"),
        ] {
            assert_eq!(found(line, name), Some(want), "{line}");
        }
        assert_eq!(
            add_mut("x := 1 // `a`", 1, 1, "x"),
            "on line 1 write `mut ` in front of the declaration of `x`"
        );
    }

    #[test]
    fn what_is_no_declaration_is_none() {
        for (line, name) in [
            ("f(n: int) -> int {", "n"),
            ("Some(v) { y := v }", "v"),
            ("if a { x := 1 }", "x"),
            ("g := fn(n) { n }", "n"),
            ("for x in xs {", "x"),
        ] {
            assert_eq!(found(line, name), None, "{line}");
        }
    }
}
