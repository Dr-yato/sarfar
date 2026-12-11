//! Lines of source text (v0.47), for everything that turns a position into
//! text or text into a position: diagnostics' snippets, the formatter,
//! editor navigation, and the language server's UTF-16 positions.
//!
//! `\n`, `\r\n`, and a lone `\r` each end a line, as in the lexer (which
//! numbers lines this way) and in the Language Server Protocol. `str::lines`
//! does not treat a lone `\r` as a break, so it must not be used for source
//! positions.
//!
//! Lines are 1-based and columns count Unicode scalar values, as in every
//! [`Span`](crate::Span). LSP positions are 0-based, in UTF-16 code units.

use crate::span::Pos;

/// Where each line of a text starts, to find a line by number or a
/// position's byte offset.
#[derive(Debug, Clone)]
pub struct LineIndex<'a> {
    text: &'a str,
    /// Byte offset of the start of each line. A final line break starts one
    /// more, empty, line, as an editor shows it.
    starts: Vec<usize>,
}

impl<'a> LineIndex<'a> {
    pub fn new(text: &'a str) -> LineIndex<'a> {
        let mut starts = vec![0];
        let bytes = text.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'\n' => starts.push(i + 1),
                b'\r' if bytes.get(i + 1) == Some(&b'\n') => {
                    starts.push(i + 2);
                    i += 1;
                }
                b'\r' => starts.push(i + 1),
                _ => {}
            }
            i += 1;
        }
        LineIndex { text, starts }
    }

    /// The number of lines, counting the empty one after a final line break.
    pub fn len(&self) -> usize {
        self.starts.len()
    }

    /// Always false: even empty text has one (empty) line.
    pub fn is_empty(&self) -> bool {
        false
    }

    /// The text of 1-based line `number`, without its line break.
    pub fn line(&self, number: u32) -> Option<&'a str> {
        let index = (number as usize).checked_sub(1)?;
        let start = *self.starts.get(index)?;
        let end = self
            .starts
            .get(index + 1)
            .copied()
            .unwrap_or(self.text.len());
        let line = &self.text[start..end];
        let line = line.strip_suffix('\n').unwrap_or(line);
        Some(line.strip_suffix('\r').unwrap_or(line))
    }

    /// The byte offset of `pos` (1-based line, scalar column). A column past
    /// the end of its line is the end of the line, before its break.
    pub fn offset(&self, pos: Pos) -> Option<usize> {
        let index = (pos.line as usize).checked_sub(1)?;
        let start = *self.starts.get(index)?;
        let line = self.line(pos.line)?;
        let column = (pos.column as usize).checked_sub(1)?;
        Some(
            start
                + line
                    .char_indices()
                    .nth(column)
                    .map_or(line.len(), |(i, _)| i),
        )
    }

    /// `pos` as an LSP position: 0-based line, and the UTF-16 code units
    /// before the column. A column past the end of its line counts one unit
    /// for each column beyond it.
    pub fn to_utf16(&self, pos: Pos) -> (u32, u32) {
        let line = pos.line.saturating_sub(1);
        let text = self.line(pos.line).unwrap_or_default();
        (line, utf16_column(text, pos.column))
    }

    /// An LSP position (0-based line, UTF-16 units) as a 1-based line and
    /// scalar column. Units inside a character, or past the end of the
    /// line, stop at the character or the end.
    pub fn from_utf16(&self, line: u32, units: u32) -> Pos {
        let number = line.saturating_add(1);
        let text = self.line(number).unwrap_or_default();
        Pos::new(number, scalar_column(text, units) + 1)
    }
}

/// UTF-16 offset of the 1-based scalar `column` in `line`.
pub fn utf16_column(line: &str, column: u32) -> u32 {
    let scalars = column.saturating_sub(1) as usize;
    let before: usize = line.chars().take(scalars).map(char::len_utf16).sum();
    // Past the end of the line (an end column after the last character).
    let extra = scalars.saturating_sub(line.chars().count());
    u32::try_from(before + extra).unwrap_or(u32::MAX)
}

/// 0-based scalar column of the UTF-16 offset `units` in `line`.
pub fn scalar_column(line: &str, units: u32) -> u32 {
    let mut seen = 0u32;
    let mut column = 0u32;
    for ch in line.chars() {
        if seen >= units {
            break;
        }
        seen += ch.len_utf16() as u32;
        column += 1;
    }
    column
}

/// The lines of `text` without their line breaks: like `str::lines`, a
/// final line break does not start another line; unlike it, a lone `\r`
/// ends a line.
pub fn lines(text: &str) -> impl Iterator<Item = &str> {
    let index = LineIndex::new(text);
    let mut count = index.len();
    if text.is_empty() || text.ends_with(['\n', '\r']) {
        count -= 1;
    }
    (1..=count as u32).map(move |n| index.line(n).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_convert_between_scalars_and_utf16() {
        let line = "a😀b";
        assert_eq!(utf16_column(line, 1), 0);
        assert_eq!(utf16_column(line, 3), 3);
        assert_eq!(utf16_column(line, 4), 4);
        // Past the end: one unit per column.
        assert_eq!(utf16_column(line, 6), 6);
        assert_eq!(scalar_column(line, 3), 2);
        assert_eq!(scalar_column(line, 0), 0);
        // Inside the emoji: after it.
        assert_eq!(scalar_column(line, 2), 2);
    }

    #[test]
    fn lines_are_numbered_like_the_lexer_numbers_them() {
        for text in ["a\nb\r\nc\rd", "a\rb\rc\rd", "a\r\nb\r\nc\r\nd"] {
            let lexed = crate::lexer::lex("t.sfr", text);
            let idents: Vec<(u32, &str)> = lexed
                .tokens
                .iter()
                .filter_map(|t| match &t.kind {
                    crate::lexer::TokenKind::Ident(name) => {
                        Some((t.span.start.line, name.as_str()))
                    }
                    _ => None,
                })
                .collect();
            let index = LineIndex::new(text);
            for (line, name) in idents {
                assert_eq!(index.line(line), Some(name), "{text:?}");
            }
        }
    }
}
