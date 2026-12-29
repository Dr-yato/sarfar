//! The brackets left open before the cursor (v0.57), for completion and
//! signature help in code that does not parse yet.
//!
//! The text is read from its start to the cursor, so a call opened on an
//! earlier line is seen as well as one opened on the cursor's line.
//! Strings, with their interpolations, and `//` comments are passed over;
//! a closing bracket that does not match the innermost open one is
//! ignored, as v0.54 did.

use crate::lines::LineIndex;
use crate::span::Pos;

/// A bracket that is open at the cursor.
#[derive(Debug, Clone)]
pub(super) struct Open {
    /// What closes it: `)`, `]`, or `}`.
    pub close: char,
    /// Where it is.
    pub at: Pos,
    /// Commas directly inside it, before the cursor.
    pub commas: usize,
    /// Index into [`Scan::text`] where the argument the cursor is in
    /// starts: just after the bracket, or after its last comma.
    pub arg: usize,
}

/// What [`scan`] found before the cursor.
pub(super) struct Scan {
    /// The open brackets, outermost first.
    pub open: Vec<Open>,
    /// The cursor is inside a string, or one of its interpolations, that
    /// is not closed yet.
    pub in_string: bool,
    /// The text read, as scalars, with `\n` between lines.
    text: Vec<char>,
}

impl Scan {
    /// The text of the argument `open` holds the cursor in, up to the cursor.
    pub fn arg_text(&self, open: &Open) -> String {
        self.text[open.arg.min(self.text.len())..].iter().collect()
    }

    /// What closes the brackets the cursor's statement leaves open,
    /// innermost first: every bracket opened after the last `{` opened on
    /// an earlier line, which is a block the rest of the file closes. So
    /// `max(` on one line and `cou` on the next get `)`, and a closure
    /// opened on the cursor's line, `map(xs, fn(x) { x.`, gets `})`.
    /// `None` when nothing is open there.
    pub fn closers(&self, line: u32) -> Option<String> {
        let from = self
            .open
            .iter()
            .rposition(|o| o.close == '}' && o.at.line < line)
            .map_or(0, |i| i + 1);
        let rest = &self.open[from..];
        (!rest.is_empty()).then(|| rest.iter().rev().map(|o| o.close).collect())
    }
}

/// Read `source` from its start to scalar `cursor` of line `line`.
pub(super) fn scan(source: &str, line: u32, cursor: usize) -> Scan {
    let lines = LineIndex::new(source);
    let mut text: Vec<(char, Pos)> = Vec::new();
    for number in 1..=line {
        let Some(content) = lines.line(number) else {
            break;
        };
        let chars = content.chars().enumerate().map(|(i, c)| (c, i));
        let taken: Vec<(char, usize)> = if number == line {
            chars.take(cursor).collect()
        } else {
            chars.collect()
        };
        let width = taken.len();
        text.extend(
            taken
                .into_iter()
                .map(|(c, i)| (c, Pos::new(number, i as u32 + 1))),
        );
        if number < line {
            text.push(('\n', Pos::new(number, width as u32 + 1)));
        }
    }
    let chars: Vec<char> = text.iter().map(|(c, _)| *c).collect();
    let mut open: Vec<Open> = Vec::new();
    let mut in_string = false;
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '"' => match skip_string(&chars, i + 1) {
                Some(next) => {
                    i = next;
                    continue;
                }
                None => {
                    in_string = true;
                    break;
                }
            },
            '/' if chars.get(i + 1) == Some(&'/') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            c @ ('(' | '[' | '{') => open.push(Open {
                close: match c {
                    '(' => ')',
                    '[' => ']',
                    _ => '}',
                },
                at: text[i].1,
                commas: 0,
                arg: i + 1,
            }),
            c @ (')' | ']' | '}') => {
                if open.last().is_some_and(|o| o.close == c) {
                    open.pop();
                }
            }
            ',' => {
                if let Some(top) = open.last_mut() {
                    top.commas += 1;
                    top.arg = i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    Scan {
        open,
        in_string,
        text: chars,
    }
}

/// The index just past the text over several lines (v0.92) whose three
/// quotes end at `i`, or `None` when the source ends inside it.
fn skip_lines(chars: &[char], mut i: usize) -> Option<usize> {
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 2,
            '"' if chars[i..].starts_with(&['"'; 3]) => return Some(i + 3),
            '{' => i = skip_interpolation(chars, i + 1)?,
            _ => i += 1,
        }
    }
    None
}

/// The index just past the string whose text starts at `i`, or `None`
/// when the text ends inside it. A string cannot hold a line break, so
/// one ends it (the lexer reports that). `{` starts an interpolation.
fn skip_string(chars: &[char], mut i: usize) -> Option<usize> {
    if chars[i..].starts_with(&['"'; 2]) {
        return skip_lines(chars, i + 2);
    }
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 2,
            '"' => return Some(i + 1),
            '\n' => return Some(i),
            '{' => i = skip_interpolation(chars, i + 1)?,
            _ => i += 1,
        }
    }
    None
}

/// The index just past the `}` that ends the interpolation whose code
/// starts at `i`, or `None` when the text ends inside it. As in the
/// lexer, an interpolation ends at its first `}` outside a string.
fn skip_interpolation(chars: &[char], mut i: usize) -> Option<usize> {
    while i < chars.len() {
        match chars[i] {
            '"' => {
                i = skip_string(chars, i + 1)?;
                continue;
            }
            '}' => return Some(i + 1),
            _ => {}
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn closers(source: &str, line: u32, cursor: usize) -> Option<String> {
        scan(source, line, cursor).closers(line)
    }

    #[test]
    fn brackets_of_the_cursors_line_close_innermost_first() {
        let src = "main {\n    echo(map(&xs, fn(x) { x.\n}\n";
        assert_eq!(closers(src, 2, 28).as_deref(), Some("}))"));
        assert_eq!(closers("main {\n    x := 1\n}\n", 2, 10), None);
    }

    #[test]
    fn a_call_opened_on_an_earlier_line_is_closed_too() {
        let src = "main {\n    total := max(\n        1,\n        cou\n    echo(total)\n}\n";
        let scanned = scan(src, 4, 11);
        assert_eq!(scanned.closers(4).as_deref(), Some(")"));
        let call = scanned.open.last().unwrap();
        assert_eq!(call.at, Pos::new(2, 17));
        assert_eq!(call.commas, 1);
        assert_eq!(scanned.arg_text(call), "\n        cou");
    }

    #[test]
    fn strings_interpolations_and_comments_are_passed_over() {
        // `\{` is a brace in the text; `{` starts an interpolation, which
        // ends at its first `}`.
        let src = "main {\n    // (\n    echo(\"(\\{\", \"{f(\"(\")}\", p.\n}\n";
        let scanned = scan(src, 3, 30);
        assert!(!scanned.in_string);
        assert_eq!(scanned.closers(3).as_deref(), Some(")"));
        assert_eq!(scanned.open.last().unwrap().commas, 2);
        let open = scan("main {\n    echo(\"ab {x}", 2, 16);
        assert!(open.in_string);
        // A text over several lines, with a quote in it.
        let src = "main {\n    f(\"\"\"\n    (\" {g(\"(\")}\n    \"\"\", p.\n}\n";
        assert!(scan(src, 3, 9).in_string);
        let scanned = scan(src, 4, 11);
        assert!(!scanned.in_string);
        assert_eq!(scanned.closers(4).as_deref(), Some(")"));
        assert_eq!(scanned.open.last().unwrap().commas, 1);
    }

    #[test]
    fn a_block_closed_later_is_left_alone() {
        // The closure's `{` is on an earlier line: the rest of the file
        // closes it, so only what the cursor's line opens is closed.
        let src = "main {\n    f(fn(x) {\n        g(x.\n    })\n}\n";
        assert_eq!(closers(src, 3, 12).as_deref(), Some(")"));
    }
}
