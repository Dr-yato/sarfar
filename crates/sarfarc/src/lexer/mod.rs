//! Lexer for SARFAR v0.1.
//!
//! Newlines are tokens only outside `()`, `[]`, and string interpolations.
//! Inside those groups a newline is whitespace, so an expression may wrap.
//! A block opened with `{` inside a group (an `if` or `match` used as a
//! value, v0.22) is the exception: its statements are separated by newlines
//! again until its `}`.

use crate::diagnostics::{Diagnostic, ErrorId, MAX_DIAGNOSTICS, MAX_NAME_BYTES, MAX_NESTING};
use crate::span::{Pos, Span};

mod token;

pub use token::{Tk, Token, TokenKind};

/// Magnitude of `i64::MIN`. It does not itself fit in `i64`; unary minus folds it.
pub const I64_MIN_MAGNITUDE: i128 = 9_223_372_036_854_775_808;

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
    lex_at(file, source, 1)
}

/// Lex `source` as if it began on line `first_line`. The prelude uses this
/// so its spans never coincide with the program's.
pub fn lex_at(file: &str, source: &str, first_line: u32) -> LexOutput {
    let mut lexer = Lexer::new(file, source);
    lexer.line = first_line;
    lexer.first_line = first_line;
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
    /// `group` as it was at each open `{`, restored at the matching `}`. A
    /// block resets `group` to zero inside itself; a map literal keeps it.
    brace_groups: Vec<u32>,
    /// The previous token ends an expression or opens a block's header, so a
    /// following `{` starts a block and not a map literal.
    block_may_follow: bool,
    /// The previous token was `.`: a number now is a tuple position, so
    /// `t.0.1` is two of them, not `t` and the float `0.1` (v0.32).
    after_dot: bool,
    /// Depth of `{...}` string interpolations currently being lexed.
    interp: u32,
    /// Set after `SFR-E0046`: lexing stopped, and later errors would only be
    /// noise from the cut-off input.
    aborted: bool,
    /// The line number the source begins on ([`lex_at`]).
    first_line: u32,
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
            brace_groups: Vec::new(),
            block_may_follow: false,
            after_dot: false,
            interp: 0,
            aborted: false,
            first_line: 1,
        }
    }

    fn next_token(&mut self) -> Token {
        let token = self.next_token_raw();
        self.after_dot = matches!(token.kind, TokenKind::Dot);
        self.block_may_follow = matches!(
            token.kind,
            TokenKind::Ident(_)
                | TokenKind::Int(_)
                | TokenKind::Float(_)
                | TokenKind::Decimal(_)
                | TokenKind::String(_)
                | TokenKind::True
                | TokenKind::False
                | TokenKind::Question
                | TokenKind::RParen
                | TokenKind::RBracket
                | TokenKind::TyInt
                | TokenKind::TyString
                | TokenKind::TyBool
                | TokenKind::TyFloat
                | TokenKind::TyDecimal
                | TokenKind::Else
                | TokenKind::Main
                // `10.. { ... }`: an open range ends a `match` pattern (v0.42).
                | TokenKind::DotDot
        );
        token
    }

    fn next_token_raw(&mut self) -> Token {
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
        // `..=` and `..` (v0.28), the only operators longer than one char
        // that are not two.
        if two("..=") {
            self.bump_char();
            self.bump_char();
            self.bump_char();
            return Some(TokenKind::DotDotEq);
        }
        let kind = if two(":=") {
            TokenKind::ColonEq
        } else if two("..") {
            TokenKind::DotDot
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
                // Or-patterns and `@` bindings (v0.42); `||` is matched above.
                '|' => TokenKind::Pipe,
                '@' => TokenKind::At,
                '*' => TokenKind::Star,
                '/' => TokenKind::Slash,
                '%' => TokenKind::Percent,
                '?' => TokenKind::Question,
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
            TokenKind::LBrace => {
                self.brace_groups.push(self.group);
                if self.block_may_follow {
                    self.group = 0;
                }
            }
            TokenKind::RBrace => {
                if let Some(outer) = self.brace_groups.pop() {
                    self.group = outer;
                }
            }
            _ => {}
        }
    }

    fn lex_number(&mut self, start: Pos) -> Token {
        let mut text = String::new();
        self.take_digits(&mut text);
        if self.after_dot {
            // `t.0`: digits only (v0.32).
            return match text.parse::<i128>() {
                Ok(n) => self.finish(TokenKind::Int(n), start),
                Err(_) => self.finish(TokenKind::Error, start),
            };
        }
        // `1.5` and `2e10` are floats (v0.26). A dot needs a digit after it,
        // and an exponent needs digits, so `1.` and `1e` stay an integer
        // followed by something else.
        let mut float = false;
        if self.peek_char() == Some('.') && self.peek_nth(1).is_some_and(|c| c.is_ascii_digit()) {
            text.push(self.bump_char().unwrap_or('.'));
            self.take_digits(&mut text);
            float = true;
        }
        // `19.99d`, `5d` (v0.30): a `d` right after the digits, not the
        // start of a name.
        if self.peek_char() == Some('d') && !self.peek_nth(1).is_some_and(is_ident_continue) {
            self.bump_char();
            let span = Span::new(start, self.pos_now());
            return match crate::decimal::Dec::parse_unsigned(&text) {
                Ok(d) => self.finish(TokenKind::Decimal(d), start),
                Err(why) => {
                    self.error(
                        ErrorId::IntOutOfRange,
                        span,
                        format!("decimal literal `{text}d` {why}"),
                        Some("A `decimal` has at most 18 places after the point and about 38 digits in all.".to_string()),
                    );
                    self.finish(TokenKind::Error, start)
                }
            };
        }
        if matches!(self.peek_char(), Some('e' | 'E')) {
            let signed = matches!(self.peek_nth(1), Some('+' | '-'));
            let digit_at = if signed { 2 } else { 1 };
            if self.peek_nth(digit_at).is_some_and(|c| c.is_ascii_digit()) {
                self.bump_char();
                text.push('e');
                if signed {
                    text.push(self.bump_char().unwrap_or('+'));
                }
                self.take_digits(&mut text);
                float = true;
            }
        }
        let span = Span::new(start, self.pos_now());
        if float {
            return match text.parse::<f64>() {
                Ok(x) if x.is_finite() => self.finish(TokenKind::Float(x), start),
                _ => {
                    self.error(
                        ErrorId::IntOutOfRange,
                        span,
                        format!("number literal `{text}` is too large for a `float`"),
                        Some(
                            "A `float` holds finite values up to about `1.7976931348623157e308`."
                                .to_string(),
                        ),
                    );
                    self.finish(TokenKind::Error, start)
                }
            };
        }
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
            "impl" => TokenKind::Impl,
            "trait" => TokenKind::Trait,
            "import" => TokenKind::Import,
            "fn" => TokenKind::Fn,
            "const" => TokenKind::Const,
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
            "float" => TokenKind::TyFloat,
            "decimal" => TokenKind::TyDecimal,
            _ => TokenKind::Ident(text),
        };
        // A name of more than 255 bytes (v0.79): every use of a name hashes
        // or copies it, so its length must not be the program's to choose.
        if let TokenKind::Ident(name) = &kind {
            if name.len() > MAX_NAME_BYTES {
                let shown: String = name.chars().take(16).collect();
                let len = name.len();
                self.error(
                    ErrorId::Parse,
                    Span::new(start, Pos::new(self.line, self.col)),
                    format!("the name `{shown}...` is {len} bytes long, over the limit of {MAX_NAME_BYTES}"),
                    Some(format!(
                        "Use a shorter name, at most {MAX_NAME_BYTES} bytes, for example `{shown}`."
                    )),
                );
            }
        }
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
        if self.interp >= MAX_NESTING {
            let span = Span::point(self.line, self.col);
            self.error(
                ErrorId::TooDeep,
                span,
                format!("string interpolations are nested more than {MAX_NESTING} deep"),
                Some("Build the inner string in a local first, then interpolate the local.".into()),
            );
            self.aborted = true;
            self.pos = self.source.len();
            return Err(());
        }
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

    /// The character `n` places after the next one.
    fn peek_nth(&self, n: usize) -> Option<char> {
        self.source[self.pos..].chars().nth(n)
    }

    fn take_digits(&mut self, text: &mut String) {
        while matches!(self.peek_char(), Some(ch) if ch.is_ascii_digit()) {
            text.push(self.bump_char().unwrap_or('0'));
        }
    }

    fn bump_char(&mut self) -> Option<char> {
        let ch = self.peek_char()?;
        self.pos += ch.len_utf8();
        if ch == '\r' {
            if self.peek_char() == Some('\n') {
                self.pos += 1;
            }
            self.new_line();
            return Some('\n');
        }
        if ch == '\n' {
            self.new_line();
            return Some('\n');
        }
        self.col += 1;
        Some(ch)
    }

    /// The next line begins (v0.76). A file of more than
    /// [`crate::sources::MAX_LINES`] lines is `SFR-E0046` and its lexing
    /// stops there: every line of a file must stay inside the block of
    /// line numbers its file is given, below the next file's and far below
    /// the prelude's, by which passes tell the prelude from the program.
    fn new_line(&mut self) {
        self.line += 1;
        self.col = 1;
        // A file that ends right after its last line break is not one line
        // longer: only text on a line past the limit is refused.
        if self.line - self.first_line >= crate::sources::MAX_LINES
            && self.pos < self.source.len()
            && !self.aborted
        {
            let span = Span::point(self.line, 1);
            self.error(
                ErrorId::TooDeep,
                span,
                format!(
                    "a source file may have at most {} lines",
                    crate::sources::MAX_LINES
                ),
                Some("Split the file into files that import each other.".into()),
            );
            self.aborted = true;
            self.pos = self.source.len();
        }
    }

    fn error(
        &mut self,
        id: ErrorId,
        span: Span,
        message: impl Into<String>,
        suggestion: Option<String>,
    ) {
        if self.aborted {
            return;
        }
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
            classes(":= = == != <= >= && || -> + - * / % ! | @"),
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
                Tk::Pipe,
                Tk::At,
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
    fn a_block_inside_parentheses_has_newlines_again() {
        // `if x {` opens a block, so its newlines separate statements; the
        // newlines after `}` are whitespace again.
        let got = classes("f(if x {\n 1\n}\n)\n");
        assert_eq!(
            got,
            vec![
                Tk::Ident,
                Tk::LParen,
                Tk::If,
                Tk::Ident,
                Tk::LBrace,
                Tk::Newline,
                Tk::Int,
                Tk::Newline,
                Tk::RBrace,
                Tk::RParen,
                Tk::Newline,
                Tk::Eof
            ]
        );
    }

    #[test]
    fn a_map_literal_inside_parentheses_keeps_newlines_as_whitespace() {
        let got = classes("f({\n 1: 2\n})\n");
        assert_eq!(
            got,
            vec![
                Tk::Ident,
                Tk::LParen,
                Tk::LBrace,
                Tk::Int,
                Tk::Colon,
                Tk::Int,
                Tk::RBrace,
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
        let at = lex("t.sfr", "main { $ }\n");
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
