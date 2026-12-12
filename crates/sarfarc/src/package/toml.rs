//! The small, strict subset of TOML that `sarfar.toml` and `sarfar.lock`
//! use (v0.59), read by hand: the compiler has no TOML dependency, and a
//! subset this small is easier to read than to configure.
//!
//! What it reads, one item per line:
//!
//! - blank lines, and comments from `#` to the end of a line;
//! - a table header, `[name]`, with a bare name;
//! - `key = value`, with a bare key (letters, digits, `_`, `-`), where the
//!   value is a string (`"basic"`, with TOML's escapes, or `'literal'`), a
//!   whole number, or an inline table on one line, `{ key = value, ... }`,
//!   whose values are strings or numbers.
//!
//! Everything else TOML has (dotted and quoted keys, arrays, booleans,
//! dates, multi-line strings, arrays of tables, nested inline tables) is an
//! error with its line and column, so a manifest never means something the
//! reader did not see.

/// One table of the document, in order. The entries before the first
/// header are the table named `""`.
#[derive(Debug, Clone)]
pub(crate) struct Section {
    pub name: String,
    /// The line of the header; 0 for the top level.
    pub line: u32,
    pub entries: Vec<Entry>,
}

/// `key = value`.
#[derive(Debug, Clone)]
pub(crate) struct Entry {
    pub key: String,
    pub value: Value,
    pub line: u32,
    /// The key's first column, 1-based, in Unicode scalars.
    pub column: u32,
    /// The value's first column.
    pub value_column: u32,
}

#[derive(Debug, Clone)]
pub(crate) enum Value {
    Str(String),
    Int(i64),
    /// An inline table, `{ key = value, ... }`.
    Table(Vec<Entry>),
}

impl Value {
    /// What the value is, for messages.
    pub fn kind(&self) -> &'static str {
        match self {
            Value::Str(_) => "a string",
            Value::Int(_) => "a number",
            Value::Table(_) => "an inline table",
        }
    }
}

/// A line that is not in the subset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Error {
    pub line: u32,
    pub column: u32,
    pub message: String,
}

/// Read `text` into its tables. A table named twice, and a key given twice
/// in one table, are errors, as in TOML.
pub(crate) fn parse(text: &str) -> Result<Vec<Section>, Error> {
    let mut sections = vec![Section {
        name: String::new(),
        line: 0,
        entries: Vec::new(),
    }];
    for (index, line) in crate::lines::lines(text).enumerate() {
        let number = index as u32 + 1;
        let mut cursor = Cursor {
            chars: line.chars().collect(),
            at: 0,
            line: number,
        };
        cursor.skip_space();
        match cursor.peek() {
            None | Some('#') => continue,
            Some('[') => {
                let header = cursor.header()?;
                if sections.iter().any(|s| s.name == header) {
                    return Err(
                        cursor.error_at(2, format!("the table `[{header}]` is given twice"))
                    );
                }
                sections.push(Section {
                    name: header,
                    line: number,
                    entries: Vec::new(),
                });
            }
            Some(_) => {
                let entry = cursor.entry()?;
                cursor.end_of_line()?;
                let section = sections.last_mut().expect("the top level is always there");
                if section.entries.iter().any(|e| e.key == entry.key) {
                    return Err(Error {
                        line: number,
                        column: entry.column,
                        message: format!("`{}` is given twice in this table", entry.key),
                    });
                }
                section.entries.push(entry);
            }
        }
    }
    Ok(sections)
}

/// Whether `c` may be in a bare key.
fn bare(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

struct Cursor {
    chars: Vec<char>,
    at: usize,
    line: u32,
}

impl Cursor {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn column(&self) -> u32 {
        self.at as u32 + 1
    }

    fn error(&self, message: impl Into<String>) -> Error {
        Error {
            line: self.line,
            column: self.column(),
            message: message.into(),
        }
    }

    fn error_at(&self, column: u32, message: impl Into<String>) -> Error {
        Error {
            line: self.line,
            column,
            message: message.into(),
        }
    }

    fn skip_space(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t')) {
            self.at += 1;
        }
    }

    /// Nothing but spaces and a comment may follow an item.
    fn end_of_line(&mut self) -> Result<(), Error> {
        self.skip_space();
        match self.peek() {
            None | Some('#') => Ok(()),
            Some(c) => Err(self.error(format!(
                "unexpected `{c}` after the value; put one `key = value` on each line"
            ))),
        }
    }

    /// `[name]`, with the cursor on `[`.
    fn header(&mut self) -> Result<String, Error> {
        self.at += 1;
        if self.peek() == Some('[') {
            return Err(self.error("arrays of tables (`[[...]]`) are not part of sarfar.toml"));
        }
        self.skip_space();
        let name = self.key("a table name")?;
        self.skip_space();
        match self.peek() {
            Some(']') => self.at += 1,
            Some('.') => {
                return Err(self.error(
                    "dotted table names are not part of sarfar.toml; write `[name]` and `key = value` lines",
                ))
            }
            _ => return Err(self.error("expected `]` to close the table name")),
        }
        self.end_of_line()?;
        Ok(name)
    }

    /// A bare key.
    fn key(&mut self, what: &str) -> Result<String, Error> {
        let start = self.at;
        while self.peek().is_some_and(bare) {
            self.at += 1;
        }
        if self.at == start {
            return Err(match self.peek() {
                Some('"' | '\'') => self.error(format!(
                    "quoted keys are not part of sarfar.toml; write {what} with letters, digits, `_`, and `-` only"
                )),
                Some(c) => self.error(format!("expected {what}, found `{c}`")),
                None => self.error(format!("expected {what}")),
            });
        }
        Ok(self.chars[start..self.at].iter().collect())
    }

    /// `key = value`.
    fn entry(&mut self) -> Result<Entry, Error> {
        let column = self.column();
        let key = self.key("a key")?;
        self.skip_space();
        match self.peek() {
            Some('=') => self.at += 1,
            Some('.') => {
                return Err(self.error(
                    "dotted keys are not part of sarfar.toml; write an inline table, `name = { key = \"value\" }`",
                ))
            }
            _ => return Err(self.error(format!("expected `=` after `{key}`"))),
        }
        self.skip_space();
        let value_column = self.column();
        let value = self.value(true)?;
        Ok(Entry {
            key,
            value,
            line: self.line,
            column,
            value_column,
        })
    }

    /// A string, a whole number, or (at the top of an entry) an inline
    /// table.
    fn value(&mut self, table_allowed: bool) -> Result<Value, Error> {
        match self.peek() {
            Some('"') => self.basic_string().map(Value::Str),
            Some('\'') => self.literal_string().map(Value::Str),
            Some('{') if table_allowed => self.inline_table(),
            Some('{') => Err(self.error("an inline table cannot hold another table")),
            Some(c) if c.is_ascii_digit() || c == '-' || c == '+' => self.integer(),
            Some('[') => Err(self.error("arrays are not part of sarfar.toml")),
            Some('t' | 'f') => Err(self
                .error("`true` and `false` are not part of sarfar.toml; no key takes a boolean")),
            Some(c) => Err(self.error(format!("expected a value in double quotes, found `{c}`"))),
            None => Err(self.error("expected a value after `=`")),
        }
    }

    fn integer(&mut self) -> Result<Value, Error> {
        let start = self.at;
        if matches!(self.peek(), Some('-' | '+')) {
            self.at += 1;
        }
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
        let text: String = self.chars[start..self.at].iter().collect();
        if self
            .peek()
            .is_some_and(|c| !matches!(c, ' ' | '\t' | '#' | ',' | '}'))
        {
            return Err(self.error_at(
                start as u32 + 1,
                "expected a whole number or a value in double quotes",
            ));
        }
        text.parse::<i64>()
            .map(Value::Int)
            .map_err(|_| self.error_at(start as u32 + 1, format!("`{text}` is not a whole number")))
    }

    /// `"..."` with TOML's escapes, on one line.
    fn basic_string(&mut self) -> Result<String, Error> {
        if self.chars[self.at..].starts_with(&['"', '"', '"']) {
            return Err(self.error("multi-line strings are not part of sarfar.toml"));
        }
        self.at += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.peek() else {
                return Err(self.error("this string is not closed: add `\"` at its end"));
            };
            self.at += 1;
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let Some(e) = self.peek() else {
                        return Err(self.error("this string is not closed: add `\"` at its end"));
                    };
                    self.at += 1;
                    match e {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        'r' => out.push('\r'),
                        'b' => out.push('\u{8}'),
                        'f' => out.push('\u{c}'),
                        'u' | 'U' => {
                            let len = if e == 'u' { 4 } else { 8 };
                            let digits: String =
                                self.chars.iter().skip(self.at).take(len).collect();
                            let ch = (digits.chars().count() == len)
                                .then(|| u32::from_str_radix(&digits, 16).ok())
                                .flatten()
                                .and_then(char::from_u32)
                                .ok_or_else(|| {
                                    self.error_at(
                                        self.at as u32 - 1,
                                        format!("`\\{e}` needs {len} hexadecimal digits of a Unicode scalar"),
                                    )
                                })?;
                            self.at += len;
                            out.push(ch);
                        }
                        other => {
                            return Err(self.error_at(
                                self.at as u32 - 1,
                                format!(
                                    "`\\{other}` is not an escape; write `\\\\` for a backslash"
                                ),
                            ))
                        }
                    }
                }
                c if c.is_control() && c != '\t' => {
                    return Err(self.error_at(
                        self.at as u32,
                        "a control character must be escaped in a string",
                    ))
                }
                c => out.push(c),
            }
        }
    }

    /// `'...'`, taken as written.
    fn literal_string(&mut self) -> Result<String, Error> {
        if self.chars[self.at..].starts_with(&['\'', '\'', '\'']) {
            return Err(self.error("multi-line strings are not part of sarfar.toml"));
        }
        self.at += 1;
        let start = self.at;
        while let Some(c) = self.peek() {
            if c == '\'' {
                let text = self.chars[start..self.at].iter().collect();
                self.at += 1;
                return Ok(text);
            }
            self.at += 1;
        }
        Err(self.error("this string is not closed: add `'` at its end"))
    }

    /// `{ key = value, ... }` on one line.
    fn inline_table(&mut self) -> Result<Value, Error> {
        self.at += 1;
        let mut entries: Vec<Entry> = Vec::new();
        self.skip_space();
        if self.peek() == Some('}') {
            self.at += 1;
            return Ok(Value::Table(entries));
        }
        loop {
            self.skip_space();
            let column = self.column();
            let key = self.key("a key")?;
            self.skip_space();
            if self.peek() != Some('=') {
                return Err(self.error(format!("expected `=` after `{key}`")));
            }
            self.at += 1;
            self.skip_space();
            let value_column = self.column();
            let value = self.value(false)?;
            if entries.iter().any(|e| e.key == key) {
                return Err(self.error_at(column, format!("`{key}` is given twice in this table")));
            }
            entries.push(Entry {
                key,
                value,
                line: self.line,
                column,
                value_column,
            });
            self.skip_space();
            match self.peek() {
                Some(',') => {
                    self.at += 1;
                    self.skip_space();
                    if self.peek() == Some('}') {
                        return Err(
                            self.error("a `,` before `}` is not allowed in an inline table")
                        );
                    }
                }
                Some('}') => {
                    self.at += 1;
                    return Ok(Value::Table(entries));
                }
                None => {
                    return Err(
                        self.error("this inline table is not closed: add `}` on the same line")
                    )
                }
                Some(c) => return Err(self.error(format!("expected `,` or `}}`, found `{c}`"))),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(entries: &[Entry]) -> Vec<(String, String)> {
        entries
            .iter()
            .map(|e| {
                let v = match &e.value {
                    Value::Str(s) => s.clone(),
                    Value::Int(n) => n.to_string(),
                    Value::Table(t) => format!("{:?}", strings(t)),
                };
                (e.key.clone(), v)
            })
            .collect()
    }

    #[test]
    fn tables_keys_strings_numbers_and_inline_tables() {
        let text = "# a comment\nversion = 1\n\n[package]\nname = \"app\"  # trailing\npath = 'C:\\dir'\nesc = \"a\\\"b\\\\c\\u00e9\"\n\n[dependencies]\ngeo = { path = \"../geo\" }\nempty = {}\n";
        let sections = parse(text).unwrap();
        assert_eq!(sections.len(), 3);
        assert_eq!(
            strings(&sections[0].entries),
            [("version".into(), "1".into())]
        );
        assert_eq!(sections[1].name, "package");
        assert_eq!(sections[1].line, 4);
        assert_eq!(
            strings(&sections[1].entries),
            [
                ("name".to_string(), "app".to_string()),
                ("path".into(), "C:\\dir".into()),
                ("esc".into(), "a\"b\\cé".into())
            ]
        );
        let geo = &sections[2].entries[0];
        assert_eq!((geo.line, geo.column, geo.value_column), (10, 1, 7));
        assert_eq!(
            strings(&sections[2].entries),
            [
                ("geo".to_string(), "[(\"path\", \"../geo\")]".to_string()),
                ("empty".into(), "[]".into())
            ]
        );
    }

    #[test]
    fn lines_may_end_in_crlf_or_a_lone_cr() {
        let sections = parse("[package]\r\nname = \"a\"\rversion = \"1.0.0\"\r\n").unwrap();
        assert_eq!(sections[1].entries[1].line, 3);
    }

    #[test]
    fn what_is_not_in_the_subset_is_an_error_with_its_place() {
        let cases: &[(&str, u32, u32, &str)] = &[
            ("[package\n", 1, 9, "expected `]`"),
            ("[[package]]\n", 1, 2, "arrays of tables"),
            ("[a.b]\n", 1, 3, "dotted table names"),
            ("a.b = 1\n", 1, 2, "dotted keys"),
            ("\"a\" = 1\n", 1, 1, "quoted keys"),
            ("a = [1]\n", 1, 5, "arrays"),
            ("a = true\n", 1, 5, "`true` and `false`"),
            ("a = \"x\ny = 1\n", 1, 7, "not closed"),
            ("a = \"\\q\"\n", 1, 6, "not an escape"),
            ("a = \"\"\"x\"\"\"\n", 1, 5, "multi-line"),
            (
                "a = { b = { c = 1 } }\n",
                1,
                11,
                "cannot hold another table",
            ),
            ("a = { b = 1, }\n", 1, 14, "`,` before `}`"),
            ("a = { b = 1\n", 1, 12, "not closed"),
            ("a = 1 b = 2\n", 1, 7, "unexpected `b`"),
            ("a = 1\na = 2\n", 2, 1, "given twice"),
            ("[t]\n[t]\n", 2, 2, "given twice"),
            ("a = 1x\n", 1, 5, "whole number"),
            ("a\n", 1, 2, "expected `=`"),
            ("a = \n", 1, 5, "expected a value"),
        ];
        for (text, line, column, words) in cases {
            let err = parse(text).unwrap_err();
            assert_eq!(
                (err.line, err.column),
                (*line, *column),
                "{text:?}: {err:?}"
            );
            assert!(err.message.contains(words), "{text:?}: {}", err.message);
        }
    }
}
