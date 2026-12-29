//! Primary expressions and literals: numbers, strings with interpolation,
//! arrays, maps, and struct and variant literals.

use super::Parser;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::lexer::{Tk, Token, TokenKind};
use crate::span::{Pos, Span};

/// The fix for an expression that was cut by the end of a line (v0.92).
const OVER_LINES: &str = "The end of a line ends a statement, except inside brackets: put the whole expression in `(...)`, and it can go over as many lines as it needs, for example `total := (net` and in the next line `+ tax)`.";

impl Parser<'_> {
    /// At `(`: true when the first argument is written `name: value`.
    pub(super) fn named_args_follow(&mut self) -> bool {
        let mark = self.mark();
        self.bump();
        // `Name(..base)` (v0.41) is a struct literal too.
        let yes = self.at(Tk::DotDot)
            || self.at(Tk::Ident) && {
                self.bump();
                self.at(Tk::Colon)
            };
        self.reset(mark);
        yes
    }

    /// `Name(field: value, ...)`. The type checker decides whether `Name` is a
    /// struct (`SFR-E0041` when it is a function).
    pub(super) fn parse_struct_literal(&mut self, callee: Expr) -> Expr {
        self.bump();
        let mut enum_name = None;
        let (name, name_span) = match &callee {
            Expr::Name { name, span } => (name.clone(), *span),
            Expr::Field {
                recv,
                field,
                field_span,
                ..
            } if matches!(recv.as_ref(), Expr::Name { .. }) => {
                if let Expr::Name { name, span } = recv.as_ref() {
                    enum_name = Some((name.clone(), *span));
                }
                (field.clone(), *field_span)
            }
            // `shapes.Shape.Square(side: 1)` (v0.53): a variant of an enum
            // reached through an import alias. The enum is kept as one
            // dotted name, which loading resolves.
            Expr::Field {
                recv,
                field,
                field_span,
                ..
            } if matches!(recv.as_ref(), Expr::Field { recv: inner, .. } if matches!(inner.as_ref(), Expr::Name { .. })) =>
            {
                if let Expr::Field {
                    recv: inner,
                    field: enum_field,
                    field_span: enum_span,
                    ..
                } = recv.as_ref()
                {
                    if let Expr::Name { name, span } = inner.as_ref() {
                        enum_name = Some((format!("{name}.{enum_field}"), span.merge(*enum_span)));
                    }
                }
                (field.clone(), *field_span)
            }
            other => {
                self.error(
                    other.span(),
                    "only a struct name can take named fields",
                    Some("Write `Name(field: value)` with the struct's name.".into()),
                );
                (String::new(), other.span())
            }
        };
        let mut fields = Vec::new();
        let mut base = None;
        loop {
            // `..base` (v0.41), always last.
            if self.eat(Tk::DotDot) {
                base = Some(Box::new(self.parse_expr()));
                if self.at(Tk::Comma) {
                    self.error_here(
                        "`..base` comes last in a struct literal",
                        Some("Write the fields first: `Name(field: value, ..base)`.".into()),
                    );
                }
                break;
            }
            if !self.at(Tk::Ident) {
                self.error_here(
                    "every field in a struct literal is named: `field: value`",
                    Some("Name each field, for example `Point(x: 1, y: 2)`.".into()),
                );
                break;
            }
            let (fname, fname_span) = self.expect_ident();
            if !self.eat(Tk::Colon) {
                self.error_here(
                    "every field in a struct literal is named: `field: value`",
                    Some("Name each field, for example `Point(x: 1, y: 2)`.".into()),
                );
                break;
            }
            let value = self.parse_expr();
            fields.push(FieldInit {
                name: fname,
                name_span: fname_span,
                value,
            });
            if !self.eat(Tk::Comma) {
                break;
            }
            if self.at(Tk::RParen) {
                self.error_here(
                    "trailing commas are not allowed",
                    Some("Remove the comma after the last field.".into()),
                );
                break;
            }
        }
        if !self.expect(Tk::RParen, "`)`") {
            while !self.at(Tk::RParen) && !self.at(Tk::Eof) && !self.at(Tk::Newline) {
                self.bump();
            }
            self.eat(Tk::RParen);
        }
        Expr::Struct {
            enum_name,
            name,
            name_span,
            fields,
            base,
            span: Span::new(callee.span().start, self.prev_span.end),
        }
    }

    pub(super) fn parse_primary(&mut self) -> Expr {
        if self.at_expr_boundary() {
            let span = self.peek().span;
            // A line that ends with an operator (v0.92).
            let ends = self.at(Tk::Newline)
                && self.tokens[..self.pos]
                    .last()
                    .is_some_and(|t| crate::lexer::joins_values(t.kind.class()));
            self.error(
                span,
                "expected an expression",
                Some(if ends {
                    OVER_LINES.into()
                } else {
                    "Write a value, a name, or a parenthesized expression.".into()
                }),
            );
            return Expr::Error { span };
        }
        if self.at(Tk::If) {
            return self.parse_if_expr();
        }
        if self.at(Tk::Match) {
            return self.parse_match_expr();
        }
        if self.at(Tk::Fn) {
            return self.parse_lambda();
        }
        // `..5` or `..=5` where a value goes: an open range (v0.58).
        if self.at(Tk::DotDot) || self.at(Tk::DotDotEq) {
            let inclusive = self.at(Tk::DotDotEq);
            let dots = self.bump().span;
            if self.range_end_missing() {
                self.open_range(None, None, inclusive, dots);
                return Expr::Error { span: dots };
            }
            let end = self.parse_add();
            let span = dots.merge(end.span());
            self.open_range(None, Some(&end), inclusive, span);
            return Expr::Error { span };
        }
        let tok = self.bump();
        match tok.kind {
            TokenKind::Int(n) => match i64::try_from(n) {
                Ok(value) => Expr::Int {
                    value,
                    span: tok.span,
                },
                Err(_) => {
                    self.error_id(
                        tok.span,
                        ErrorId::IntOutOfRange,
                        format!("integer literal `{n}` is outside signed 64-bit range"),
                        Some(
                            "The only out-of-positive-range literal accepted is `-9223372036854775808`.".into(),
                        ),
                    );
                    Expr::Error { span: tok.span }
                }
            },
            TokenKind::Float(value) => Expr::Float {
                value,
                span: tok.span,
            },
            TokenKind::Decimal(value) => Expr::Decimal {
                value,
                span: tok.span,
            },
            TokenKind::True => Expr::Bool {
                value: true,
                span: tok.span,
            },
            TokenKind::False => Expr::Bool {
                value: false,
                span: tok.span,
            },
            TokenKind::String(pieces) => self.parse_string(pieces, false, tok.span),
            TokenKind::Lines(pieces) => self.parse_string(pieces, true, tok.span),
            TokenKind::Ident(name) => Expr::Name {
                name,
                span: tok.span,
            },
            // `int.label` (v0.50): a built-in type that can implement a
            // trait, named before `.` to reach its methods. The type
            // checker resolves the name; anywhere else it is a type.
            TokenKind::TyInt | TokenKind::TyFloat | TokenKind::TyString | TokenKind::TyBool
                if self.at(Tk::Dot) =>
            {
                let name = match tok.kind {
                    TokenKind::TyInt => "int",
                    TokenKind::TyFloat => "float",
                    TokenKind::TyString => "string",
                    _ => "bool",
                };
                Expr::Name {
                    name: name.to_string(),
                    span: tok.span,
                }
            }
            TokenKind::LParen => {
                let expr = self.parse_expr();
                // `(a, b)` (v0.32); `(a)` only groups.
                if self.eat(Tk::Comma) {
                    let mut elems = vec![expr];
                    loop {
                        elems.push(self.parse_expr());
                        if !self.eat(Tk::Comma) {
                            break;
                        }
                    }
                    self.expect(Tk::RParen, "`)`");
                    return Expr::Tuple {
                        elems,
                        span: Span::new(tok.span.start, self.prev_span.end),
                    };
                }
                self.expect(Tk::RParen, "`)`");
                expr
            }
            TokenKind::LBracket => self.parse_array(tok.span.start),
            TokenKind::LBrace => self.parse_map(tok.span.start),
            TokenKind::Clone => {
                self.expect(Tk::LParen, "`(`");
                let expr = self.parse_expr();
                self.expect(Tk::RParen, "`)`");
                Expr::Clone {
                    expr: Box::new(expr),
                    span: Span::new(tok.span.start, self.prev_span.end),
                }
            }
            TokenKind::Error => Expr::Error { span: tok.span },
            _ => {
                let what = tok.kind.describe();
                // A line that begins with an operator (v0.92): the one
                // before ended its statement.
                let begins = self.tokens[..self.pos.saturating_sub(1)]
                    .last()
                    .is_none_or(|t| t.kind.class() == Tk::Newline);
                let cut = begins && crate::lexer::joins_values(tok.kind.class());
                self.error(
                    tok.span,
                    format!("expected an expression, found {what}"),
                    Some(if cut {
                        OVER_LINES.into()
                    } else {
                        "Write a value, a name, or a parenthesized expression.".into()
                    }),
                );
                // The rest of the line says nothing more.
                while cut && !matches!(self.peek().kind.class(), Tk::Newline | Tk::RBrace | Tk::Eof)
                {
                    self.bump();
                }
                Expr::Error { span: tok.span }
            }
        }
    }

    pub(super) fn parse_array(&mut self, start: Pos) -> Expr {
        let elems = if self.at(Tk::RBracket) {
            Vec::new()
        } else {
            self.parse_separated(Tk::RBracket)
        };
        self.expect(Tk::RBracket, "`]`");
        Expr::Array {
            elems,
            span: Span::new(start, self.prev_span.end),
        }
    }

    /// After `{` in an expression: `key: value` entries, comma-separated,
    /// newlines allowed, no trailing comma (v0.19). At the start of a
    /// statement `{` is a block instead.
    pub(super) fn parse_map(&mut self, start: Pos) -> Expr {
        let mut entries = Vec::new();
        self.skip_nl();
        // `{a, b}` (v0.38): a first value with no `:` after it makes a set.
        if !self.at(Tk::RBrace) && !self.at(Tk::Eof) {
            let mark = self.mark();
            let errors = self.diagnostics.len();
            let first = self.parse_expr();
            self.skip_nl();
            if self.at(Tk::Comma) || self.at(Tk::RBrace) {
                return self.parse_set(start, first);
            }
            self.diagnostics.truncate(errors);
            self.reset(mark);
        }
        while !self.at(Tk::RBrace) && !self.at(Tk::Eof) {
            let key = self.parse_expr();
            if !self.eat(Tk::Colon) {
                self.error_here(
                    "expected `:` between a map key and its value",
                    Some("Write map entries as `key: value`, for example `{\"a\": 1}`.".into()),
                );
                break;
            }
            let value = self.parse_expr();
            entries.push((key, value));
            self.skip_nl();
            if !self.eat(Tk::Comma) {
                break;
            }
            self.skip_nl();
            if self.at(Tk::RBrace) {
                self.error_here(
                    "trailing commas are not allowed",
                    Some("Remove the comma after the last entry.".into()),
                );
            }
        }
        self.skip_nl();
        self.expect(Tk::RBrace, "`}`");
        Expr::MapLit {
            entries,
            span: Span::new(start, self.prev_span.end),
        }
    }

    /// The rest of `{first, ...}` (v0.38).
    fn parse_set(&mut self, start: Pos, first: Expr) -> Expr {
        let mut elems = vec![first];
        while self.eat(Tk::Comma) {
            self.skip_nl();
            if self.at(Tk::RBrace) {
                self.error_here(
                    "trailing commas are not allowed",
                    Some("Remove the comma after the last value.".into()),
                );
                break;
            }
            elems.push(self.parse_expr());
            self.skip_nl();
        }
        if self.at(Tk::Colon) {
            self.error_here(
                "a set literal holds values, not `key: value` entries",
                Some("Write `{1, 2}` for a set, or `{1: a, 2: b}` for a map, with `:` in every entry.".into()),
            );
            while !self.at(Tk::RBrace) && !self.at(Tk::Eof) {
                self.bump();
            }
        }
        self.skip_nl();
        self.expect(Tk::RBrace, "`}`");
        Expr::SetLit {
            elems,
            span: Span::new(start, self.prev_span.end),
        }
    }

    pub(super) fn parse_separated(&mut self, closer: Tk) -> Vec<Expr> {
        let mut items = vec![self.parse_expr()];
        while self.eat(Tk::Comma) {
            if self.at(closer) {
                self.error_here(
                    "trailing commas are not allowed",
                    Some("Remove the comma after the last item.".into()),
                );
                break;
            }
            items.push(self.parse_expr());
        }
        items
    }

    pub(super) fn parse_string(
        &mut self,
        pieces: Vec<crate::lexer::StringPiece>,
        lines: bool,
        span: Span,
    ) -> Expr {
        let mut parts = Vec::new();
        for piece in pieces {
            match piece {
                crate::lexer::StringPiece::Text(text) => parts.push(StrPart::Text(text)),
                crate::lexer::StringPiece::Expr(mut tokens) => {
                    let end_span = tokens.last().map(|t| t.span).unwrap_or(span);
                    tokens.push(Token {
                        kind: TokenKind::Eof,
                        span: end_span,
                    });
                    let mut sub = Parser {
                        file: self.file,
                        source: self.source,
                        tokens,
                        pos: 0,
                        prev_span: span,
                        diagnostics: Vec::new(),
                        depth: self.depth,
                        aborted: false,
                        lets: Vec::new(),
                    };
                    let expr = sub.parse_expr();
                    if !sub.at(Tk::Eof) {
                        let fix = if sub.at(Tk::Colon) {
                            // `{n:05}`, `{x:.2}` (v0.92).
                            "There is no format after a `:`. Write a call that gives the text: `{pad_start(to_string(n), 5, \"0\")}` for a width, `{to_fixed(x, 2)}` for places, `{group_digits(x, \",\")}` for thousands, `{hex(n)}`."
                        } else {
                            "An interpolation contains exactly one expression."
                        };
                        sub.error_here("unexpected token in interpolation", Some(fix.into()));
                    }
                    let before = self.diagnostics.len();
                    self.lets.extend(sub.lets.drain(..).map(|mut binding| {
                        binding.diagnostic += before;
                        binding
                    }));
                    self.diagnostics.append(&mut sub.diagnostics);
                    parts.push(StrPart::Expr(expr));
                    if sub.aborted {
                        self.abort();
                        break;
                    }
                }
            }
        }
        Expr::Str { parts, lines, span }
    }
}
