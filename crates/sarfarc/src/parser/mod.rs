//! Recursive-descent parser for the SARFAR grammar.
//!
//! On a syntax error the parser records a diagnostic and keeps going so one
//! file can report more than one mistake. Later phases do not run when any
//! parse diagnostic was produced.

use crate::ast::*;
use crate::diagnostics::{Diagnostic, ErrorId, MAX_DIAGNOSTICS, MAX_NESTING};
use crate::lexer::{Tk, Token, TokenKind, I64_MIN_MAGNITUDE};
use crate::span::Span;

mod items;
mod let_fix;
mod literals;
mod stmts;
mod values;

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
        lets: Vec::new(),
    };
    let program = parser.parse_program();
    if !parser.lets.is_empty() {
        let_fix::write_fixes(source, &program, &parser.lets, &mut parser.diagnostics);
    }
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
    /// The bindings written with `=`, whose fixes are written at the end.
    lets: Vec<let_fix::Pending>,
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
        self.parse_binary(&[Tk::Lt, Tk::Le, Tk::Gt, Tk::Ge], |p| p.parse_range())
    }

    /// `a..b` or `a..=b`: the source of a `for` loop (v0.28), and since
    /// v0.58 a value of type `range` anywhere. Looser than `+` and tighter
    /// than comparisons, so `0..n + 1` ends at `n + 1` and `r == 0..3`
    /// compares `r` with a range. A range does not chain, and both ends are
    /// written: an open range, `10..` or `..5`, is only a `match` pattern
    /// (`SFR-E0082` here).
    fn parse_range(&mut self) -> Expr {
        let start = self.parse_add();
        if !self.at(Tk::DotDot) && !self.at(Tk::DotDotEq) {
            return start;
        }
        let inclusive = self.at(Tk::DotDotEq);
        let dots = self.bump().span;
        if self.range_end_missing() {
            let span = start.span().merge(dots);
            self.open_range(Some(&start), None, inclusive, span);
            return Expr::Error { span };
        }
        let end = self.parse_add();
        let span = start.span().merge(end.span());
        if self.at(Tk::DotDot) || self.at(Tk::DotDotEq) {
            // `0..3..5`: one error, then skip the rest of the chain.
            let span = self.bump().span;
            self.error(
                span,
                "ranges do not chain: a range has one start and one end",
                Some("Write one range, `a..b`. To use a range as one side of `..`, which only takes `int`s, take its `.start` or `.end`.".into()),
            );
            if !self.range_end_missing() {
                let _ = self.parse_add();
            }
        }
        Expr::Range {
            start: Box::new(start),
            end: Box::new(end),
            inclusive,
            span,
        }
    }

    /// After `..`: nothing that can start an expression follows, so the
    /// range has no end. A `{` there opens a block (see the lexer).
    fn range_end_missing(&self) -> bool {
        self.at_expr_boundary() || self.at(Tk::LBrace)
    }

    /// `SFR-E0082` for an open range written where a value goes (v0.58):
    /// `10..` (`start` given) or `..5` (`end` given).
    fn open_range(
        &mut self,
        start: Option<&Expr>,
        end: Option<&Expr>,
        inclusive: bool,
        span: Span,
    ) {
        let dots = if inclusive { "..=" } else { ".." };
        let start_text = start.map(crate::pretty::expr_text);
        let end_text = end.map(crate::pretty::expr_text);
        let written = format!(
            "{}{dots}{}",
            start_text.as_deref().unwrap_or(""),
            end_text.as_deref().unwrap_or("")
        );
        let both = format!(
            "{}{dots}{}",
            start_text.as_deref().unwrap_or("0"),
            end_text.as_deref().unwrap_or("n")
        );
        self.error_id(
            span,
            ErrorId::InvalidRange,
            format!("an open range `{written}` is not a value"),
            Some(format!(
                "A range value has both ends, as in `{both}`. An open range is only a `match` pattern, as in `{written} {{ ... }}`."
            )),
        );
    }

    fn parse_add(&mut self) -> Expr {
        self.parse_binary(&[Tk::Plus, Tk::Minus], |p| p.parse_mul())
    }

    fn parse_mul(&mut self) -> Expr {
        self.parse_binary(&[Tk::Star, Tk::Slash, Tk::Percent], |p| p.parse_unary())
    }

    fn parse_binary(&mut self, ops: &[Tk], mut next: impl FnMut(&mut Self) -> Expr) -> Expr {
        // The span of `(a) - (b)` takes both parentheses (v0.73), so a fix
        // that replaces the whole expression leaves none behind.
        let start = self.peek().span.start;
        let mut left = next(self);
        // Each operator in a chain nests the tree one level, though the
        // parser itself only loops.
        let base = self.depth;
        while let Some(op) = self.eat_binop(ops) {
            if !self.enter() {
                break;
            }
            let right = next(self);
            let span = Span::new(start, self.prev_span.end);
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
                // `t.0` (v0.32): a tuple position is a field named by digits.
                let (field, field_span) = match self.peek().kind {
                    TokenKind::Int(n) => {
                        let span = self.bump().span;
                        (n.to_string(), span)
                    }
                    _ => self.expect_ident(),
                };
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

    /// A type, one level deeper (v0.79): `[[[...]]]` and `Option[...]`
    /// nest like expressions and share their cap (`SFR-E0046`).
    fn parse_type(&mut self) -> Type {
        if !self.enter() {
            self.leave();
            return Type::Error;
        }
        let ty = self.parse_type_inner();
        self.leave();
        ty
    }

    fn parse_type_inner(&mut self) -> Type {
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
        // `(int, string)` (v0.32): at least two elements.
        if self.at(Tk::LParen) {
            let start = self.peek().span;
            self.bump();
            let mut elems = Vec::new();
            if !self.at(Tk::RParen) {
                loop {
                    elems.push(self.parse_type());
                    if !self.eat(Tk::Comma) {
                        break;
                    }
                }
            }
            self.expect(Tk::RParen, "`)`");
            if elems.len() < 2 {
                self.error(
                    start.merge(self.prev_span),
                    "a tuple type has at least two elements, such as `(int, string)`",
                    Some(
                        "Write the type itself without parentheses, or add the other elements."
                            .into(),
                    ),
                );
                return Type::Error;
            }
            return Type::Tuple(elems);
        }
        // `fn(int, string) -> bool` (v0.25).
        if self.eat(Tk::Fn) {
            self.expect(Tk::LParen, "`(`");
            let mut params = Vec::new();
            if !self.at(Tk::RParen) {
                loop {
                    params.push(self.parse_type());
                    if !self.eat(Tk::Comma) {
                        break;
                    }
                }
            }
            self.expect(Tk::RParen, "`)`");
            // A function value always has a result, so its type names one.
            if !self.eat(Tk::Arrow) {
                self.error_here(
                    "expected `->` and a return type",
                    Some("A function type names its result: `fn(int) -> int`.".into()),
                );
            }
            let ret = self.parse_type();
            return Type::Fn(params, Box::new(ret));
        }
        // `dyn Shape` and `dyn Shape + Named` (v0.56). `dyn` is a keyword
        // only here, before a name, so a type or a local may still be called
        // `dyn`. Whether each name is a trait is a type-checker rule.
        if matches!(&self.peek().kind, TokenKind::Ident(word) if word == "dyn")
            && self.tokens.get(self.pos + 1).is_some_and(|t| {
                builtin_type_word(t.kind.class()).is_some() || t.kind.class() == Tk::Ident
            })
        {
            self.bump();
            let mut traits = vec![self.dyn_trait()];
            while self.eat(Tk::Plus) {
                traits.push(self.dyn_trait());
            }
            return Type::Dyn(traits);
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
        if self.eat(Tk::TyFloat) {
            return Type::Float;
        }
        if self.eat(Tk::TyDecimal) {
            return Type::Decimal;
        }
        if self.eat(Tk::LBracket) {
            let inner = self.parse_type();
            self.expect(Tk::RBracket, "`]`");
            return Type::Array(Box::new(inner));
        }
        if let TokenKind::Ident(_) = &self.peek().kind {
            // Whether a struct or enum by that name exists is a type-checker
            // rule (SFR-E0039). `shapes.Circle` (v0.53) names a type through
            // an import alias.
            let (name, _) = self.expect_path();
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
            "expected a type (`int`, `float`, `decimal`, `string`, `bool`, `[...]`, `&...`, `fn(...) -> ...`, `dyn Trait`, or a struct or enum name)",
            Some("Name the type explicitly, for example `int` or `[string]`.".into()),
        );
        Type::Error
    }

    /// A trait after `dyn` or `+`: a path, or a built-in type's keyword,
    /// which the type checker then reports as not a trait.
    fn dyn_trait(&mut self) -> String {
        if let Some(word) = builtin_type_word(self.peek().kind.class()) {
            self.bump();
            return word.to_string();
        }
        self.expect_path().0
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

    /// The token `n` places after the next one.
    fn peek_at(&self, n: usize) -> &Token {
        &self.tokens[(self.pos + n).min(self.tokens.len() - 1)]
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

/// The built-in type a keyword names (`int`), for `dyn int` (v0.56).
fn builtin_type_word(class: Tk) -> Option<&'static str> {
    match class {
        Tk::TyInt => Some("int"),
        Tk::TyFloat => Some("float"),
        Tk::TyDecimal => Some("decimal"),
        Tk::TyString => Some("string"),
        Tk::TyBool => Some("bool"),
        _ => None,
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
