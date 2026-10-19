//! Lexer for SARFAR v0.1.
//!
//! Newlines are tokens only outside `()`, `[]`, and string interpolations.
//! Inside those groups a newline is whitespace, so an expression may wrap.

use crate::diagnostics::{Diagnostic, ErrorId, MAX_DIAGNOSTICS};
use crate::span::{Pos, Span};

/// Magnitude of `i64::MIN`. It does not itself fit in `i64`; unary minus folds it.
pub const I64_MIN_MAGNITUDE: i128 = 9_223_372_036_854_775_808;

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Ident(String),
    /// Digit sequence parsed as `i128`. The parser rejects values that do not fit in `i64`,
    /// except the unary-minus fold of [`I64_MIN_MAGNITUDE`].
    Int(i128),
    String(Vec<StringPiece>),
    Newline,
    Eof,
    Error,
    /// Closes a string interpolation. Never appears in the top-level token stream.
    EndInterp,
    Main,
    Mut,
    If,
    Else,
    Repeat,
    While,
    Break,
    Continue,
    Struct,
    Enum,
    Match,
    For,
    In,
    Return,
    Echo,
    Clone,
    True,
    False,
    TyInt,
    TyString,
    TyBool,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Eq,
    ColonEq,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    /// A single `&`: borrow (`&x`, `&mut x`) or a reference type (`&T`).
    Amp,
    OrOr,
    Bang,
    Arrow,
    Colon,
    Comma,
    /// `.` before a field name (v0.12).
    Dot,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tk {
    Ident,
    Int,
    String,
    Newline,
    Eof,
    Error,
    EndInterp,
    Main,
    Mut,
    If,
    Else,
    Repeat,
    While,
    Break,
    Continue,
    Struct,
    Enum,
    Match,
    For,
    In,
    Return,
    Echo,
    Clone,
    True,
    False,
    TyInt,
    TyString,
    TyBool,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Eq,
    ColonEq,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    /// A single `&`: borrow (`&x`, `&mut x`) or a reference type (`&T`).
    Amp,
    OrOr,
    Bang,
    Arrow,
    Colon,
    Comma,
    /// `.` before a field name (v0.12).
    Dot,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
}

impl TokenKind {
    pub fn class(&self) -> Tk {
        match self {
            TokenKind::Ident(_) => Tk::Ident,
            TokenKind::Int(_) => Tk::Int,
            TokenKind::String(_) => Tk::String,
            TokenKind::Newline => Tk::Newline,
            TokenKind::Eof => Tk::Eof,
            TokenKind::Error => Tk::Error,
            TokenKind::EndInterp => Tk::EndInterp,
            TokenKind::Main => Tk::Main,
            TokenKind::Mut => Tk::Mut,
            TokenKind::If => Tk::If,
            TokenKind::Else => Tk::Else,
            TokenKind::Repeat => Tk::Repeat,
            TokenKind::While => Tk::While,
            TokenKind::Break => Tk::Break,
            TokenKind::Continue => Tk::Continue,
            TokenKind::Struct => Tk::Struct,
            TokenKind::Enum => Tk::Enum,
            TokenKind::Match => Tk::Match,
            TokenKind::For => Tk::For,
            TokenKind::In => Tk::In,
            TokenKind::Return => Tk::Return,
            TokenKind::Echo => Tk::Echo,
            TokenKind::Clone => Tk::Clone,
            TokenKind::True => Tk::True,
            TokenKind::False => Tk::False,
            TokenKind::TyInt => Tk::TyInt,
            TokenKind::TyString => Tk::TyString,
            TokenKind::TyBool => Tk::TyBool,
            TokenKind::Plus => Tk::Plus,
            TokenKind::Minus => Tk::Minus,
            TokenKind::Star => Tk::Star,
            TokenKind::Slash => Tk::Slash,
            TokenKind::Percent => Tk::Percent,
            TokenKind::Eq => Tk::Eq,
            TokenKind::ColonEq => Tk::ColonEq,
            TokenKind::EqEq => Tk::EqEq,
            TokenKind::NotEq => Tk::NotEq,
            TokenKind::Lt => Tk::Lt,
            TokenKind::Le => Tk::Le,
            TokenKind::Gt => Tk::Gt,
            TokenKind::Ge => Tk::Ge,
            TokenKind::AndAnd => Tk::AndAnd,
            TokenKind::Amp => Tk::Amp,
            TokenKind::OrOr => Tk::OrOr,
            TokenKind::Bang => Tk::Bang,
            TokenKind::Arrow => Tk::Arrow,
            TokenKind::Colon => Tk::Colon,
            TokenKind::Comma => Tk::Comma,
            TokenKind::Dot => Tk::Dot,
            TokenKind::LParen => Tk::LParen,
            TokenKind::RParen => Tk::RParen,
            TokenKind::LBrace => Tk::LBrace,
            TokenKind::RBrace => Tk::RBrace,
            TokenKind::LBracket => Tk::LBracket,
            TokenKind::RBracket => Tk::RBracket,
        }
    }

    pub fn describe(&self) -> String {
        match self {
            TokenKind::Ident(name) => format!("name `{name}`"),
            TokenKind::Int(n) => format!("integer `{n}`"),
            TokenKind::String(_) => "string".to_string(),
            TokenKind::Newline => "newline".to_string(),
            TokenKind::Eof => "end of file".to_string(),
            TokenKind::Error => "invalid token".to_string(),
            TokenKind::EndInterp => "end of interpolation".to_string(),
            TokenKind::Main => "`main`".to_string(),
            TokenKind::Mut => "`mut`".to_string(),
            TokenKind::If => "`if`".to_string(),
            TokenKind::Else => "`else`".to_string(),
            TokenKind::Repeat => "`repeat`".to_string(),
            TokenKind::While => "`while`".to_string(),
            TokenKind::Break => "`break`".to_string(),
            TokenKind::Continue => "`continue`".to_string(),
            TokenKind::Struct => "`struct`".to_string(),
            TokenKind::Enum => "`enum`".to_string(),
            TokenKind::Match => "`match`".to_string(),
            TokenKind::For => "`for`".to_string(),
            TokenKind::In => "`in`".to_string(),
            TokenKind::Return => "`return`".to_string(),
            TokenKind::Echo => "`echo`".to_string(),
            TokenKind::Clone => "`clone`".to_string(),
            TokenKind::True => "`true`".to_string(),
            TokenKind::False => "`false`".to_string(),
            TokenKind::TyInt => "`int`".to_string(),
            TokenKind::TyString => "`string`".to_string(),
            TokenKind::TyBool => "`bool`".to_string(),
            TokenKind::Plus => "`+`".to_string(),
            TokenKind::Minus => "`-`".to_string(),
            TokenKind::Star => "`*`".to_string(),
            TokenKind::Slash => "`/`".to_string(),
            TokenKind::Percent => "`%`".to_string(),
            TokenKind::Eq => "`=`".to_string(),
            TokenKind::ColonEq => "`:=`".to_string(),
            TokenKind::EqEq => "`==`".to_string(),
            TokenKind::NotEq => "`!=`".to_string(),
            TokenKind::Lt => "`<`".to_string(),
            TokenKind::Le => "`<=`".to_string(),
            TokenKind::Gt => "`>`".to_string(),
            TokenKind::Ge => "`>=`".to_string(),
            TokenKind::AndAnd => "`&&`".to_string(),
            TokenKind::Amp => "`&`".to_string(),
            TokenKind::OrOr => "`||`".to_string(),
            TokenKind::Bang => "`!`".to_string(),
            TokenKind::Arrow => "`->`".to_string(),
            TokenKind::Colon => "`:`".to_string(),
            TokenKind::Comma => "`,`".to_string(),
            TokenKind::Dot => "`.`".to_string(),
            TokenKind::LParen => "`(`".to_string(),
            TokenKind::RParen => "`)`".to_string(),
            TokenKind::LBrace => "`{`".to_string(),
            TokenKind::RBrace => "`}`".to_string(),
            TokenKind::LBracket => "`[`".to_string(),
            TokenKind::RBracket => "`]`".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum StringPiece {
    Text(String),
    Expr(Vec<Token>),
}

/// A `//` comment, not including the newline. Preserved by the formatter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub text: String,
    pub span: Span,
}

#[derive(Debug)]
pub struct LexOutput {
    pub tokens: Vec<Token>,
    pub comments: Vec<Comment>,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn lex(file: &str, source: &str) -> LexOutput {
    let mut lexer = Lexer::new(file, source);
    let mut tokens = Vec::new();
    loop {
        let tok = lexer.next_token();
        let is_eof = matches!(tok.kind, TokenKind::Eof);
        tokens.push(tok);
        if is_eof {
            break;
        }
    }
    LexOutput {
        tokens,
        comments: lexer.comments,
        diagnostics: lexer.diagnostics,
    }
}

struct Lexer<'a> {
    file: &'a str,
    source: &'a str,
    pos: usize,
    line: u32,
    col: u32,
    diagnostics: Vec<Diagnostic>,
    comments: Vec<Comment>,
    /// Depth of `()` and `[]`. Newlines are whitespace while this is non-zero.
    group: u32,
    /// Depth of `{...}` string interpolations currently being lexed.
    interp: u32,
}

impl<'a> Lexer<'a> {
    fn new(file: &'a str, source: &'a str) -> Self {
        Self {
            file,
            source,
            pos: 0,
            line: 1,
            col: 1,
            diagnostics: Vec::new(),
            comments: Vec::new(),
            group: 0,
            interp: 0,
        }
    }

    fn next_token(&mut self) -> Token {
        if let Some(nl) = self.skip_ignorable() {
            return nl;
        }
        let start = self.pos_now();
        let Some(ch) = self.peek_char() else {
            return self.finish(TokenKind::Eof, start);
        };

        if ch == '"' {
            self.bump_char();
            return match self.lex_string(start) {
                Ok(parts) => self.finish(TokenKind::String(parts), start),
                Err(()) => self.finish(TokenKind::Error, start),
            };
        }

        if ch == '}' && self.interp > 0 {
            self.bump_char();
            return self.finish(TokenKind::EndInterp, start);
        }

        if let Some(kind) = self.lex_operator() {
            return self.finish(kind, start);
        }

        if ch.is_ascii_digit() {
            return self.lex_number(start);
        }

        if is_ident_start(ch) {
            return self.lex_ident(start);
        }

        self.bump_char();
        let span = Span::new(start, self.pos_now());
        self.error(
            ErrorId::UnexpectedChar,
            span,
            format!("unexpected character `{}`", char_label(ch)),
            Some(
                "Remove this character. Outside strings, SARFAR source is ASCII and only the tokens in docs/grammar.md are valid.".to_string(),
            ),
        );
        self.finish(TokenKind::Error, start)
    }

    fn lex_operator(&mut self) -> Option<TokenKind> {
        let rest = &self.source[self.pos..];
        let two = |s: &str| rest.starts_with(s);
        let kind = if two(":=") {
            TokenKind::ColonEq
        } else if two("==") {
            TokenKind::EqEq
        } else if two("!=") {
            TokenKind::NotEq
        } else if two("<=") {
            TokenKind::Le
        } else if two(">=") {
            TokenKind::Ge
        } else if two("&&") {
            TokenKind::AndAnd
        } else if two("||") {
            TokenKind::OrOr
        } else if two("->") {
            TokenKind::Arrow
        } else {
            let ch = self.peek_char()?;
            let kind = match ch {
                '+' => TokenKind::Plus,
                '-' => TokenKind::Minus,
                '&' => TokenKind::Amp,
                '*' => TokenKind::Star,
                '/' => TokenKind::Slash,
                '%' => TokenKind::Percent,
                '=' => TokenKind::Eq,
                '<' => TokenKind::Lt,
                '>' => TokenKind::Gt,
                '!' => TokenKind::Bang,
                ':' => TokenKind::Colon,
                ',' => TokenKind::Comma,
                '.' => TokenKind::Dot,
                '(' => TokenKind::LParen,
                ')' => TokenKind::RParen,
                '{' => TokenKind::LBrace,
                '}' => TokenKind::RBrace,
                '[' => TokenKind::LBracket,
                ']' => TokenKind::RBracket,
                _ => return None,
            };
            self.bump_char();
            self.note_group(&kind);
            return Some(kind);
        };
        self.bump_char();
        self.bump_char();
        Some(kind)
    }

    fn note_group(&mut self, kind: &TokenKind) {
        match kind {
            TokenKind::LParen | TokenKind::LBracket => self.group += 1,
            TokenKind::RParen | TokenKind::RBracket => {
                self.group = self.group.saturating_sub(1);
            }
            _ => {}
        }
    }

    fn lex_number(&mut self, start: Pos) -> Token {
        let mut text = String::new();
        while matches!(self.peek_char(), Some(ch) if ch.is_ascii_digit()) {
            text.push(self.bump_char().unwrap_or('0'));
        }
        let span = Span::new(start, self.pos_now());
        match text.parse::<i128>() {
            Ok(n) => self.finish(TokenKind::Int(n), start),
            Err(_) => {
                self.error(
                    ErrorId::IntOutOfRange,
                    span,
                    format!("integer literal `{text}` is outside the range the lexer can read"),
                    Some(
                        "Keep integers within signed 64-bit range (-9223372036854775808 through 9223372036854775807).".to_string(),
                    ),
                );
                self.finish(TokenKind::Error, start)
            }
        }
    }

    fn lex_ident(&mut self, start: Pos) -> Token {
        let mut text = String::new();
        while matches!(self.peek_char(), Some(ch) if is_ident_continue(ch)) {
            text.push(self.bump_char().unwrap_or('_'));
        }
        let kind = match text.as_str() {
            "main" => TokenKind::Main,
            "mut" => TokenKind::Mut,
            "if" => TokenKind::If,
            "else" => TokenKind::Else,
            "repeat" => TokenKind::Repeat,
            "while" => TokenKind::While,
            "break" => TokenKind::Break,
            "continue" => TokenKind::Continue,
            "struct" => TokenKind::Struct,
            "enum" => TokenKind::Enum,
            "match" => TokenKind::Match,
            "for" => TokenKind::For,
            "in" => TokenKind::In,
            "return" => TokenKind::Return,
            "echo" => TokenKind::Echo,
            "clone" => TokenKind::Clone,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            "int" => TokenKind::TyInt,
            "string" => TokenKind::TyString,
            "bool" => TokenKind::TyBool,
            _ => TokenKind::Ident(text),
        };
        self.finish(kind, start)
    }

    fn lex_string(&mut self, start: Pos) -> Result<Vec<StringPiece>, ()> {
        let mut parts = Vec::new();
        let mut buf = String::new();
        loop {
            match self.peek_char() {
                None => {
                    self.error(
                        ErrorId::UnterminatedString,
                        Span::new(start, self.pos_now()),
                        "unterminated string",
                        Some("Close the string with `\"` before the end of the line.".into()),
                    );
                    return Err(());
                }
                Some('\n' | '\r') => {
                    self.error(
                        ErrorId::UnterminatedString,
                        Span::new(start, self.pos_now()),
                        "unterminated string",
                        Some(
                            "Strings are single-line in v0.1. Close the string with `\"`, or use `\\n` for a newline."
                                .into(),
                        ),
                    );
                    return Err(());
                }
                Some('"') => {
                    self.bump_char();
                    if !buf.is_empty() {
                        parts.push(StringPiece::Text(buf));
                    }
                    return Ok(parts);
                }
                Some('\\') => {
                    let esc_start = self.pos_now();
                    self.bump_char();
                    match self.bump_char() {
                        Some('n') => buf.push('\n'),
                        Some('t') => buf.push('\t'),
                        Some('r') => buf.push('\r'),
                        Some('\\') => buf.push('\\'),
                        Some('"') => buf.push('"'),
                        Some('{') => buf.push('{'),
                        Some('}') => buf.push('}'),
                        Some(other) => {
                            self.error(
                                ErrorId::InvalidEscape,
                                Span::new(esc_start, self.pos_now()),
                                format!("invalid escape `\\{}`", char_label(other)),
                                Some(
                                    "Use one of `\\n`, `\\t`, `\\r`, `\\\\`, `\\\"`, `\\{`, `\\}`."
                                        .into(),
                                ),
                            );
                        }
                        None => {
                            self.error(
                                ErrorId::UnterminatedString,
                                Span::new(start, self.pos_now()),
                                "unterminated string escape",
                                Some("Finish the escape or close the string.".into()),
                            );
                            return Err(());
                        }
                    }
                }
                Some('{') => {
                    self.bump_char();
                    if !buf.is_empty() {
                        parts.push(StringPiece::Text(std::mem::take(&mut buf)));
                    }
                    match self.lex_interpolation() {
                        Ok(tokens) => parts.push(StringPiece::Expr(tokens)),
                        Err(()) => return Err(()),
                    }
                }
                Some(_) => {
                    buf.push(self.bump_char().unwrap_or(' '));
                }
            }
        }
    }

    fn lex_interpolation(&mut self) -> Result<Vec<Token>, ()> {
        self.interp += 1;
        let mut tokens = Vec::new();
        let result = loop {
            let tok = self.next_token();
            match tok.kind {
                TokenKind::EndInterp => break Ok(tokens),
                TokenKind::Eof => {
                    self.error(
                        ErrorId::UnterminatedString,
                        tok.span,
                        "unterminated string interpolation",
                        Some("Close the interpolation with `}` and the string with `\"`.".into()),
                    );
                    break Err(());
                }
                _ => tokens.push(tok),
            }
        };
        self.interp -= 1;
        result
    }

    /// Skip spaces, tabs, and comments. Returns a newline token when one is significant.
    fn skip_ignorable(&mut self) -> Option<Token> {
        loop {
            match self.peek_char() {
                Some(' ' | '\t') => {
                    self.bump_char();
                }
                Some('/') if self.source[self.pos..].starts_with("//") => {
                    let start = self.pos_now();
                    let mut text = String::new();
                    while matches!(self.peek_char(), Some(ch) if ch != '\n' && ch != '\r') {
                        text.push(self.bump_char().unwrap_or(' '));
                    }
                    self.comments.push(Comment {
                        text,
                        span: Span::new(start, self.pos_now()),
                    });
                }
                Some('\n' | '\r') => {
                    let start = self.pos_now();
                    let end = Pos::new(start.line, start.column.saturating_add(1));
                    self.bump_char();
                    if self.interp == 0 && self.group == 0 {
                        return Some(Token {
                            kind: TokenKind::Newline,
                            span: Span::new(start, end),
                        });
                    }
                }
                _ => return None,
            }
        }
    }

    fn finish(&self, kind: TokenKind, start: Pos) -> Token {
        Token {
            kind,
            span: Span::new(start, self.pos_now()),
        }
    }

    fn pos_now(&self) -> Pos {
        Pos::new(self.line, self.col)
    }

    fn peek_char(&self) -> Option<char> {
        self.source[self.pos..].chars().next()
    }

    fn bump_char(&mut self) -> Option<char> {
        let ch = self.peek_char()?;
        self.pos += ch.len_utf8();
        if ch == '\r' {
            if self.peek_char() == Some('\n') {
                self.pos += 1;
            }
            self.line += 1;
            self.col = 1;
            return Some('\n');
        }
        if ch == '\n' {
            self.line += 1;
            self.col = 1;
            return Some('\n');
        }
        self.col += 1;
        Some(ch)
    }

    fn error(
        &mut self,
        id: ErrorId,
        span: Span,
        message: impl Into<String>,
        suggestion: Option<String>,
    ) {
        if self.diagnostics.len() >= MAX_DIAGNOSTICS {
            return;
        }
        self.diagnostics.push(Diagnostic::new(
            self.file,
            self.source,
            id,
            span,
            message,
            suggestion,
        ));
    }
}

fn is_ident_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_'
}

fn is_ident_continue(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn char_label(ch: char) -> String {
    match ch {
        '\n' => "\\n".to_string(),
        '\r' => "\\r".to_string(),
        '\t' => "\\t".to_string(),
        ch if ch.is_control() => format!("U+{:04X}", ch as u32),
        ch => ch.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classes(src: &str) -> Vec<Tk> {
        lex("t.sfr", src)
            .tokens
            .into_iter()
            .map(|t| t.kind.class())
            .collect()
    }

    #[test]
    fn hello_tokens_have_no_lex_errors() {
        let src = "\
main {
    name := \"SARFAR\"
    number := 100

    echo(\"Hello from {name}\")
    echo(number + 50)
}
";
        let out = lex("hello.sfr", src);
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert_eq!(out.tokens.first().map(|t| t.kind.class()), Some(Tk::Main));
        assert!(matches!(
            out.tokens.last().map(|t| &t.kind),
            Some(TokenKind::Eof)
        ));
        let string = out.tokens.iter().find_map(|t| match &t.kind {
            TokenKind::String(parts) if parts.len() == 2 => Some(parts),
            _ => None,
        });
        let parts = string.expect("interpolated string");
        assert!(matches!(&parts[0], StringPiece::Text(text) if text == "Hello from "));
        match &parts[1] {
            StringPiece::Expr(tokens) => match &tokens[0].kind {
                TokenKind::Ident(name) => assert_eq!(name, "name"),
                other => panic!("expected ident, got {other:?}"),
            },
            other => panic!("expected interpolation, got {other:?}"),
        }
    }

    #[test]
    fn keywords_and_operators() {
        let got = classes("mut if else repeat for in return echo true false int string bool\n");
        assert!(got.contains(&Tk::Mut));
        assert!(!got.contains(&Tk::ColonEq));
        assert_eq!(
            classes(":= = == != <= >= && || -> + - * / % !"),
            vec![
                Tk::ColonEq,
                Tk::Eq,
                Tk::EqEq,
                Tk::NotEq,
                Tk::Le,
                Tk::Ge,
                Tk::AndAnd,
                Tk::OrOr,
                Tk::Arrow,
                Tk::Plus,
                Tk::Minus,
                Tk::Star,
                Tk::Slash,
                Tk::Percent,
                Tk::Bang,
                Tk::Eof,
            ]
        );
    }

    #[test]
    fn newlines_inside_parentheses_are_whitespace() {
        let got = classes("echo(\n  1\n)\n");
        assert_eq!(
            got,
            vec![
                Tk::Echo,
                Tk::LParen,
                Tk::Int,
                Tk::RParen,
                Tk::Newline,
                Tk::Eof
            ]
        );
    }

    #[test]
    fn comments_do_not_swallow_the_newline() {
        let got = classes("x := 1 // comment\ny := 2\n");
        assert_eq!(
            got,
            vec![
                Tk::Ident,
                Tk::ColonEq,
                Tk::Int,
                Tk::Newline,
                Tk::Ident,
                Tk::ColonEq,
                Tk::Int,
                Tk::Newline,
                Tk::Eof,
            ]
        );
    }

    #[test]
    fn unexpected_character_and_bad_escape_and_unterminated_string() {
        let at = lex("t.sfr", "main { @ }\n");
        assert_eq!(at.diagnostics[0].id, "SFR-E0001");
        let esc = lex("t.sfr", "main { echo(\"\\q\") }\n");
        assert!(esc.diagnostics.iter().any(|d| d.id == "SFR-E0003"));
        let open = lex("t.sfr", "main { echo(\"hi) }\n");
        assert!(open.diagnostics.iter().any(|d| d.id == "SFR-E0002"));
    }

    #[test]
    fn integer_too_large_for_i128_is_a_lex_error() {
        let src = format!("main {{ echo({}) }}\n", "9".repeat(50));
        let out = lex("t.sfr", &src);
        assert!(out.diagnostics.iter().any(|d| d.id == "SFR-E0004"));
    }
}
