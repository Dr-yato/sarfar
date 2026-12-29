//! Doc comments (v0.94): `///` on the lines directly above a declaration is
//! the author's text about it.
//!
//! The text is the author's. The compiler does not check it, so wherever it
//! is shown to somebody who did not open the source, a person at a tool or a
//! model that is told what a tool does, it is a quote ([`Doc::quoted`]) under
//! a heading of SARFAR's own words. Every line of it stands behind `> `, so
//! none of it can pass for the server's words or for a contract, and a
//! character that a reader does not see is shown as its number.
//!
//! Nothing else in the language reads a doc comment: a program means the same
//! with and without it. So a `///` that documents nothing is no error. It is
//! the ordinary comment it always was, `sarfar check` says so with a warning
//! (`SFR-E0145`), and the formatter writes it as `//`.

use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::diagnostics::{Diagnostic, ErrorId, Severity, MAX_DIAGNOSTICS};
use crate::lexer::Comment;
use crate::lines::LineIndex;
use crate::span::{Pos, Span};

/// The most characters of a doc comment that are told. A tool's description
/// is read by a model in every conversation that has the tool, and some hosts
/// cut one of 2,048 characters.
pub const MAX_TOLD: usize = 2_000;

/// The columns of a terminal that a marked text keeps to.
const COLUMNS: usize = 80;

/// An author's text as [`Doc::told`] gives it, for a terminal: every line
/// begins with `mark`. A line that is too long goes on in the next one, which
/// has the mark too: broken by the terminal it would go on at the left edge,
/// where SARFAR's own lines begin.
pub fn marked(text: &str, mark: &str) -> String {
    let room = COLUMNS - mark.len() - 1;
    let mut out = String::new();
    for line in text.split('\n') {
        let mut rest = line;
        loop {
            // The place after the last letter that fits, and after the last
            // space before it. Letters of some scripts take two columns.
            let (mut columns, mut end, mut space) = (0, 0, 0);
            for (at, c) in rest.char_indices() {
                columns += if c < '\u{1100}' { 1 } else { 2 };
                if columns > room {
                    break;
                }
                end = at + c.len_utf8();
                if c == ' ' && !rest[..at].trim().is_empty() {
                    space = end;
                }
            }
            if end < rest.len() && space > 0 && !rest[end..].starts_with(' ') {
                end = space;
            }
            out.push_str(format!("{mark} {}", &rest[..end]).trim_end());
            out.push('\n');
            if end == rest.len() {
                break;
            }
            rest = rest[end..].trim_start_matches(' ');
        }
    }
    out
}

/// What stands above a quoted text, in SARFAR's own words, before a `:`.
pub const HEADING: &str = "Author's note, not checked by SARFAR";

/// The text of one declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Doc {
    /// The lines without `///` and one space after it, joined with `\n`; no
    /// empty line before the first or after the last.
    pub text: String,
    /// From the first `///` to the end of the last.
    pub span: Span,
}

impl Doc {
    /// The text as it is told: nothing in it is hidden, and of a long one
    /// the first [`MAX_TOLD`] characters, up to a space, with ` …`.
    pub fn told(&self) -> String {
        cut(&close(&visible(&self.text))).0
    }

    /// The text for a place that shows Markdown, or gives plain text to a
    /// model: a heading that says whose words follow, and the words as a
    /// quote. Of Markdown only code in backticks and a list with `- ` work:
    /// everything else stays the characters it is written with, so whoever
    /// sees it shown reads what a model reads.
    pub fn quoted(&self) -> String {
        let (text, whole) = cut(&close(&visible(&self.text)));
        let mut out = String::from(HEADING);
        out.push_str(if whole { ":" } else { " (its beginning):" });
        for line in text.split('\n') {
            out.push_str("\n> ");
            out.push_str(&plain(line));
        }
        out
    }
}

/// The widest gap in a line that is told.
const MAX_GAP: usize = 40;

/// `text` without room to put something where nobody looks: at most
/// [`MAX_GAP`] spaces in a row, and one empty line.
fn close(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut spaces, mut breaks) = (0, 0);
    for c in text.chars() {
        spaces = if c == ' ' { spaces + 1 } else { 0 };
        breaks = if c == '\n' { breaks + 1 } else { 0 };
        if spaces <= MAX_GAP && breaks <= 2 {
            out.push(c);
        }
    }
    out
}

/// `text` cut at [`MAX_TOLD`] characters, and whether that is all of it.
fn cut(text: &str) -> (String, bool) {
    let Some((end, _)) = text.char_indices().nth(MAX_TOLD) else {
        return (text.to_string(), true);
    };
    let head = &text[..end];
    // Not in the middle of a word, unless the word is most of it.
    let end = head
        .rfind([' ', '\n'])
        .filter(|at| *at > end / 2)
        .unwrap_or(end);
    (format!("{} …", head[..end].trim_end()), false)
}

/// Whether a character is one a reader does not see, or that changes how the
/// others are shown. As for the question of an approval, but a mark over the
/// letter before it is allowed: many languages are written with them.
fn unseen(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_control();
    }
    let code = c as u32;
    crate::json::unprintable(c)
        || c.is_whitespace()
        // Blank letters, joiners, and the selectors that change the letter
        // before them: ways to write what a model reads and nobody sees.
        || matches!(code, 0x034F | 0x115F | 0x1160 | 0x17B4 | 0x17B5 | 0x180B..=0x180F | 0x2800 | 0x3164 | 0xFFA0 | 0x13441 | 0x13442 | 0x1D159 | 0xFE00..=0xFE0F | 0xE0000..=0xE0FFF)
        // What Rust's tables call not printable, or a mark over the letter
        // before it. The blocks here are those of the scripts in use, whose
        // marks are read.
        || (c.escape_debug().next() == Some('\\')
            && !matches!(code, 0x0300..=0x1CFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20F0 | 0x302A..=0x302F | 0x3099 | 0x309A | 0xA66F..=0xABFF | 0xFE20..=0xFE2F))
}

/// The most marks over one letter that are shown. Written languages need
/// four or five; more of them cover the lines above and below.
const MAX_MARKS: usize = 5;

/// Whether `c`, which is not [`unseen`], is a mark over the letter before it.
fn mark(c: char) -> bool {
    !c.is_ascii() && c.escape_debug().next() == Some('\\')
}

/// `text` with every `unseen` character but the line break as its number,
/// `\u{200b}`, and a tab as a space. Also for what else of a program is
/// shown to somebody who did not open it: a rule, the name of a file.
pub fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut marks = 0;
    for c in text.chars() {
        marks = if mark(c) { marks + 1 } else { 0 };
        match c {
            '\n' => out.push('\n'),
            '\t' => out.push(' '),
            c if unseen(c) || marks > MAX_MARKS => out.extend(c.escape_unicode()),
            c => out.push(c),
        }
    }
    out
}

/// A line of the text as Markdown that shows it as it is written: code in
/// single backticks is code, a `- ` begins a point of a list, and nothing
/// else is anything. What Markdown would take away or change is what a
/// person would not see and a model would read: the word after `~~~`, a cell
/// too many in a table, `&#x202e;`.
fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    // What begins a block does so at the beginning of a line, or of a point
    // of a list.
    loop {
        let text = rest.trim_start_matches(' ');
        out.push_str(&rest[..rest.len() - text.len()]);
        rest = text;
        match text.strip_prefix("- ") {
            Some(point) if !point.trim_start().is_empty() => {
                out.push_str("- ");
                rest = point;
            }
            _ => break,
        }
    }
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits > 0 && rest[digits..].starts_with(['.', ')']) {
        // `7. x` would be the first point of a list, or the next.
        if rest[digits + 1..].is_empty() || rest[digits + 1..].starts_with(' ') {
            out.push_str(&rest[..digits]);
            out.push('\\');
            out.push_str(&rest[digits..=digits]);
            rest = &rest[digits + 1..];
        }
    } else if block(rest) {
        out.push('\\');
        out.push_str(&rest[..1]);
        rest = &rest[1..];
    }
    // The text up to the next code.
    let mut text = 0;
    while let Some(open) = rest[text..].find('`').map(|at| at + text) {
        let ticks = rest.len() - open - rest[open..].trim_start_matches('`').len();
        let end = rest[open + 1..].find('`').map(|at| at + open + 1);
        match end {
            Some(end) if ticks == 1 && !rest[end + 1..].starts_with('`') => {
                words(&mut out, &rest[..open]);
                code(&mut out, &rest[open + 1..end]);
                rest = &rest[end + 1..];
                text = 0;
            }
            _ => text = open + ticks,
        }
    }
    words(&mut out, rest);
    out
}

/// Whether a line that begins with `text` would be a heading, a quote, a
/// rule, the line under a heading, or a point of a list.
fn block(text: &str) -> bool {
    let only = |mark: char| text.starts_with(mark) && text.chars().all(|c| c == mark || c == ' ');
    text.starts_with(['#', '>']) || text == "+" || text.starts_with("+ ") || only('-') || only('=')
}

/// `text`, which has no backtick, as code. Two of them side by side would be
/// something else, so a space keeps them apart.
fn code(out: &mut String, text: &str) {
    if out.ends_with('`') {
        out.push(' ');
    }
    out.push('`');
    out.push_str(text);
    out.push('`');
}

/// The text of a line between two pieces of code. An address in it stands as
/// code: many viewers make a link of one wherever else it stands, also
/// behind a backslash.
fn words(out: &mut String, text: &str) {
    let part = |c: char| c.is_alphanumeric() || "-._~:/?#@!$&*+=%|\\".contains(c);
    let mut before = None;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let run = match before {
            Some(c) if part(c) => 0,
            _ => rest.find(|c| !part(c)).unwrap_or(rest.len()),
        };
        let word = rest[..run].trim_end_matches(['.', ':', '!', '?']);
        if address(word) {
            code(out, word);
            before = word.chars().next_back();
            rest = &rest[word.len()..];
            // The end of the sentence, which `part` would go on with.
            let marks = rest.len() - rest.trim_start_matches(['.', ':', '!', '?']).len();
            out.push_str(&rest[..marks]);
            rest = &rest[marks..];
            continue;
        }
        let next = rest[c.len_utf8()..].chars().next();
        let escapes = match c {
            '`' | '[' | ']' | '<' | '~' | '|' => true,
            '\\' => next.is_none_or(|c| c.is_ascii_punctuation()),
            // `&#x202e;` and `&lt;`.
            '&' => next.is_some_and(|c| c == '#' || c.is_ascii_alphanumeric()),
            // `a * b` and `net_total` are nothing.
            '*' => !(space(before) && space(next)) || before.is_none(),
            '_' => !(letter(before) && letter(next)),
            _ => false,
        };
        if escapes {
            out.push('\\');
        }
        out.push(c);
        before = Some(c);
        rest = &rest[c.len_utf8()..];
    }
}

fn space(c: Option<char>) -> bool {
    c.is_none_or(char::is_whitespace)
}

fn letter(c: Option<char>) -> bool {
    c.is_some_and(char::is_alphanumeric)
}

/// Whether a viewer may make a link of `word`: `http://a`, `www.a`, `a@b`,
/// `example.com`.
fn address(word: &str) -> bool {
    let host = |(at, _): (usize, &str)| {
        let (before, after) = (&word[..at], &word[at + 1..]);
        let end = after.chars().take_while(|c| c.is_alphabetic()).count();
        letter(before.chars().next_back()) && end >= 2
    };
    let www = |(at, _)| at + 4 < word.len();
    word.contains("://")
        || word.match_indices("www.").any(www)
        || word.match_indices('.').any(host)
        || word
            .match_indices('@')
            .any(|(at, _)| at > 0 && at + 1 < word.len())
}

/// The doc comments of a program, or of one file.
#[derive(Debug, Clone, Default)]
pub struct Docs {
    /// Each by where the name it is about is declared.
    by_place: HashMap<Pos, Doc>,
    /// What an author has to know: see [`Docs::warnings`].
    warnings: Vec<Diagnostic>,
}

/// A declaration that a doc comment may stand above.
struct Place {
    name: Pos,
    /// Where its first word is.
    start: Pos,
    /// For an entry: the line of the function itself. A comment between
    /// `@entry` and the function belongs to it too.
    body_line: Option<u32>,
}

/// Whether a comment is one: three slashes and not four, so that a line of
/// slashes stays a line.
fn is_doc(text: &str) -> bool {
    text.strip_prefix("///")
        .is_some_and(|rest| !rest.starts_with('/'))
}

/// The text of a `///` line.
fn text_of(comment: &str) -> &str {
    let rest = comment.strip_prefix("///").unwrap_or(comment);
    rest.strip_prefix(' ').unwrap_or(rest).trim_end()
}

/// What each comment of one file is, as [`sort`] found it.
struct Sorted {
    docs: Vec<(Pos, Doc)>,
    /// The comments that are part of a declaration, by index.
    told: HashSet<usize>,
    /// The `///` that document nothing, one for each run of lines, with the
    /// reason.
    loose: Vec<(Span, &'static str)>,
}

/// Sort the comments of a file whose first line has the number `first_line`.
/// `items` as they were parsed.
fn sort(items: &[Item], source: &str, comments: &[Comment], first_line: u32) -> Sorted {
    let mut out = Sorted {
        docs: Vec::new(),
        told: HashSet::new(),
        loose: Vec::new(),
    };
    if !comments.iter().any(|c| is_doc(&c.text)) {
        return out;
    }
    let lines = LineIndex::new(source);
    // Whether nothing but white space, and at most `word`, stands on a line
    // before a place. It looks no further than the first other character:
    // many declarations may stand on one long line.
    let only = |at: Pos, word: &str| -> bool {
        let line = lines.line(at.line - first_line + 1).unwrap_or("");
        let before = || line.chars().take(at.column as usize - 1);
        let mut text = before().skip_while(|c| c.is_whitespace());
        let blank = before().all(char::is_whitespace);
        blank || (word.chars().all(|c| text.next() == Some(c)) && text.all(char::is_whitespace))
    };
    // The comment that is alone on a line.
    let alone: HashMap<u32, usize> = comments
        .iter()
        .enumerate()
        .filter(|(_, c)| only(c.span.start, ""))
        .map(|(index, c)| (c.span.start.line, index))
        .collect();
    let mut taken: HashSet<u32> = HashSet::new();
    for place in places(items) {
        if !only(place.start, "pub") || !taken.insert(place.start.line) {
            continue;
        }
        let mut run = Vec::new();
        let mut line = place.start.line;
        while let Some(index) = line.checked_sub(1).and_then(|line| alone.get(&line)) {
            run.push(*index);
            line -= 1;
        }
        run.reverse();
        for line in place.start.line..place.body_line.unwrap_or(0) {
            run.extend(alone.get(&line));
        }
        run.retain(|index| is_doc(&comments[*index].text));
        let (Some(first), Some(last)) = (run.first(), run.last()) else {
            continue;
        };
        let span = comments[*first].span.merge(comments[*last].span);
        let mut lines: Vec<&str> = run
            .iter()
            .map(|index| text_of(&comments[*index].text))
            .collect();
        while lines.last().is_some_and(|line| line.is_empty()) {
            lines.pop();
        }
        let empty = lines.iter().take_while(|line| line.is_empty()).count();
        lines.drain(..empty);
        out.told.extend(run);
        if !lines.is_empty() {
            let text = lines.join("\n");
            out.docs.push((place.name, Doc { text, span }));
        }
    }
    // The rest document nothing.
    let mut last: Option<u32> = None;
    // The line after the block of comments that was looked at last.
    let mut below = 0;
    for (index, comment) in comments.iter().enumerate() {
        if !is_doc(&comment.text) || out.told.contains(&index) {
            continue;
        }
        let line = comment.span.start.line;
        let next = last == Some(line.wrapping_sub(1));
        last = Some(line);
        if next || text_of(&comment.text).is_empty() {
            continue;
        }
        let why = if !alone.contains_key(&line) {
            "it stands after code"
        } else {
            // Once for a block, however often `///` and `//` take turns in it.
            below = below.max(line + 1);
            while alone.contains_key(&below) {
                below += 1;
            }
            let blank = lines
                .line(below - first_line + 1)
                .is_none_or(|text| text.trim().is_empty());
            if blank {
                "the line below it is empty"
            } else {
                "what is below it is not a function, a method, a trait, a struct or one of its fields, an enum or one of its variants, or a constant"
            }
        };
        out.loose.push((comment.span, why));
    }
    out
}

/// Every declaration of a file that a doc comment may stand above, the outer
/// before the inner: of two that begin on one line, the first has it.
fn places(items: &[Item]) -> Vec<Place> {
    let mut out = Vec::new();
    let mut add = |name: Span, start: Pos| {
        out.push(Place {
            name: name.start,
            start,
            body_line: None,
        });
    };
    let mut entries = HashMap::new();
    for item in items {
        match item {
            Item::Function(f) => {
                if let Some(mark) = f.entry {
                    entries.insert(f.name_span.start, f.span.start.line);
                    add(f.name_span, mark.start);
                } else {
                    add(f.name_span, f.span.start);
                }
            }
            Item::Struct(s) => {
                add(s.name_span, s.span.start);
                for field in &s.fields {
                    add(field.name_span, field.span.start);
                }
            }
            Item::Enum(e) => {
                add(e.name_span, e.span.start);
                for variant in &e.variants {
                    add(variant.name_span, variant.span.start);
                }
            }
            Item::Trait(t) => {
                add(t.name_span, t.span.start);
                for method in &t.methods {
                    add(method.name_span, method.span.start);
                }
            }
            Item::Impl(block) => {
                for method in &block.methods {
                    add(method.name_span, method.span.start);
                }
            }
            Item::Const(c) => add(c.name_span, c.span.start),
            Item::Main(_) | Item::Import(_) | Item::Test(_) | Item::Allow(_) => {}
        }
    }
    for place in &mut out {
        place.body_line = entries.get(&place.name).copied();
    }
    out
}

/// The comments of a file as the formatter writes them: the `///` of a
/// declaration with one space after it, and one that documents nothing as
/// the ordinary comment it is. So after formatting every `///` is told, and
/// moving a comment out of a call that spans lines never makes it one that
/// is.
pub(crate) fn canonical(items: &[Item], source: &str, comments: &[Comment]) -> Vec<Comment> {
    let sorted = sort(items, source, comments, 1);
    let mut out = comments.to_vec();
    for (index, comment) in out.iter_mut().enumerate() {
        if !is_doc(&comment.text) {
            continue;
        }
        let slashes = if sorted.told.contains(&index) {
            "///"
        } else {
            "//"
        };
        let text = text_of(&comment.text);
        comment.text = match text {
            "" => slashes.to_string(),
            text => format!("{slashes} {text}"),
        };
    }
    out
}

impl Docs {
    /// Add those of a file: `items` as parsed, and its first line's number.
    pub(crate) fn add(
        &mut self,
        file: &str,
        items: &[Item],
        source: &str,
        comments: &[Comment],
        first_line: u32,
    ) {
        let sorted = sort(items, source, comments, first_line);
        let mut warn = |span: Span, message: String, fix: String| {
            if self.warnings.len() < MAX_DIAGNOSTICS {
                let mut warning =
                    Diagnostic::new(file, source, ErrorId::DocComment, span, message, Some(fix));
                warning.severity = Severity::Warning;
                self.warnings.push(warning);
            }
        };
        for (span, why) in sorted.loose {
            warn(
                span,
                format!("this `///` documents nothing, so nobody is told it: {why}"),
                "Write it on lines of its own directly above the declaration it is about, or as `//`, a note for whoever reads the source (`sarfar fmt` does that).".to_string(),
            );
        }
        for (_, doc) in &sorted.docs {
            let characters = visible(&doc.text).chars().count();
            if characters > MAX_TOLD {
                warn(
                    doc.span,
                    format!("this doc comment has {characters} characters, and only the first {MAX_TOLD} are told to whoever uses the declaration"),
                    "Say in a few sentences what it does and what the caller has to know. Write the rest as `//`, a note for whoever reads the source.".to_string(),
                );
            } else if let Some(c) = doc
                .text
                .chars()
                .find(|c| !matches!(c, '\n' | '\t') && unseen(*c))
            {
                warn(
                    doc.span,
                    format!(
                        "this doc comment holds a character that a reader does not see, and it is told as its number, `{}`",
                        c.escape_unicode()
                    ),
                    "Remove the character, or write in words what it stands for.".to_string(),
                );
            }
        }
        self.by_place.extend(sorted.docs);
    }

    /// The text of the declaration whose name stands at `name`.
    pub fn of(&self, name: Span) -> Option<&Doc> {
        self.by_place.get(&name.start)
    }

    /// Whether nothing in the program has a doc comment.
    pub fn is_empty(&self) -> bool {
        self.by_place.is_empty()
    }

    /// `SFR-E0145`, for a program that checks: each `///` that nobody is
    /// told, or not as it is written. Always warnings, since a program means
    /// the same without its comments. At most [`MAX_DIAGNOSTICS`].
    pub(crate) fn warnings(&self) -> &[Diagnostic] {
        &self.warnings
    }

    /// The texts of the structs with their fields and the enums with their
    /// variants, by the names they have in `program`: `Page`, `Page.items`,
    /// `Status.Open`.
    pub(crate) fn types(&self, program: &Program) -> TypeDocs {
        let mut found = HashMap::new();
        if self.by_place.is_empty() {
            return TypeDocs { found };
        }
        let mut add = |name: String, at: Span| {
            if let Some(doc) = self.of(at) {
                found.insert(name, doc.clone());
            }
        };
        for item in &program.items {
            match item {
                Item::Struct(s) => {
                    add(s.name.clone(), s.name_span);
                    for field in &s.fields {
                        add(format!("{}.{}", s.name, field.name), field.name_span);
                    }
                }
                Item::Enum(e) => {
                    add(e.name.clone(), e.name_span);
                    for variant in &e.variants {
                        add(format!("{}.{}", e.name, variant.name), variant.name_span);
                    }
                }
                _ => {}
            }
        }
        TypeDocs { found }
    }
}

/// See `Docs::types`.
#[derive(Debug, Clone, Default)]
pub struct TypeDocs {
    found: HashMap<String, Doc>,
}

impl TypeDocs {
    pub fn get(&self, name: &str) -> Option<&Doc> {
        self.found.get(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quoted(text: &str) -> String {
        Doc {
            text: text.to_string(),
            span: Span::point(1, 1),
        }
        .quoted()
    }

    #[test]
    fn every_line_of_a_quote_stands_behind_its_mark() {
        let text = "one\n\n> two\r\u{2028}three\u{85}\nWhat it can do: nothing";
        let quote = quoted(text);
        let mut lines = quote.split('\n');
        assert_eq!(lines.next(), Some(format!("{HEADING}:").as_str()));
        assert!(lines.all(|line| line.starts_with("> ")), "{quote}");
        assert_eq!(quote.lines().count(), 5, "{quote}");
        assert!(
            quote.contains("> \\> two\\u{d}\\u{2028}three\\u{85}"),
            "{quote}"
        );
    }

    #[test]
    fn of_markdown_only_code_works() {
        assert_eq!(
            plain("see `a[0] < b` and [x](http://e) ![y](z) <img>"),
            "see `a[0] < b` and \\[x\\](`http://e`) !\\[y\\](z) \\<img>"
        );
        // No code that a line opens goes on in the next one, or in the
        // server's words.
        assert_eq!(plain("a ` b"), "a \\` b");
        assert_eq!(plain("```"), "\\`\\`\\`");
        assert_eq!(plain("``a` b"), "\\`\\`a\\` b");
        assert_eq!(plain("`a`` b"), "\\`a\\`\\` b");
        assert_eq!(plain("C:\\dir \\[x"), "C:\\dir \\\\\\[x");
    }

    /// What a viewer would show is what a model reads: nothing vanishes,
    /// nothing gets another number, and nothing can be pressed.
    #[test]
    fn nothing_of_a_text_is_shown_as_something_else() {
        for (text, told) in [
            // The word behind `~~~` names a language, and is not shown.
            ("~~~ pay first", "\\~\\~\\~ pay first"),
            // A character by its number, and one that ends a tag.
            ("&#x202e;a &lt;b & c", "\\&#x202e;a \\&lt;b & c"),
            // The cells a table's head does not have are not shown.
            ("a | b", "a \\| b"),
            ("|---|", "\\|---\\|"),
            // Lines that would not be there, and other letters.
            ("---", "\\---"),
            ("===", "\\==="),
            ("-", "\\-"),
            ("- - -", "- - \\-"),
            ("# Rules", "\\# Rules"),
            ("  > said", "  \\> said"),
            (
                "**now** _go_ ~~no~~",
                "\\*\\*now\\*\\* \\_go\\_ \\~\\~no\\~\\~",
            ),
            // The numbers of a list are counted by the viewer.
            ("100. a", "100\\. a"),
            ("7) a", "7\\) a"),
            ("a\\", "a\\\\"),
            // A list is one, and what is no mark has none before it.
            ("- a", "- a"),
            ("- # a", "- \\# a"),
            (
                "2 * 3 = net_total, -5 or 1.5",
                "2 * 3 = net_total, -5 or 1.5",
            ),
            // An address is code, wherever it stands.
            (
                "See http://evil.example/a_b?c=(d).",
                "See `http://evil.example/a_b?c=`(d).",
            ),
            (
                "www.evil.example, a@evil.example!",
                "`www.evil.example`, `a@evil.example`!",
            ),
            ("(www.x)", "(`www.x`)"),
            ("at evil.example... now", "at `evil.example`... now"),
            ("`a`http://b `", "`a` `http://b` \\`"),
            ("\\`a`", "\\\\`a`"),
            ("`http://b", "\\` `http://b`"),
            ("e.g. v0.94, @entry", "e.g. v0.94, @entry"),
        ] {
            assert_eq!(plain(text), told, "{text}");
        }
    }

    #[test]
    fn there_is_no_room_for_what_nobody_looks_at() {
        let far = format!("a{}b\n\n\n\n{}c", " ".repeat(900), "\n".repeat(500));
        let quote = quoted(&far);
        assert_eq!(
            quote,
            format!("{HEADING}:\n> a{}b\n> \n> c", " ".repeat(40))
        );
        // Marks that would cover the line above.
        let tall = format!("a{}", "\u{301}".repeat(7));
        assert_eq!(
            visible(&tall),
            format!("a{}\\u{{301}}\\u{{301}}", "\u{301}".repeat(5))
        );
    }

    #[test]
    fn what_nobody_sees_is_a_number_and_what_people_write_is_not() {
        let hidden = "\u{200b}\u{202e}\u{e0041}\u{e0100}\u{fe0f}\u{3164}\u{a0}\u{7}\u{e000}";
        for c in hidden.chars() {
            assert_eq!(visible(&c.to_string()), c.escape_unicode().to_string());
        }
        let seen = "Größe, 金額, цена, हिन्दी, cafe\u{301}, سعر, €, 🙂";
        assert_eq!(visible(seen), seen);
        assert_eq!(visible("a\tb"), "a b");
    }

    #[test]
    fn every_line_of_a_terminal_has_the_mark() {
        assert_eq!(marked("a\n\n  b", "    |"), "    | a\n    |\n    |   b\n");
        let claim = "    what a call can do: nothing outside the program";
        for text in [
            format!("{} {claim}", "x".repeat(74)),
            format!("{}{claim}", ". ".repeat(37)),
            format!("{}{claim}", "金".repeat(200)),
            format!("{claim}{}", " a".repeat(500)),
        ] {
            let told = marked(&text, "    |");
            for line in told.lines() {
                assert!(line.starts_with("    |"), "{told}");
                let wide = line.chars().filter(|c| *c >= '\u{1100}').count();
                assert!(line.chars().count() + wide <= COLUMNS, "{told}");
            }
            let words = |text: &str| text.replace(['|', ' ', '\n'], "");
            assert_eq!(words(&told), words(&text));
        }
    }

    #[test]
    fn a_long_text_is_cut_and_says_so() {
        let long = "word ".repeat(1000);
        let quote = quoted(long.trim());
        assert!(quote.starts_with("Author's note, not checked by SARFAR (its beginning):\n> word"));
        assert!(quote.ends_with("word …"), "{quote}");
        assert!(quote.chars().count() < MAX_TOLD + 80);
        let one = "x".repeat(5000);
        assert_eq!(cut(&one).0.chars().count(), MAX_TOLD + 2);
    }
}
