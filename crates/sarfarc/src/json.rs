//! Typed JSON, strict and exact (v0.77): `from_json`, `to_json`, and
//! `to_json_numbers`.
//!
//! A document is never read into a "JSON value". The type checker turns
//! the type a call names into a [`Codec`], a table of [`Shape`]s
//! (`types::json`), and [`decode`] reads the text straight into that
//! shape: every rule of `docs/json.md` is applied where the text is read,
//! so no value of another kind, no unknown field, and no number that
//! passed through a float ever exists. [`encode`] writes a value of the
//! same shape, and what it writes decodes to an equal value.
//!
//! This module knows nothing of the interpreter. It reads into a
//! [`Tree`], which the interpreter turns into its own values, and writes
//! from one. The parser is written by hand (RFC 8259, read strictly),
//! works in one pass over the text, keeps a count of how deep it is
//! ([`MAX_NESTING`]), and never panics on any input: the tests below run
//! it on random and on damaged documents.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

use crate::date::Date;
use crate::decimal::{Dec, MAX_SCALE};
use crate::diagnostics::MAX_NESTING;
use crate::money::{find_currency, Money, MoneyError};
use crate::span::Span;

/// Every JSON call of a program, by the span of the call.
pub type Codecs = HashMap<Span, Codec>;

/// Most characters of one number in a document. No `int`, `float`,
/// `decimal`, or amount needs more, and a longer one is refused before
/// any of its digits is looked at.
pub const MAX_NUMBER_CHARS: usize = 1000;

/// What one call of `from_json`, `to_json`, or `to_json_numbers` reads or
/// writes: the type, as a table of shapes.
#[derive(Debug, Clone, PartialEq)]
pub struct Codec {
    /// The parts of the type, [`Codec::root`] among them. A table, not a
    /// tree: a type that holds itself (`struct Node { kids: [Node] }`)
    /// is one entry that names itself.
    pub shapes: Vec<Shape>,
    pub root: usize,
    /// The type as the program writes it, `[Invoice]`.
    pub target: String,
    /// How many default values of struct fields the shapes name
    /// ([`Field::default`]). The call is given them in that order.
    pub defaults: usize,
    /// Whether a JSON number is trusted to have every digit it was meant to
    /// have. If so, a `decimal` and the amount of a `money` may be read from
    /// one as well as from a string, and an `int` may be any of 64 bits, as
    /// in a program's own `from_json`. The arguments of a call are not
    /// trusted so, unless the host says that it speaks JSON numbers
    /// (`--numbers`): decimals are strings, and an `int` is at most
    /// 2^53 - 1 from zero.
    pub numbers: bool,
}

/// What a part of a document must be.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Int,
    Float,
    Decimal,
    /// An amount: in the currency named, when the type names one.
    Money(Option<&'static str>),
    Date,
    Str,
    Bool,
    /// `[T]`.
    Array(usize),
    /// `Set[T]` of `int`, `string`, or `date`.
    Set(usize),
    /// `(A, B, ...)`.
    Tuple(Vec<usize>),
    /// `Map[string, V]` or `Map[date, V]`.
    Map {
        key: usize,
        value: usize,
    },
    /// `Option[T]`.
    Option(usize),
    /// `secret[T]` (v0.76): read as a `T` and wrapped. It is never
    /// written, and an error inside it shows nothing of the document.
    Secret(usize),
    Struct(Record),
    Enum {
        /// The enum as declared, for messages.
        display: String,
        /// The type as the program writes it, type arguments and all
        /// (`Result[int, string]`, `lib.Status`): what a schema names it
        /// by (v0.78).
        ty: String,
        variants: Vec<Record>,
        by_name: HashMap<String, usize>,
    },
}

/// A struct, or one variant of an enum: named fields in declared order.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    /// The run-time name of the shape: `Line`, `Shape.Circle`.
    pub name: String,
    /// The name as declared, which is what a document writes for a
    /// variant and what a message shows: `Line`, `Circle`.
    pub display: String,
    pub fields: Vec<Field>,
    pub by_name: HashMap<String, usize>,
    /// For a struct, the type as the program writes it, with its type
    /// arguments (`Page[Line]`): what a schema names it by (v0.78). The
    /// run-time name for a variant.
    pub ty: String,
}

impl Record {
    pub fn new(name: String, display: String, fields: Vec<Field>) -> Record {
        let by_name = fields
            .iter()
            .enumerate()
            .map(|(i, field)| (field.name.clone(), i))
            .collect();
        Record {
            ty: name.clone(),
            name,
            display,
            fields,
            by_name,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub name: String,
    pub shape: usize,
    /// The field declares a default (v0.41): which of the call's default
    /// values a document that leaves the field out gets.
    pub default: Option<usize>,
}

/// A key of a map or a value of a set.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    Int(i64),
    Str(String),
    Date(Date),
}

/// A decoded document, or a value to encode: the parts in the order of
/// their [`Shape`].
#[derive(Debug, Clone, PartialEq)]
pub enum Tree {
    Int(i64),
    Float(f64),
    Decimal(Dec),
    Money(Money),
    Date(Date),
    Bool(bool),
    Str(String),
    /// The elements of an array or of a tuple.
    List(Vec<Tree>),
    Set(BTreeSet<Key>),
    Map(BTreeMap<Key, Tree>),
    /// `Option.None`: `null`, or a field the document leaves out.
    None,
    /// `Option.Some`.
    Some(Box<Tree>),
    /// A decoded `secret[T]`.
    Secret(Box<Tree>),
    /// The fields of a struct, in declared order.
    Struct(Vec<Tree>),
    /// A variant of an enum, by its place in the enum, and its fields.
    Variant(usize, Vec<Tree>),
    /// A field the document leaves out whose struct declares a default:
    /// which of the call's default values it gets.
    Default(usize),
}

/// How `decimal` values and the amounts of `money` are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decimals {
    /// As JSON strings, `"19.99"`: `to_json`. A reader that turns every
    /// JSON number into a binary float cannot damage them.
    Strings,
    /// As JSON numbers, `19.99`, with every digit: `to_json_numbers`.
    Numbers,
}

/// Why a value was not written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeError {
    /// Arrays and objects nested more than [`MAX_NESTING`] deep, which
    /// `from_json` would refuse to read back.
    TooDeep,
    /// The value is not of the codec's type. The type checker rules this
    /// out; it is reported as an internal error, never written.
    WrongShape,
}

// ---------------------------------------------------------------------
// Decoding
// ---------------------------------------------------------------------

/// What a decimal is where only a string is taken, for a message.
pub(crate) const DECIMAL_STRING: &str = "a decimal as a string, such as \"19.99\"";

/// The largest whole number of which a binary float also holds both
/// neighbours, 2^53 - 1 (RFC 8259, section 6; JavaScript's
/// `Number.MAX_SAFE_INTEGER`). 2^53 itself is what 2^53 + 1 becomes in one.
pub(crate) const SAFE_INT: i64 = (1 << 53) - 1;

/// Why a number is refused there: the end of the message, before its place.
pub(crate) const NUMBER_REFUSED: &str =
    "a JSON number may have lost digits in a float before it got here";

/// Read `text` as one JSON document of the codec's type. The error names
/// the path of the part that is wrong, what was expected there, and what
/// was found, with the line and column in the text. It quotes at most a
/// short piece of the text.
pub fn decode(text: &str, codec: &Codec) -> Result<Tree, String> {
    let secret = secret_shapes(codec);
    let quiet = secret.iter().any(|&held| held);
    let mut parser = Parser {
        text,
        bytes: text.as_bytes(),
        pos: 0,
        depth: 0,
        codec,
        path: Vec::new(),
        secret,
        quiet,
    };
    let result = parser.document();
    result.map_err(|fail| parser.message(&fail))
}

/// A decoding error: where in the text, and what is wrong there.
struct Fail {
    at: usize,
    what: String,
}

type Parsed<T> = Result<T, Fail>;

/// One step of the path to the part being read.
enum Seg {
    /// A field of a struct or of a variant, or a key of an amount.
    Field(String),
    /// A key of a map.
    Key(Key),
    Index(usize),
}

/// A number as written, checked against the grammar of RFC 8259.
struct Num<'a> {
    at: usize,
    raw: &'a str,
    negative: bool,
    whole: &'a str,
    frac: &'a str,
    /// The exponent with its sign, without the `e`.
    exp: Option<&'a str>,
}

struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
    depth: u32,
    codec: &'a Codec,
    path: Vec<Seg>,
    /// Which shapes hold a `secret[T]`, at any depth (v0.78).
    secret: Vec<bool>,
    /// The type holds a secret somewhere (v0.78): no message quotes any
    /// value of the document, since a document that is malformed near a
    /// secret's value would otherwise show it before the reader knows the
    /// place is a secret's. Keys, which name places, are still shown.
    quiet: bool,
}

/// What a quiet message writes in place of a value of the document.
const NOT_SHOWN: &str = "<not shown>";

/// Which shapes of `codec` hold a `secret[T]`, at any depth: a fixed
/// point over the table, since a shape may hold itself.
fn secret_shapes(codec: &Codec) -> Vec<bool> {
    let mut held = vec![false; codec.shapes.len()];
    loop {
        let mut changed = false;
        for (i, shape) in codec.shapes.iter().enumerate() {
            if held[i] {
                continue;
            }
            let now = match shape {
                Shape::Secret(_) => true,
                Shape::Array(e) | Shape::Set(e) | Shape::Option(e) => held[*e],
                Shape::Tuple(parts) => parts.iter().any(|p| held[*p]),
                Shape::Map { key, value } => held[*key] || held[*value],
                Shape::Struct(record) => record.fields.iter().any(|f| held[f.shape]),
                Shape::Enum { variants, .. } => variants
                    .iter()
                    .any(|v| v.fields.iter().any(|f| held[f.shape])),
                _ => false,
            };
            if now {
                held[i] = true;
                changed = true;
            }
        }
        if !changed {
            return held;
        }
    }
}

/// Most characters of the text a message quotes in one piece.
const QUOTE_CHARS: usize = 24;
/// Most characters of a path in a message; a longer one keeps both ends.
const PATH_CHARS: usize = 96;
/// Most field or variant names a message lists.
const LISTED_NAMES: usize = 8;

/// At most [`QUOTE_CHARS`] characters of `text`, with a mark when more
/// were left out, and anything that is not printable shown as `?`.
fn piece(text: &str) -> String {
    let mut out = String::new();
    for (count, c) in text.chars().enumerate() {
        if count == QUOTE_CHARS {
            out.push('…');
            break;
        }
        out.push(if unprintable(c) { '?' } else { c });
    }
    out
}

/// Whether a character of a document is kept out of a message: a control
/// character, or a format character that a reader does not see and that
/// can change how the rest of the line reads (the bidirectional marks and
/// overrides, zero-width characters, the byte order mark, line and
/// paragraph separators, tags). A fixed list, not a Unicode table.
pub(crate) fn unprintable(c: char) -> bool {
    c.is_control()
        || matches!(
            c as u32,
            0x00AD
                | 0x061C
                | 0x180E
                | 0x200B..=0x200F
                | 0x2028..=0x202E
                | 0x2060..=0x206F
                | 0xFEFF
                | 0xFFF9..=0xFFFB
                | 0xE0001
                | 0xE0020..=0xE007F
        )
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", piece(text))
}

fn listed(names: impl Iterator<Item = String>) -> String {
    let names: Vec<String> = names.collect();
    let mut out = names
        .iter()
        .take(LISTED_NAMES)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > LISTED_NAMES {
        let _ = write!(out, ", and {} more", names.len() - LISTED_NAMES);
    }
    out
}

impl<'a> Parser<'a> {
    fn fail<T>(&self, at: usize, what: impl Into<String>) -> Parsed<T> {
        Err(Fail {
            at,
            what: what.into(),
        })
    }

    /// The whole message of a failure: path, what is wrong, line, column.
    fn message(&self, fail: &Fail) -> String {
        let mut path = String::from("$");
        for seg in &self.path {
            match seg {
                Seg::Field(name) => path_key(&mut path, name),
                Seg::Key(Key::Str(key)) => path_key(&mut path, key),
                Seg::Key(Key::Date(date)) => {
                    let _ = write!(path, "[\"{}\"]", date.to_text());
                }
                Seg::Key(Key::Int(n)) => {
                    let _ = write!(path, "[{n}]");
                }
                Seg::Index(index) => {
                    let _ = write!(path, "[{index}]");
                }
            }
        }
        let count = path.chars().count();
        if count > PATH_CHARS {
            let keep = PATH_CHARS / 2;
            let head: String = path.chars().take(keep).collect();
            let tail: String = path.chars().skip(count - keep).collect();
            path = format!("{head}…{tail}");
        }
        let at = fail.at.min(self.text.len());
        let before = &self.bytes[..at];
        let line = 1 + before.iter().filter(|&&b| b == b'\n').count();
        let line_start = before
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |i| i + 1);
        // Columns count Unicode scalars, as a diagnostic's do. `at` is
        // always at the start of a character or at the end of the text.
        let column = 1 + self
            .text
            .get(line_start..at)
            .map_or(at - line_start, |s| s.chars().count());
        format!("{path}: {} (line {line}, column {column})", fail.what)
    }

    fn document(&mut self) -> Parsed<Tree> {
        let tree = self.value(self.codec.root)?;
        self.space();
        if self.pos < self.bytes.len() {
            let found = self.found();
            return self.fail(
                self.pos,
                format!(
                    "unexpected text after the JSON value: found {found}. A document is one value"
                ),
            );
        }
        Ok(tree)
    }

    /// Skip the four whitespace characters JSON has.
    fn space(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.bytes.get(self.pos) {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    /// What stands at the position, for a message: its kind, and a short
    /// piece of it.
    fn found(&self) -> String {
        let rest = self.text.get(self.pos..).unwrap_or("");
        let Some(first) = rest.chars().next() else {
            return "the end of the text".into();
        };
        if self.quiet {
            return match first {
                '{' => "an object",
                '[' => "an array",
                '"' => "a string",
                '-' | '0'..='9' => "a number",
                c if c.is_ascii_alphabetic() => "a word",
                _ => "a character",
            }
            .into();
        }
        let word = |rest: &str| -> String {
            rest.chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '+' | '.' | '_'))
                .collect()
        };
        match first {
            '{' => "an object".into(),
            '[' => "an array".into(),
            // The string as it reads, its escapes decoded; one that is
            // no string is shown as written up to where it goes wrong,
            // with a mark.
            '"' => {
                let mut probe = Parser {
                    text: self.text,
                    bytes: self.bytes,
                    pos: self.pos,
                    depth: 0,
                    codec: self.codec,
                    path: Vec::new(),
                    secret: Vec::new(),
                    quiet: false,
                };
                match probe.string() {
                    Ok(inside) => format!("the string {}", quoted(&inside)),
                    Err(_) => {
                        let inside: String = rest[1..]
                            .chars()
                            .take_while(|&c| c != '"' && c != '\\')
                            .take(QUOTE_CHARS)
                            .collect();
                        format!("the string \"{}…", piece(&inside).trim_end_matches('…'))
                    }
                }
            }
            '-' | '0'..='9' => {
                let number = word(rest);
                if number.starts_with("-I") {
                    "`-Infinity`, which is not a JSON number".into()
                } else {
                    format!("the number {}", piece(&number))
                }
            }
            't' | 'f' | 'n' if matches!(word(rest).as_str(), "true" | "false" | "null") => {
                word(rest)
            }
            'N' | 'I' if matches!(word(rest).as_str(), "NaN" | "Infinity") => {
                format!("`{}`, which is not a JSON number", word(rest))
            }
            '/' => "`/` (JSON has no comments)".into(),
            '\'' => "`'` (a JSON string is written with double quotes)".into(),
            '+' => "`+` (a JSON number does not start with `+`)".into(),
            c if c.is_ascii_alphabetic() => format!("`{}`", piece(&word(rest))),
            '\u{feff}' => "a byte order mark (U+FEFF), which JSON does not allow".into(),
            c if unprintable(c) => format!("the character U+{:04X}", c as u32),
            c => format!("`{c}`"),
        }
    }

    /// "expected X, found Y" at the position.
    fn expected<T>(&self, what: &str) -> Parsed<T> {
        let found = self.found();
        self.fail(self.pos, format!("expected {what}, found {found}"))
    }

    /// "expected X, found Y" for a value of `shape`: a shape that holds a
    /// secret shows `<secret>` for what stands there (v0.78).
    fn expected_shape<T>(&self, shape: usize) -> Parsed<T> {
        let what = self.wanted(shape);
        if self.secret.get(shape).copied().unwrap_or(false) {
            return self.fail(
                self.pos,
                format!("expected {what}, found <secret>: the value holds a secret, and nothing of it is shown"),
            );
        }
        self.expected(&what)
    }

    /// A value of the document as a message quotes it, or nothing of it
    /// in a quiet decode (v0.78).
    fn piece(&self, text: &str) -> String {
        if self.quiet {
            NOT_SHOWN.to_string()
        } else {
            piece(text)
        }
    }

    fn quoted(&self, text: &str) -> String {
        if self.quiet {
            NOT_SHOWN.to_string()
        } else {
            quoted(text)
        }
    }

    /// What a shape reads, for a message.
    fn wanted(&self, shape: usize) -> String {
        match &self.codec.shapes[shape] {
            Shape::Int => "an int".into(),
            Shape::Float => "a float".into(),
            Shape::Decimal if self.codec.numbers => {
                "a decimal (a number, or a string such as \"19.99\")".into()
            }
            Shape::Decimal => DECIMAL_STRING.into(),
            Shape::Money(None) => {
                "an amount of money, such as {\"amount\": \"19.99\", \"currency\": \"EUR\"}".into()
            }
            Shape::Money(Some(code)) => format!(
                "an amount of money in {code}, such as {{\"amount\": \"19.99\", \"currency\": \"{code}\"}}"
            ),
            Shape::Date => "a date string such as \"2026-12-15\"".into(),
            Shape::Str => "a string".into(),
            Shape::Bool => "true or false".into(),
            Shape::Array(_) | Shape::Set(_) => "an array".into(),
            Shape::Tuple(parts) => format!("an array of {} elements", parts.len()),
            Shape::Map { .. } => "an object".into(),
            Shape::Option(inner) => format!("{} or null", self.wanted(*inner)),
            Shape::Secret(inner) => self.wanted(*inner),
            Shape::Struct(record) => format!("an object for `{}`", record.display),
            Shape::Enum {
                display, variants, ..
            } => {
                let names = listed(variants.iter().map(|v| {
                    if v.fields.is_empty() {
                        format!("\"{}\"", v.display)
                    } else {
                        format!("{{\"{}\": {{...}}}}", v.display)
                    }
                }));
                format!("a variant of `{display}` ({names})")
            }
        }
    }

    /// Open an array or an object: one level deeper.
    fn open(&mut self) -> Parsed<()> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return self.fail(
                self.pos,
                format!("arrays and objects are nested more than {MAX_NESTING} levels deep"),
            );
        }
        self.pos += 1;
        Ok(())
    }

    fn close(&mut self) {
        self.depth -= 1;
        self.pos += 1;
    }

    fn value(&mut self, shape: usize) -> Parsed<Tree> {
        self.space();
        let codec = self.codec;
        match &codec.shapes[shape] {
            Shape::Option(inner) => {
                if self.null() {
                    return Ok(Tree::None);
                }
                // What is no value of the inner type could have been
                // `null` too: the message says so.
                let at = self.pos;
                let wanted = format!("expected {}, found", self.wanted(*inner));
                match self.value(*inner) {
                    Ok(tree) => Ok(Tree::Some(Box::new(tree))),
                    Err(mut fail) => {
                        if fail.at == at && fail.what.starts_with(&wanted) {
                            fail.what = format!(
                                "expected {}, found{}",
                                self.wanted(shape),
                                &fail.what[wanted.len()..]
                            );
                        }
                        Err(fail)
                    }
                }
            }
            // A secret is read as its plain type. Whatever is wrong
            // inside it, the error says only that, at the place of the
            // secret: no piece of the document there, no path into it.
            Shape::Secret(inner) => {
                let (at, depth) = (self.pos, self.path.len());
                match self.value(*inner) {
                    Ok(tree) => Ok(Tree::Secret(Box::new(tree))),
                    Err(_) => {
                        self.path.truncate(depth);
                        let wanted = match self.codec.shapes[*inner] {
                            Shape::Int if !self.codec.numbers => {
                                format!("an int from -{SAFE_INT} to {SAFE_INT}")
                            }
                            _ => self.wanted(*inner),
                        };
                        let what = format!(
                            "expected {wanted}, found <secret>: this value is read as a secret, and nothing of it is shown"
                        );
                        Err(Fail { at, what })
                    }
                }
            }
            Shape::Int => {
                let Some(num) = self.number()? else {
                    return self.expected_shape(shape);
                };
                if !num.frac.is_empty() || num.exp.is_some() {
                    return self.fail(
                        num.at,
                        format!(
                            "expected an int, found the number {}: an int is written without a point or an exponent",
                            self.piece(num.raw)
                        ),
                    );
                }
                match num.raw.parse::<i64>() {
                    Ok(n) if !self.codec.numbers && !(-SAFE_INT..=SAFE_INT).contains(&n) => {
                        let found = if self.quiet {
                            "a larger number".to_string()
                        } else {
                            format!("the number {}", piece(num.raw))
                        };
                        self.fail(
                            num.at,
                            format!("expected an int from -{SAFE_INT} to {SAFE_INT}, found {found}: {NUMBER_REFUSED}"),
                        )
                    }
                    Ok(n) => Ok(Tree::Int(n)),
                    Err(_) => self.fail(
                        num.at,
                        format!(
                            "the number {} is outside the 64-bit range of an int",
                            self.piece(num.raw)
                        ),
                    ),
                }
            }
            Shape::Float => {
                let Some(num) = self.number()? else {
                    return self.expected_shape(shape);
                };
                // A number that is not zero does not become zero: one
                // too small for a float is refused like one too large.
                let written_zero = num
                    .whole
                    .bytes()
                    .chain(num.frac.bytes())
                    .all(|digit| digit == b'0');
                match num.raw.parse::<f64>() {
                    Ok(x) if x == 0.0 && !written_zero => self.fail(
                        num.at,
                        format!(
                            "the number {} is too small for a float: it would become 0",
                            self.piece(num.raw)
                        ),
                    ),
                    Ok(x) if x.is_finite() => Ok(Tree::Float(x)),
                    _ => self.fail(
                        num.at,
                        format!(
                            "the number {} is outside the range of a float",
                            self.piece(num.raw)
                        ),
                    ),
                }
            }
            Shape::Decimal => Ok(Tree::Decimal(self.decimal(shape)?.1)),
            Shape::Money(code) => self.money(shape, *code),
            Shape::Date => {
                let at = self.pos;
                if self.peek() != Some(b'"') {
                    return self.expected_shape(shape);
                }
                let text = self.string()?;
                match Date::parse(&text) {
                    Ok(date) => Ok(Tree::Date(date)),
                    Err(_) => self.fail(
                        at,
                        format!(
                            "expected a date string such as \"2026-12-15\" (YYYY-MM-DD, a day the calendar has), found the string {}",
                            self.quoted(&text)
                        ),
                    ),
                }
            }
            Shape::Str => {
                if self.peek() != Some(b'"') {
                    return self.expected_shape(shape);
                }
                Ok(Tree::Str(self.string()?))
            }
            Shape::Bool => {
                if self.word("true") {
                    Ok(Tree::Bool(true))
                } else if self.word("false") {
                    Ok(Tree::Bool(false))
                } else {
                    self.expected_shape(shape)
                }
            }
            Shape::Array(elem) => {
                if self.peek() != Some(b'[') {
                    return self.expected_shape(shape);
                }
                let mut items = Vec::new();
                let elem = *elem;
                self.elements(|parser, index| {
                    parser.path.push(Seg::Index(index));
                    items.push(parser.value(elem)?);
                    parser.path.pop();
                    Ok(())
                })?;
                Ok(Tree::List(items))
            }
            Shape::Set(elem) => {
                if self.peek() != Some(b'[') {
                    return self.expected_shape(shape);
                }
                let mut seen = BTreeSet::new();
                let elem = *elem;
                self.elements(|parser, index| {
                    parser.path.push(Seg::Index(index));
                    parser.space();
                    let at = parser.pos;
                    let key = match parser.value(elem)? {
                        Tree::Int(n) => Key::Int(n),
                        Tree::Str(s) => Key::Str(s),
                        Tree::Date(d) => Key::Date(d),
                        _ => return parser.fail(at, "a set holds ints, strings, or dates"),
                    };
                    if seen.contains(&key) {
                        return parser.fail(
                            at,
                            "this value is in the array twice, and the array is read as a set: every element of a set is written once",
                        );
                    }
                    seen.insert(key);
                    parser.path.pop();
                    Ok(())
                })?;
                Ok(Tree::Set(seen))
            }
            Shape::Tuple(parts) => {
                if self.peek() != Some(b'[') {
                    return self.expected_shape(shape);
                }
                let at = self.pos;
                let mut items = Vec::with_capacity(parts.len());
                let want = parts.len();
                self.elements(|parser, index| {
                    let Some(&part) = parts.get(index) else {
                        parser.space();
                        return parser.fail(
                            parser.pos,
                            format!("expected an array of {want} elements, found one more"),
                        );
                    };
                    parser.path.push(Seg::Index(index));
                    items.push(parser.value(part)?);
                    parser.path.pop();
                    Ok(())
                })?;
                if items.len() != want {
                    return self.fail(
                        at,
                        format!(
                            "expected an array of {want} elements, found one of {}",
                            items.len()
                        ),
                    );
                }
                Ok(Tree::List(items))
            }
            Shape::Map { key, value } => {
                if self.peek() != Some(b'{') {
                    return self.expected_shape(shape);
                }
                let by_date = matches!(codec.shapes[*key], Shape::Date);
                let value = *value;
                let mut map = BTreeMap::new();
                self.members(|parser, at, name| {
                    let key = if by_date {
                        match Date::parse(&name) {
                            Ok(date) => Key::Date(date),
                            Err(_) => {
                                return parser.fail(
                                    at,
                                    format!(
                                    "expected a date as the key, such as \"2026-12-15\", found {}",
                                    parser.quoted(&name)
                                ),
                                )
                            }
                        }
                    } else {
                        Key::Str(name)
                    };
                    if map.contains_key(&key) {
                        let shown = match &key {
                            Key::Str(s) => quoted(s),
                            Key::Date(d) => format!("\"{}\"", d.to_text()),
                            Key::Int(n) => n.to_string(),
                        };
                        return parser.fail(at, format!("the key {shown} is written twice"));
                    }
                    parser.path.push(Seg::Key(key));
                    let tree = parser.value(value)?;
                    if let Some(Seg::Key(key)) = parser.path.pop() {
                        map.insert(key, tree);
                    }
                    Ok(())
                })?;
                Ok(Tree::Map(map))
            }
            Shape::Struct(record) => {
                if self.peek() != Some(b'{') {
                    return self.expected_shape(shape);
                }
                Ok(Tree::Struct(self.record(record)?))
            }
            Shape::Enum {
                display,
                variants,
                by_name,
                ..
            } => self.variant(shape, display, variants, by_name),
        }
    }

    /// `null`, when it stands at the position.
    fn null(&mut self) -> bool {
        self.word("null")
    }

    /// One of the three words of JSON, when it stands at the position and
    /// ends there.
    fn word(&mut self, word: &str) -> bool {
        let end = self.pos + word.len();
        let next_is_word = self
            .bytes
            .get(end)
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_');
        if self.bytes[self.pos..].starts_with(word.as_bytes()) && !next_is_word {
            self.pos = end;
            true
        } else {
            false
        }
    }

    /// The elements of an array, which starts at the position: `each`
    /// reads one, given its index.
    fn elements(&mut self, mut each: impl FnMut(&mut Self, usize) -> Parsed<()>) -> Parsed<()> {
        self.open()?;
        self.space();
        if self.peek() == Some(b']') {
            self.close();
            return Ok(());
        }
        let mut index = 0;
        loop {
            each(self, index)?;
            index += 1;
            self.space();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                    self.space();
                    if self.peek() == Some(b']') {
                        return self.fail(
                            self.pos,
                            "expected a value after `,`, found `]`: JSON has no trailing comma",
                        );
                    }
                }
                Some(b']') => {
                    self.close();
                    return Ok(());
                }
                _ => return self.expected("`,` or `]`"),
            }
        }
    }

    /// The members of an object, which starts at the position: `each`
    /// reads the value of one, given where its key stands and the key.
    fn members(
        &mut self,
        mut each: impl FnMut(&mut Self, usize, String) -> Parsed<()>,
    ) -> Parsed<()> {
        self.open()?;
        self.space();
        if self.peek() == Some(b'}') {
            self.close();
            return Ok(());
        }
        loop {
            self.space();
            if self.peek() != Some(b'"') {
                return self.expected("a key in double quotes");
            }
            let at = self.pos;
            let key = self.string()?;
            self.space();
            if self.peek() != Some(b':') {
                return self.expected("`:` after the key");
            }
            self.pos += 1;
            each(self, at, key)?;
            self.space();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                    self.space();
                    if self.peek() == Some(b'}') {
                        return self.fail(
                            self.pos,
                            "expected a key after `,`, found `}`: JSON has no trailing comma",
                        );
                    }
                }
                Some(b'}') => {
                    self.close();
                    return Ok(());
                }
                _ => return self.expected("`,` or `}`"),
            }
        }
    }

    /// The fields of a struct or of a variant, from the object at the
    /// position: every field once, none that the type does not declare,
    /// and each one that is left out an `Option`, a default, or an error.
    fn record(&mut self, record: &'a Record) -> Parsed<Vec<Tree>> {
        let start = self.pos;
        let mut slots: Vec<Option<Tree>> = vec![None; record.fields.len()];
        let name = &record.display;
        self.members(|parser, at, key| {
            let Some(&index) = record.by_name.get(&key) else {
                let fields = if record.fields.is_empty() {
                    format!("`{name}` has no fields")
                } else {
                    format!(
                        "`{name}` has {}",
                        listed(record.fields.iter().map(|f| format!("\"{}\"", f.name)))
                    )
                };
                return parser.fail(at, format!("unknown field {}: {fields}", quoted(&key)));
            };
            if slots[index].is_some() {
                return parser.fail(at, format!("the field {} is written twice", quoted(&key)));
            }
            let field = &record.fields[index];
            parser.path.push(Seg::Field(key));
            slots[index] = Some(parser.value(field.shape)?);
            parser.path.pop();
            Ok(())
        })?;
        let mut fields = Vec::with_capacity(slots.len());
        for (slot, field) in slots.into_iter().zip(&record.fields) {
            fields.push(match slot {
                Some(tree) => tree,
                None => match (field.default, &self.codec.shapes[field.shape]) {
                    (Some(default), _) => Tree::Default(default),
                    (None, Shape::Option(_)) => Tree::None,
                    (None, _) => {
                        return self.fail(
                            start,
                            format!(
                                "missing field \"{}\" of `{name}`: expected {}",
                                piece(&field.name),
                                self.wanted(field.shape)
                            ),
                        )
                    }
                },
            });
        }
        Ok(fields)
    }

    /// An enum: `"Name"` for a variant without fields, `{"Name": {...}}`
    /// for one with fields.
    fn variant(
        &mut self,
        shape: usize,
        display: &str,
        variants: &'a [Record],
        by_name: &HashMap<String, usize>,
    ) -> Parsed<Tree> {
        let at = self.pos;
        let unknown = |parser: &Self, at: usize, name: &str| -> Parsed<Tree> {
            parser.fail(
                at,
                format!(
                    "unknown variant {} of `{display}`: expected {}",
                    parser.quoted(name),
                    parser.wanted(shape)
                ),
            )
        };
        match self.peek() {
            Some(b'"') => {
                let name = self.string()?;
                let Some(&index) = by_name.get(&name) else {
                    return unknown(self, at, &name);
                };
                let variant = &variants[index];
                if !variant.fields.is_empty() {
                    return self.fail(
                        at,
                        format!(
                            "the variant `{}` of `{display}` has fields: expected {{\"{}\": {{...}}}}, found the string {}",
                            variant.display,
                            variant.display,
                            self.quoted(&name)
                        ),
                    );
                }
                Ok(Tree::Variant(index, Vec::new()))
            }
            Some(b'{') => {
                self.open()?;
                self.space();
                if self.peek() != Some(b'"') {
                    return self.expected(&format!(
                        "the name of a variant of `{display}` as the one key"
                    ));
                }
                let key_at = self.pos;
                let name = self.string()?;
                let Some(&index) = by_name.get(&name) else {
                    return unknown(self, key_at, &name);
                };
                let variant = &variants[index];
                if variant.fields.is_empty() {
                    return self.fail(
                        at,
                        format!(
                            "the variant `{}` of `{display}` has no fields: expected the string \"{}\", found an object",
                            variant.display, variant.display
                        ),
                    );
                }
                self.space();
                if self.peek() != Some(b':') {
                    return self.expected("`:` after the key");
                }
                self.pos += 1;
                self.space();
                self.path.push(Seg::Field(name));
                if self.peek() != Some(b'{') {
                    return self.expected(&format!(
                        "an object with the fields of `{}`",
                        variant.display
                    ));
                }
                let fields = self.record(variant)?;
                self.path.pop();
                self.space();
                if self.peek() != Some(b'}') {
                    return self.expected(
                        "`}`: an enum value is an object with one key, the name of its variant",
                    );
                }
                self.close();
                Ok(Tree::Variant(index, fields))
            }
            _ => self.expected_shape(shape),
        }
    }

    /// A `decimal`: a number, or a string that holds one, read from its
    /// digits. Returns where it stands too. Where the codec takes no
    /// number, one is refused whatever its digits: the text cannot say
    /// whether they are the ones that were meant.
    fn decimal(&mut self, shape: usize) -> Parsed<(usize, Dec)> {
        let at = self.pos;
        if self.peek() == Some(b'"') {
            let text = self.string()?;
            // The same grammar as a JSON number, on the whole string.
            let mut inner = Parser {
                text: &text,
                bytes: text.as_bytes(),
                pos: 0,
                depth: 0,
                codec: self.codec,
                path: Vec::new(),
                secret: Vec::new(),
                quiet: self.quiet,
            };
            let num = match inner.number() {
                Ok(Some(num)) if inner.pos == text.len() => num,
                _ => {
                    return self.fail(
                        at,
                        format!(
                            "expected a decimal, found the string {}: a decimal in a string is written like a JSON number, such as \"19.99\" or \"-0.5\"",
                            self.quoted(&text)
                        ),
                    )
                }
            };
            return match decimal_of(&num) {
                Ok(dec) => Ok((at, dec)),
                Err(why) => self.fail(at, format!("the number {} {why}", self.piece(num.raw))),
            };
        }
        match self.number()? {
            Some(num) if !self.codec.numbers => {
                let found = if self.quiet {
                    "a number".to_string()
                } else {
                    format!("the number {}", piece(num.raw))
                };
                self.fail(
                    num.at,
                    format!("expected {DECIMAL_STRING}, found {found}: {NUMBER_REFUSED}"),
                )
            }
            Some(num) => match decimal_of(&num) {
                Ok(dec) => Ok((num.at, dec)),
                Err(why) => self.fail(num.at, format!("the number {} {why}", self.piece(num.raw))),
            },
            None => self.expected_shape(shape),
        }
    }

    /// An amount of money: an object with exactly `amount` and `currency`.
    fn money(&mut self, shape: usize, wanted: Option<&'static str>) -> Parsed<Tree> {
        if self.peek() != Some(b'{') {
            return self.expected_shape(shape);
        }
        let start = self.pos;
        let mut amount: Option<(usize, Dec)> = None;
        let mut currency: Option<(usize, String)> = None;
        // A shape to read the amount with, for its messages.
        let decimal_shape = shape;
        self.members(|parser, at, key| {
            match key.as_str() {
                "amount" => {
                    if amount.is_some() {
                        return parser.fail(at, "the field \"amount\" is written twice");
                    }
                    parser.path.push(Seg::Field(key));
                    parser.space();
                    if !matches!(parser.peek(), Some(b'"' | b'-' | b'0'..=b'9')) {
                        return parser.expected(if parser.codec.numbers {
                            "the amount as a decimal (a number, or a string such as \"19.99\")"
                        } else {
                            "the amount as a decimal in a string, such as \"19.99\""
                        });
                    }
                    amount = Some(parser.decimal(decimal_shape)?);
                    parser.path.pop();
                }
                "currency" => {
                    if currency.is_some() {
                        return parser.fail(at, "the field \"currency\" is written twice");
                    }
                    parser.path.push(Seg::Field(key));
                    parser.space();
                    if parser.peek() != Some(b'"') {
                        return parser.expected(
                            "the currency as a string of its ISO 4217 code, such as \"EUR\"",
                        );
                    }
                    let code_at = parser.pos;
                    currency = Some((code_at, parser.string()?));
                    parser.path.pop();
                }
                _ => {
                    return parser.fail(
                        at,
                        format!(
                            "unknown field {}: an amount of money has \"amount\" and \"currency\"",
                            quoted(&key)
                        ),
                    )
                }
            }
            Ok(())
        })?;
        let Some((amount_at, amount)) = amount else {
            return self.fail(start, "missing field \"amount\" of an amount of money");
        };
        let Some((code_at, code)) = currency else {
            return self.fail(start, "missing field \"currency\" of an amount of money");
        };
        let Some(known) = find_currency(&code) else {
            self.path.push(Seg::Field("currency".into()));
            return self.fail(
                code_at,
                format!(
                    "unknown currency {}: expected an ISO 4217 code of SARFAR's table, such as \"EUR\"",
                    self.quoted(&code)
                ),
            );
        };
        if let Some(wanted) = wanted {
            if wanted != known.code {
                self.path.push(Seg::Field("currency".into()));
                return self.fail(
                    code_at,
                    format!(
                        "expected an amount in {wanted}, found one in {}: nothing is converted",
                        known.code
                    ),
                );
            }
        }
        match Money::new(amount, known.code) {
            Ok(money) => Ok(Tree::Money(money)),
            Err(error) => {
                self.path.push(Seg::Field("amount".into()));
                let why = match error {
                    MoneyError::TooManyPlaces { places, .. } => format!(
                        "the amount {} is finer than the minor unit of {}, which has {places} decimal places: nothing is rounded",
                        self.piece(&amount.to_text()),
                        known.code
                    ),
                    _ => format!(
                        "the amount {} is too large for money",
                        self.piece(&amount.to_text())
                    ),
                };
                self.fail(amount_at, why)
            }
        }
    }

    /// A number at the position, by the grammar of RFC 8259:
    /// `-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?`. `None` when no
    /// number starts here.
    fn number(&mut self) -> Parsed<Option<Num<'a>>> {
        let at = self.pos;
        let mut pos = self.pos;
        let digits = |pos: &mut usize| -> usize {
            let from = *pos;
            while self.bytes.get(*pos).is_some_and(u8::is_ascii_digit) {
                *pos += 1;
            }
            *pos - from
        };
        let negative = self.bytes.get(pos) == Some(&b'-');
        if negative {
            pos += 1;
        }
        if !self.bytes.get(pos).is_some_and(u8::is_ascii_digit) {
            if negative {
                // `-` alone, `-Infinity`, `-.5`.
                let found = self.found();
                return self.fail(at, format!("expected a number, found {found}"));
            }
            return Ok(None);
        }
        let whole_from = pos;
        let whole_len = digits(&mut pos);
        if whole_len > 1 && self.bytes[whole_from] == b'0' {
            return self.fail(
                at,
                format!(
                    "the number {} has a leading zero, which JSON does not allow",
                    self.piece(&self.text[at..pos])
                ),
            );
        }
        let whole = &self.text[whole_from..pos];
        let mut frac = "";
        if self.bytes.get(pos) == Some(&b'.') {
            pos += 1;
            let from = pos;
            if digits(&mut pos) == 0 {
                return self.fail(
                    at,
                    format!(
                        "the number {} has no digit after its point",
                        self.piece(&self.text[at..pos])
                    ),
                );
            }
            frac = &self.text[from..pos];
        }
        let mut exp = None;
        if let Some(b'e' | b'E') = self.bytes.get(pos) {
            pos += 1;
            let from = pos;
            if let Some(b'+' | b'-') = self.bytes.get(pos) {
                pos += 1;
            }
            if digits(&mut pos) == 0 {
                return self.fail(
                    at,
                    format!(
                        "the number {} has no digit in its exponent",
                        self.piece(&self.text[at..pos])
                    ),
                );
            }
            exp = Some(&self.text[from..pos]);
        }
        if pos - at > MAX_NUMBER_CHARS {
            return self.fail(
                at,
                format!("a number of more than {MAX_NUMBER_CHARS} characters"),
            );
        }
        self.pos = pos;
        Ok(Some(Num {
            at,
            raw: &self.text[at..pos],
            negative,
            whole,
            frac,
            exp,
        }))
    }

    /// A string at the position, which holds `"`. No raw control
    /// character, only the escapes JSON has, and no half of a surrogate
    /// pair on its own.
    fn string(&mut self) -> Parsed<String> {
        let start = self.pos;
        self.pos += 1;
        let mut out = String::new();
        loop {
            // Everything up to the next quote, backslash, or control
            // character is copied as it is: the text is valid UTF-8.
            let from = self.pos;
            while self
                .bytes
                .get(self.pos)
                .is_some_and(|&b| b != b'"' && b != b'\\' && b >= 0x20)
            {
                self.pos += 1;
            }
            out.push_str(&self.text[from..self.pos]);
            match self.peek() {
                None => return self.fail(start, "this string never ends: expected `\"`"),
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    let at = self.pos;
                    self.pos += 1;
                    let Some(escape) = self.peek() else {
                        return self.fail(start, "this string never ends: expected `\"`");
                    };
                    self.pos += 1;
                    out.push(match escape {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => self.unicode_escape(at)?,
                        _ => {
                            let shown: String = self.text[at..]
                                .chars()
                                .take(2)
                                .map(|c| if c.is_control() { '?' } else { c })
                                .collect();
                            return self.fail(
                                at,
                                format!("`{shown}` is not an escape JSON has: write one of \\\" \\\\ \\/ \\b \\f \\n \\r \\t \\uXXXX"),
                            );
                        }
                    });
                }
                Some(control) => {
                    return self.fail(
                        self.pos,
                        format!(
                            "a string cannot hold the control character U+{control:04X} as it is: write it as \\u{control:04x}"
                        ),
                    )
                }
            }
        }
    }

    /// The four hex digits after `\u`, at the position.
    fn hex4(&mut self, at: usize) -> Parsed<u32> {
        let digits = self.bytes.get(self.pos..self.pos + 4);
        let value = digits
            .filter(|d| d.iter().all(u8::is_ascii_hexdigit))
            .and_then(|d| std::str::from_utf8(d).ok())
            .and_then(|d| u32::from_str_radix(d, 16).ok());
        match value {
            Some(value) => {
                self.pos += 4;
                Ok(value)
            }
            None => self.fail(at, "`\\u` needs four hex digits, as in \\u00e9"),
        }
    }

    /// The character of a `\uXXXX` escape whose `\u` was just read, or of
    /// the two escapes of a surrogate pair.
    fn unicode_escape(&mut self, at: usize) -> Parsed<char> {
        let first = self.hex4(at)?;
        let lone = |parser: &Self| -> Parsed<char> {
            parser.fail(
                at,
                format!(
                    "\\u{first:04x} is half of a surrogate pair on its own, which is no character"
                ),
            )
        };
        match first {
            0xD800..=0xDBFF => {
                if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                    return lone(self);
                }
                self.pos += 2;
                let second = self.hex4(at)?;
                if !(0xDC00..=0xDFFF).contains(&second) {
                    return lone(self);
                }
                let code = 0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00);
                char::from_u32(code).map_or_else(|| lone(self), Ok)
            }
            0xDC00..=0xDFFF => lone(self),
            code => char::from_u32(code).map_or_else(|| lone(self), Ok),
        }
    }
}

/// `.name` for a key that reads as a name, `["a key"]` otherwise.
pub(crate) fn path_key(path: &mut String, key: &str) {
    let plain = !key.is_empty()
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !key.starts_with(|c: char| c.is_ascii_digit());
    if plain {
        path.push('.');
        path.push_str(&piece(key));
    } else {
        let _ = write!(path, "[{}]", quoted(key));
    }
}

/// The exact `decimal` a number stands for: its digits, with the point
/// moved by the exponent. Never a rounding: more than [`MAX_SCALE`]
/// places, or more digits than a `decimal` holds, is an error.
fn decimal_of(num: &Num) -> Result<Dec, &'static str> {
    const TOO_LARGE: &str = "is too large for a decimal";
    const TOO_FINE: &str =
        "has more than 18 places after the point, and a decimal holds 18: nothing is rounded";
    let exp: i64 = match num.exp {
        None => 0,
        Some(text) => {
            let (negative, digits) = match text.as_bytes()[0] {
                b'-' => (true, &text[1..]),
                b'+' => (false, &text[1..]),
                _ => (false, text),
            };
            let digits = digits.trim_start_matches('0');
            // Far more than any decimal can use, and it still fits.
            let size = if digits.len() > 6 {
                1_000_000
            } else {
                digits.parse::<i64>().unwrap_or(0)
            };
            if negative {
                -size
            } else {
                size
            }
        }
    };
    let mut coeff: i128 = 0;
    for digit in num.whole.bytes().chain(num.frac.bytes()) {
        coeff = coeff
            .checked_mul(10)
            .and_then(|c| c.checked_add(i128::from(digit - b'0')))
            .ok_or(TOO_LARGE)?;
    }
    let places = num.frac.len() as i64 - exp;
    let scale = if places > i64::from(MAX_SCALE) {
        return Err(TOO_FINE);
    } else if places < 0 {
        // A positive exponent past the last digit: whole zeros are added.
        if coeff != 0 {
            let shift = u32::try_from(-places).map_err(|_| TOO_LARGE)?;
            let power = 10i128.checked_pow(shift).ok_or(TOO_LARGE)?;
            coeff = coeff.checked_mul(power).ok_or(TOO_LARGE)?;
        }
        0
    } else {
        places as u32
    };
    if num.negative {
        coeff = -coeff;
    }
    Ok(Dec { coeff, scale })
}

/// Which of the call's default values `tree` uses: a default is computed
/// only for a field that some decoded struct leaves out.
pub fn defaults_used(tree: &Tree, count: usize) -> Vec<bool> {
    fn walk(tree: &Tree, used: &mut [bool]) {
        match tree {
            Tree::Default(index) => {
                if let Some(slot) = used.get_mut(*index) {
                    *slot = true;
                }
            }
            Tree::List(items) | Tree::Struct(items) | Tree::Variant(_, items) => {
                items.iter().for_each(|item| walk(item, used));
            }
            Tree::Map(entries) => entries.values().for_each(|item| walk(item, used)),
            Tree::Some(inner) | Tree::Secret(inner) => walk(inner, used),
            _ => {}
        }
    }
    let mut used = vec![false; count];
    walk(tree, &mut used);
    used
}

// ---------------------------------------------------------------------
// Encoding
// ---------------------------------------------------------------------

/// Write `tree`, a value of the codec's type, as one line of JSON without
/// any whitespace: fields in declared order, maps and sets in their own
/// order. [`decode`] reads the result back as an equal value.
pub fn encode(tree: &Tree, codec: &Codec, decimals: Decimals) -> Result<String, EncodeError> {
    let mut writer = Writer {
        out: String::new(),
        depth: 0,
        codec,
        decimals,
    };
    writer.value(tree, codec.root)?;
    Ok(writer.out)
}

struct Writer<'a> {
    out: String,
    depth: u32,
    codec: &'a Codec,
    decimals: Decimals,
}

impl Writer<'_> {
    fn open(&mut self, bracket: char) -> Result<(), EncodeError> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return Err(EncodeError::TooDeep);
        }
        self.out.push(bracket);
        Ok(())
    }

    fn close(&mut self, bracket: char) {
        self.depth -= 1;
        self.out.push(bracket);
    }

    fn decimal(&mut self, dec: Dec) {
        match self.decimals {
            Decimals::Strings => {
                self.out.push('"');
                self.out.push_str(&dec.to_text());
                self.out.push('"');
            }
            Decimals::Numbers => self.out.push_str(&dec.to_text()),
        }
    }

    fn key(&mut self, key: &Key) {
        match key {
            Key::Str(text) => write_string(&mut self.out, text),
            Key::Date(date) => write_string(&mut self.out, &date.to_text()),
            Key::Int(n) => {
                let _ = write!(self.out, "{n}");
            }
        }
    }

    fn fields(&mut self, record: &Record, fields: &[Tree]) -> Result<(), EncodeError> {
        if record.fields.len() != fields.len() {
            return Err(EncodeError::WrongShape);
        }
        self.open('{')?;
        for (i, (field, tree)) in record.fields.iter().zip(fields).enumerate() {
            if i > 0 {
                self.out.push(',');
            }
            write_string(&mut self.out, &field.name);
            self.out.push(':');
            self.value(tree, field.shape)?;
        }
        self.close('}');
        Ok(())
    }

    fn value(&mut self, tree: &Tree, shape: usize) -> Result<(), EncodeError> {
        let codec = self.codec;
        match (&codec.shapes[shape], tree) {
            (Shape::Option(_), Tree::None) => self.out.push_str("null"),
            (Shape::Option(inner), Tree::Some(tree)) => self.value(tree, *inner)?,
            (Shape::Int, Tree::Int(n)) => {
                let _ = write!(self.out, "{n}");
            }
            (Shape::Float, Tree::Float(x)) if x.is_finite() => {
                // The shortest digits that read back as the same float.
                let _ = write!(self.out, "{x:?}");
            }
            (Shape::Decimal, Tree::Decimal(dec)) => self.decimal(*dec),
            (Shape::Money(wanted), Tree::Money(money)) => {
                if wanted.is_some_and(|code| code != money.code()) {
                    return Err(EncodeError::WrongShape);
                }
                self.open('{')?;
                self.out.push_str("\"amount\":");
                self.decimal(money.amount());
                self.out.push_str(",\"currency\":");
                write_string(&mut self.out, money.code());
                self.close('}');
            }
            (Shape::Date, Tree::Date(date)) => write_string(&mut self.out, &date.to_text()),
            (Shape::Str, Tree::Str(text)) => write_string(&mut self.out, text),
            (Shape::Bool, Tree::Bool(b)) => self.out.push_str(if *b { "true" } else { "false" }),
            (Shape::Array(elem), Tree::List(items)) => {
                self.open('[')?;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        self.out.push(',');
                    }
                    self.value(item, *elem)?;
                }
                self.close(']');
            }
            (Shape::Tuple(parts), Tree::List(items)) if parts.len() == items.len() => {
                self.open('[')?;
                for (i, (item, part)) in items.iter().zip(parts).enumerate() {
                    if i > 0 {
                        self.out.push(',');
                    }
                    self.value(item, *part)?;
                }
                self.close(']');
            }
            (Shape::Set(elem), Tree::Set(keys)) => {
                self.open('[')?;
                for (i, key) in keys.iter().enumerate() {
                    if i > 0 {
                        self.out.push(',');
                    }
                    match (&codec.shapes[*elem], key) {
                        (Shape::Int, Key::Int(_))
                        | (Shape::Str, Key::Str(_))
                        | (Shape::Date, Key::Date(_)) => self.key(key),
                        _ => return Err(EncodeError::WrongShape),
                    }
                }
                self.close(']');
            }
            (Shape::Map { key: by, value }, Tree::Map(entries)) => {
                self.open('{')?;
                for (i, (key, tree)) in entries.iter().enumerate() {
                    if i > 0 {
                        self.out.push(',');
                    }
                    match (&codec.shapes[*by], key) {
                        (Shape::Str, Key::Str(_)) | (Shape::Date, Key::Date(_)) => self.key(key),
                        _ => return Err(EncodeError::WrongShape),
                    }
                    self.out.push(':');
                    self.value(tree, *value)?;
                }
                self.close('}');
            }
            (Shape::Struct(record), Tree::Struct(fields)) => self.fields(record, fields)?,
            (Shape::Enum { variants, .. }, Tree::Variant(index, fields)) => {
                let Some(variant) = variants.get(*index) else {
                    return Err(EncodeError::WrongShape);
                };
                if variant.fields.is_empty() {
                    if !fields.is_empty() {
                        return Err(EncodeError::WrongShape);
                    }
                    write_string(&mut self.out, &variant.display);
                } else {
                    self.open('{')?;
                    write_string(&mut self.out, &variant.display);
                    self.out.push(':');
                    self.fields(variant, fields)?;
                    self.close('}');
                }
            }
            _ => return Err(EncodeError::WrongShape),
        }
        Ok(())
    }
}

/// `text` as a JSON string: `"` and `\` escaped, control characters as
/// their short escape or `\u00XX`, everything else as it is.
fn write_string(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests;
