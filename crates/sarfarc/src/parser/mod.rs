//! Recursive-descent parser for the SARFAR grammar.
//!
//! On a syntax error the parser records a diagnostic and keeps going so one
//! file can report more than one mistake. Later phases do not run when any
//! parse diagnostic was produced.

use crate::ast::*;
use crate::diagnostics::{Diagnostic, ErrorId, MAX_DIAGNOSTICS, MAX_NESTING};
use crate::lexer::{Tk, Token, TokenKind, I64_MIN_MAGNITUDE};
use crate::span::{Pos, Span};

mod items;
mod stmts;

#[derive(Debug)]
pub struct ParseOutput {
    pub program: Program,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn parse(file: &str, source: &str, mut tokens: Vec<Token>) -> ParseOutput {
    let has_eof = matches!(tokens.last().map(|t| t.kind.class()), Some(Tk::Eof));
    if !has_eof {
        tokens.push(Token {
            kind: TokenKind::Eof,
            span: Span::point(1, 1),
        });
    }
    let mut parser = Parser {
        file,
        source,
        tokens,
        pos: 0,
        prev_span: Span::point(1, 1),
        diagnostics: Vec::new(),
        depth: 0,
        aborted: false,
    };
    let program = parser.parse_program();
    ParseOutput {
        program,
        diagnostics: parser.diagnostics,
    }
}

struct Mark {
    pos: usize,
    prev_span: Span,
}

struct Parser<'a> {
    file: &'a str,
    source: &'a str,
    tokens: Vec<Token>,
    pos: usize,
    prev_span: Span,
    diagnostics: Vec<Diagnostic>,
    /// Nesting of the tree being built: expressions, operator and postfix
    /// chains, blocks, and `else if`. Capped at [`MAX_NESTING`] (`SFR-E0046`).
    depth: u32,
    /// Set after `SFR-E0046`: parsing jumped to the end of the input.
    aborted: bool,
}

impl Parser<'_> {
    /// Go one level deeper. Past the limit, report `SFR-E0046` once and skip
    /// to the end of the input, so no pass ever sees a tree that deep.
    fn enter(&mut self) -> bool {
        self.depth += 1;
        if self.depth > MAX_NESTING && !self.aborted {
            let span = self.peek().span;
            self.error_id(
                span,
                ErrorId::TooDeep,
                format!("code is nested more than {MAX_NESTING} levels deep"),
                Some(
                    "Split the expression or block, for example by binding parts of it to locals."
                        .into(),
                ),
            );
            self.abort();
        }
        !self.aborted
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }

    fn abort(&mut self) {
        self.aborted = true;
        self.pos = self.tokens.len() - 1;
    }

    fn parse_program(&mut self) -> Program {
        let mut items = Vec::new();
        self.skip_nl();
        while !self.at(Tk::Eof) {
            let before = self.pos;
            if let Some(item) = self.parse_item() {
                items.push(item);
            }
            self.skip_nl();
            if self.pos == before {
                self.bump();
            }
        }
        Program { items }
    }

    fn parse_expr(&mut self) -> Expr {
        if !self.enter() {
            self.leave();
            return Expr::Error {
                span: self.peek().span,
            };
        }
        let expr = self.parse_or();
        self.leave();
        expr
    }

    /// `parse_unary` for the operand of a prefix operator, one level deeper.
    fn parse_operand(&mut self) -> Expr {
        if !self.enter() {
            self.leave();
            return Expr::Error {
                span: self.peek().span,
            };
        }
        let expr = self.parse_unary();
        self.leave();
        expr
    }

    fn parse_or(&mut self) -> Expr {
        self.parse_binary(&[Tk::OrOr], |p| p.parse_and())
    }

    fn parse_and(&mut self) -> Expr {
        self.parse_binary(&[Tk::AndAnd], |p| p.parse_eq())
    }

    fn parse_eq(&mut self) -> Expr {
        self.parse_binary(&[Tk::EqEq, Tk::NotEq], |p| p.parse_rel())
    }

    fn parse_rel(&mut self) -> Expr {
        self.parse_binary(&[Tk::Lt, Tk::Le, Tk::Gt, Tk::Ge], |p| p.parse_add())
    }

    fn parse_add(&mut self) -> Expr {
        self.parse_binary(&[Tk::Plus, Tk::Minus], |p| p.parse_mul())
    }

    fn parse_mul(&mut self) -> Expr {
        self.parse_binary(&[Tk::Star, Tk::Slash, Tk::Percent], |p| p.parse_unary())
    }

    fn parse_binary(&mut self, ops: &[Tk], mut next: impl FnMut(&mut Self) -> Expr) -> Expr {
        let mut left = next(self);
        // Each operator in a chain nests the tree one level, though the
        // parser itself only loops.
        let base = self.depth;
        while let Some(op) = self.eat_binop(ops) {
            if !self.enter() {
                break;
            }
            let right = next(self);
            let span = left.span().merge(right.span());
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                span,
            };
        }
        self.depth = base;
        left
    }

    fn eat_binop(&mut self, ops: &[Tk]) -> Option<BinOp> {
        let class = self.peek().kind.class();
        if !ops.contains(&class) {
            return None;
        }
        let op = match class {
            Tk::OrOr => BinOp::Or,
            Tk::AndAnd => BinOp::And,
            Tk::EqEq => BinOp::Eq,
            Tk::NotEq => BinOp::NotEq,
            Tk::Lt => BinOp::Lt,
            Tk::Le => BinOp::LtEq,
            Tk::Gt => BinOp::Gt,
            Tk::Ge => BinOp::GtEq,
            Tk::Plus => BinOp::Add,
            Tk::Minus => BinOp::Sub,
            Tk::Star => BinOp::Mul,
            Tk::Slash => BinOp::Div,
            Tk::Percent => BinOp::Rem,
            _ => return None,
        };
        self.bump();
        Some(op)
    }

    fn parse_unary(&mut self) -> Expr {
        if self.at(Tk::Minus) {
            let start = self.peek().span.start;
            self.bump();
            if let TokenKind::Int(n) = self.peek().kind {
                if n == I64_MIN_MAGNITUDE {
                    let lit = self.bump();
                    return Expr::Int {
                        value: i64::MIN,
                        span: Span::new(start, lit.span.end),
                    };
                }
            }
            let expr = self.parse_operand();
            return Expr::Unary {
                op: UnaryOp::Neg,
                span: Span::new(start, expr.span().end),
                expr: Box::new(expr),
            };
        }
        if self.at(Tk::Bang) {
            let start = self.peek().span.start;
            self.bump();
            let expr = self.parse_operand();
            return Expr::Unary {
                op: UnaryOp::Not,
                span: Span::new(start, expr.span().end),
                expr: Box::new(expr),
            };
        }
        if self.at(Tk::Amp) {
            let start = self.peek().span.start;
            self.bump();
            let mutable = self.eat(Tk::Mut);
            let expr = self.parse_operand();
            return Expr::Borrow {
                mutable,
                span: Span::new(start, expr.span().end),
                expr: Box::new(expr),
            };
        }
        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> Expr {
        let mut expr = self.parse_primary();
        // Like an operator chain, each call, index, or field nests one level.
        let base = self.depth;
        loop {
            let postfix = self.at(Tk::LParen)
                || self.at(Tk::LBracket)
                || self.at(Tk::Dot)
                || self.at(Tk::Question);
            if postfix && !self.enter() {
                break;
            }
            if self.at(Tk::LParen) && self.named_args_follow() {
                expr = self.parse_struct_literal(expr);
            } else if self.eat(Tk::LParen) {
                let args = if self.at(Tk::RParen) {
                    Vec::new()
                } else {
                    self.parse_separated(Tk::RParen)
                };
                self.expect(Tk::RParen, "`)`");
                let span = Span::new(expr.span().start, self.prev_span.end);
                expr = Expr::Call {
                    callee: Box::new(expr),
                    args,
                    span,
                };
            } else if self.eat(Tk::LBracket) {
                let index = self.parse_expr();
                self.expect(Tk::RBracket, "`]`");
                let span = Span::new(expr.span().start, self.prev_span.end);
                expr = Expr::Index {
                    recv: Box::new(expr),
                    index: Box::new(index),
                    span,
                };
            } else if self.eat(Tk::Question) {
                let span = Span::new(expr.span().start, self.prev_span.end);
                expr = Expr::Try {
                    expr: Box::new(expr),
                    span,
                };
            } else if self.eat(Tk::Dot) {
                let (field, field_span) = self.expect_ident();
                let span = Span::new(expr.span().start, self.prev_span.end);
                expr = Expr::Field {
                    recv: Box::new(expr),
                    field,
                    field_span,
                    span,
                };
            } else {
                break;
            }
        }
        self.depth = base;
        expr
    }

    /// At `(`: true when the first argument is written `name: value`.
    fn named_args_follow(&mut self) -> bool {
        let mark = self.mark();
        self.bump();
        let yes = self.at(Tk::Ident) && {
            self.bump();
            self.at(Tk::Colon)
        };
        self.reset(mark);
        yes
    }

    /// `Name(field: value, ...)`. The type checker decides whether `Name` is a
    /// struct (`SFR-E0041` when it is a function).
    fn parse_struct_literal(&mut self, callee: Expr) -> Expr {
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
        loop {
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
            span: Span::new(callee.span().start, self.prev_span.end),
        }
    }

    fn parse_primary(&mut self) -> Expr {
        if self.at_expr_boundary() {
            let span = self.peek().span;
            self.error(
                span,
                "expected an expression",
                Some("Write a value, a name, or a parenthesized expression.".into()),
            );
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
            TokenKind::True => Expr::Bool {
                value: true,
                span: tok.span,
            },
            TokenKind::False => Expr::Bool {
                value: false,
                span: tok.span,
            },
            TokenKind::String(pieces) => self.parse_string(pieces, tok.span),
            TokenKind::Ident(name) => Expr::Name {
                name,
                span: tok.span,
            },
            TokenKind::LParen => {
                let expr = self.parse_expr();
                self.expect(Tk::RParen, "`)`");
                expr
            }
            TokenKind::LBracket => self.parse_array(tok.span.start),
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
                self.error(
                    tok.span,
                    format!("expected an expression, found {}", tok.kind.describe()),
                    Some("Write a value, a name, or a parenthesized expression.".into()),
                );
                Expr::Error { span: tok.span }
            }
        }
    }

    fn parse_array(&mut self, start: Pos) -> Expr {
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

    fn parse_separated(&mut self, closer: Tk) -> Vec<Expr> {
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

    fn parse_string(&mut self, pieces: Vec<crate::lexer::StringPiece>, span: Span) -> Expr {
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
                    };
                    let expr = sub.parse_expr();
                    if !sub.at(Tk::Eof) {
                        sub.error_here(
                            "unexpected token in interpolation",
                            Some("An interpolation contains exactly one expression.".into()),
                        );
                    }
                    self.diagnostics.append(&mut sub.diagnostics);
                    parts.push(StrPart::Expr(expr));
                    if sub.aborted {
                        self.abort();
                        break;
                    }
                }
            }
        }
        Expr::Str { parts, span }
    }

    fn parse_type(&mut self) -> Type {
        if self.eat(Tk::Amp) {
            // Where a reference type may appear is a type-checker rule (SFR-E0031),
            // so the parser accepts `&T` in any type position.
            let mutable = self.eat(Tk::Mut);
            let inner = Box::new(self.parse_type());
            return if mutable {
                Type::RefMut(inner)
            } else {
                Type::Ref(inner)
            };
        }
        if self.eat(Tk::TyInt) {
            return Type::Int;
        }
        if self.eat(Tk::TyString) {
            return Type::String;
        }
        if self.eat(Tk::TyBool) {
            return Type::Bool;
        }
        if self.eat(Tk::LBracket) {
            let inner = self.parse_type();
            self.expect(Tk::RBracket, "`]`");
            return Type::Array(Box::new(inner));
        }
        if let TokenKind::Ident(name) = &self.peek().kind {
            // Whether a struct or enum by that name exists is a type-checker
            // rule (SFR-E0039).
            let name = name.clone();
            self.bump();
            // `Pair[int, string]` (v0.16).
            let mut args = Vec::new();
            if self.eat(Tk::LBracket) {
                loop {
                    args.push(self.parse_type());
                    if !self.eat(Tk::Comma) {
                        break;
                    }
                }
                self.expect(Tk::RBracket, "`]`");
            }
            return Type::Named(name, args);
        }
        self.error_here(
            "expected a type (`int`, `string`, `bool`, `[...]`, `&...`, or a struct or enum name)",
            Some("Name the type explicitly, for example `int` or `[string]`.".into()),
        );
        Type::Error
    }

    fn at_expr_boundary(&self) -> bool {
        matches!(
            self.peek().kind.class(),
            Tk::Newline | Tk::Eof | Tk::RBrace | Tk::RParen | Tk::RBracket | Tk::Comma | Tk::Else
        )
    }

    fn expect_ident(&mut self) -> (String, Span) {
        if let TokenKind::Ident(name) = &self.peek().kind {
            let name = name.clone();
            let span = self.peek().span;
            self.bump();
            (name, span)
        } else {
            let span = self.peek().span;
            let found = self.peek().kind.describe();
            self.error(
                span,
                format!("expected a name, found {found}"),
                Some(
                    "Names start with a letter or `_` and continue with letters, digits, or `_`."
                        .into(),
                ),
            );
            (String::new(), span)
        }
    }

    fn expect(&mut self, tk: Tk, expected: &str) -> bool {
        if self.eat(tk) {
            true
        } else {
            let found = self.peek().kind.describe();
            self.error_here(
                format!("expected {expected}, found {found}"),
                Some(format!("Add {expected} here.")),
            );
            false
        }
    }

    fn skip_nl(&mut self) {
        while self.at(Tk::Newline) {
            self.bump();
        }
    }

    fn sync_stmt(&mut self) {
        while !self.at(Tk::Newline) && !self.at(Tk::RBrace) && !self.at(Tk::Eof) {
            self.bump();
        }
        self.skip_nl();
    }

    fn sync_toplevel(&mut self) {
        if self.at(Tk::LBrace) {
            let _ = self.parse_block();
            return;
        }
        while !self.at(Tk::Newline) && !self.at(Tk::Eof) && !self.at(Tk::LBrace) {
            self.bump();
        }
        self.skip_nl();
    }

    fn at(&self, tk: Tk) -> bool {
        self.peek().kind.class() == tk
    }

    fn eat(&mut self, tk: Tk) -> bool {
        if self.at(tk) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn bump(&mut self) -> Token {
        let tok = self.peek().clone();
        if !matches!(tok.kind, TokenKind::Eof) && self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        } else if !matches!(tok.kind, TokenKind::Eof) {
            self.pos = self.tokens.len() - 1;
        }
        self.prev_span = tok.span;
        tok
    }

    fn mark(&self) -> Mark {
        Mark {
            pos: self.pos,
            prev_span: self.prev_span,
        }
    }

    fn reset(&mut self, mark: Mark) {
        self.pos = mark.pos;
        self.prev_span = mark.prev_span;
    }

    fn error_here(&mut self, message: impl Into<String>, suggestion: Option<String>) {
        let span = self.peek().span;
        self.error(span, message, suggestion);
    }

    fn error(&mut self, span: Span, message: impl Into<String>, suggestion: Option<String>) {
        self.error_id(span, ErrorId::Parse, message, suggestion);
    }

    fn error_id(
        &mut self,
        span: Span,
        id: ErrorId,
        message: impl Into<String>,
        suggestion: Option<String>,
    ) {
        // After SFR-E0046 the rest of the input was skipped; errors about the
        // cut-off would only be noise.
        if self.diagnostics.len() >= MAX_DIAGNOSTICS || (self.aborted && id != ErrorId::TooDeep) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;

    fn parse_src(src: &str) -> ParseOutput {
        let lexed = lex("t.sfr", src);
        assert!(lexed.diagnostics.is_empty(), "{:?}", lexed.diagnostics);
        parse("t.sfr", src, lexed.tokens)
    }

    #[test]
    fn parses_hello_shape() {
        let src = "\
main {
    name := \"SARFAR\"
    number := 100

    echo(\"Hello from {name}\")
    echo(number + 50)
}
";
        let out = parse_src(src);
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert_eq!(out.program.items.len(), 1);
        match &out.program.items[0] {
            Item::Main(main) => assert_eq!(main.body.stmts.len(), 4),
            other => panic!("expected main, got {other:?}"),
        }
    }

    #[test]
    fn parses_function_if_repeat_for() {
        let src = "\
add(a: int, b: int) -> int {
    return a + b
}

main {
    if add(1, 2) == 3 {
        echo(1)
    } else {
        echo(0)
    }
    repeat 2 {
        echo(1)
    }
    for x in [1, 2] {
        echo(x)
    }
}
";
        let out = parse_src(src);
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        assert!(matches!(out.program.items[0], Item::Function(_)));
        assert!(matches!(out.program.items[1], Item::Main(_)));
    }

    #[test]
    fn same_line_statements_are_a_parse_error() {
        let out = parse_src("main { echo(1) echo(2) }\n");
        assert!(out.diagnostics.iter().any(|d| d.id == "SFR-E0005"));
    }

    #[test]
    fn folds_i64_min_and_rejects_the_positive_magnitude() {
        let ok = parse_src("main { echo(-9223372036854775808) }\n");
        assert!(ok.diagnostics.is_empty(), "{:?}", ok.diagnostics);
        let bad = parse_src("main { echo(9223372036854775808) }\n");
        assert!(bad.diagnostics.iter().any(|d| d.id == "SFR-E0004"));
    }
}
