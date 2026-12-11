//! Blocks and statements.

use super::Parser;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::lexer::Tk;
use crate::span::{Pos, Span};

impl Parser<'_> {
    pub(super) fn parse_block(&mut self) -> Block {
        if !self.enter() {
            self.leave();
            return Block {
                stmts: Vec::new(),
                span: self.peek().span,
            };
        }
        let block = self.parse_block_body();
        self.leave();
        block
    }

    fn parse_block_body(&mut self) -> Block {
        let start = self.peek().span.start;
        if !self.eat(Tk::LBrace) {
            self.error_here(
                "expected `{` to start a block",
                Some("Open the block with `{` and close it with `}`.".into()),
            );
            let span = self.peek().span;
            return Block {
                stmts: Vec::new(),
                span,
            };
        }
        self.skip_nl();
        let mut stmts = Vec::new();
        while !self.at(Tk::RBrace) && !self.at(Tk::Eof) {
            let before = self.pos;
            stmts.push(self.parse_stmt());
            if self.at(Tk::RBrace) {
                break;
            }
            if self.at(Tk::Newline) {
                self.skip_nl();
                continue;
            }
            if self.at(Tk::Eof) {
                break;
            }
            self.error_here(
                "expected a newline between statements",
                Some("Put each statement on its own line. Semicolons are not used.".into()),
            );
            self.sync_stmt();
            if self.pos == before {
                self.bump();
            }
        }
        if !self.eat(Tk::RBrace) {
            self.error_here(
                "expected `}` to close this block",
                Some("Add `}` at the end of the block.".into()),
            );
        }
        Block {
            stmts,
            span: Span::new(start, self.prev_span.end),
        }
    }

    pub(super) fn parse_stmt(&mut self) -> Stmt {
        if self.at(Tk::If) {
            return self.parse_if();
        }
        if self.at(Tk::Repeat) {
            return self.parse_repeat();
        }
        if self.at(Tk::While) {
            let start = self.peek().span.start;
            self.bump();
            let cond = self.parse_expr();
            let body = self.parse_block();
            return Stmt::While {
                cond,
                body,
                span: Span::new(start, self.prev_span.end),
            };
        }
        if self.at(Tk::Break) {
            let span = self.bump().span;
            return Stmt::Break { span };
        }
        if self.at(Tk::Continue) {
            let span = self.bump().span;
            return Stmt::Continue { span };
        }
        if self.at(Tk::For) {
            return self.parse_for();
        }
        if self.at(Tk::Match) {
            return self.parse_match();
        }
        if self.at(Tk::Return) {
            return self.parse_return();
        }
        if self.at(Tk::LBrace) {
            let body = self.parse_block();
            let span = body.span;
            return Stmt::Block { body, span };
        }
        if self.at(Tk::Echo) {
            return self.parse_echo();
        }
        // `const NAME := value` inside a block (v0.36): one error, then read
        // the rest as the local it most likely means.
        if self.at(Tk::Const) {
            let mark = self.mark();
            self.bump();
            if self.looks_like_let() {
                self.reset(mark);
                self.error_here(
                    "a constant is declared at the top level, outside `main` and functions",
                    Some(
                        "Move it to the top level, or drop `const` for a local: `NAME := value`."
                            .into(),
                    ),
                );
                self.bump();
                return self.parse_let();
            }
            self.reset(mark);
        }
        if self.at(Tk::Mut) || self.looks_like_let() || self.tuple_let_follows() {
            return self.parse_let();
        }
        let start = self.peek().span.start;
        let expr = self.parse_expr();
        if self.eat(Tk::Eq) {
            return self.finish_assign(expr, start);
        }
        let span = Span::new(start, expr.span().end);
        Stmt::Expr { expr, span }
    }

    pub(super) fn looks_like_let(&mut self) -> bool {
        if !self.at(Tk::Ident) {
            return false;
        }
        let mark = self.mark();
        self.bump();
        let yes = self.at(Tk::ColonEq) || self.at(Tk::Colon);
        self.reset(mark);
        yes
    }

    /// `(a, b) :=` starts a destructuring binding (v0.32).
    fn tuple_let_follows(&mut self) -> bool {
        if !self.at(Tk::LParen) {
            return false;
        }
        let mark = self.mark();
        self.bump();
        let mut ok = false;
        while self.at(Tk::Ident) {
            self.bump();
            if self.eat(Tk::RParen) {
                ok = self.at(Tk::ColonEq);
                break;
            }
            if !self.eat(Tk::Comma) {
                break;
            }
        }
        self.reset(mark);
        ok
    }

    /// `(a, b) := init` after an optional `mut` (v0.32).
    fn parse_let_tuple(&mut self, start: Pos, mutable: bool) -> Stmt {
        let open = self.bump().span;
        let mut names = Vec::new();
        loop {
            let (name, span) = self.expect_ident();
            if name.is_empty() {
                break;
            }
            names.push((name, span));
            if !self.eat(Tk::Comma) {
                break;
            }
        }
        self.expect(Tk::RParen, "`)`");
        if names.len() < 2 {
            self.error(
                open.merge(self.prev_span),
                "taking a tuple apart needs at least two names, such as `(a, b) := pair`",
                Some("Bind the whole value with `name := ...` instead.".into()),
            );
        }
        if !self.eat(Tk::ColonEq) {
            self.error_here(
                "expected `:=` after `(a, b)`",
                Some("Write `(a, b) := tuple`.".into()),
            );
        }
        let init = self.parse_expr();
        Stmt::LetTuple {
            mutable,
            names,
            init,
            span: Span::new(start, self.prev_span.end),
        }
    }

    pub(super) fn parse_let(&mut self) -> Stmt {
        let start = self.peek().span.start;
        let mutable = self.eat(Tk::Mut);
        if self.at(Tk::LParen) {
            return self.parse_let_tuple(start, mutable);
        }
        let (name, name_span) = self.expect_ident();
        let ty = if self.eat(Tk::Colon) {
            Some(self.parse_type())
        } else {
            None
        };
        if !self.eat(Tk::ColonEq) {
            self.error_here(
                "expected `:=` in a binding",
                Some(
                    "Bindings are written `name := value`. Use `=` only to update a `mut` binding."
                        .into(),
                ),
            );
        }
        let init = self.parse_expr();
        Stmt::Let {
            mutable,
            name,
            name_span,
            ty,
            init,
            span: Span::new(start, self.prev_span.end),
        }
    }

    pub(super) fn finish_assign(&mut self, target: Expr, start: Pos) -> Stmt {
        let value = self.parse_expr();
        let span = Span::new(start, self.prev_span.end);
        match target {
            Expr::Name {
                name,
                span: name_span,
            } => Stmt::Assign {
                name,
                name_span,
                value,
                span,
            },
            target @ (Expr::Index { .. } | Expr::Field { .. }) => {
                let target_span = target.span();
                match place_parts(&target) {
                    Some((name, name_span, steps)) => Stmt::PlaceAssign {
                        name: name.to_string(),
                        name_span,
                        path: steps
                            .into_iter()
                            .map(|step| match step {
                                PlaceStep::Index(index) => Step::Index(index.clone()),
                                PlaceStep::Field(field, span) => Step::Field {
                                    name: field.to_string(),
                                    span,
                                },
                            })
                            .collect(),
                        value,
                        span,
                    },
                    None => {
                        self.error(
                            target_span,
                            "assignment target must be a name followed by indexes or fields, such as `grid[r][c]` or `p.x`",
                            Some("Assign into a named value. To change part of a temporary, bind it to a `mut` name first.".into()),
                        );
                        Stmt::Expr { expr: value, span }
                    }
                }
            }
            other => {
                self.error(
                    other.span(),
                    "invalid assignment target",
                    Some("Assign to a name (`x = 1`), an index (`xs[0] = 1`), or a field (`p.x = 1`).".into()),
                );
                Stmt::Expr { expr: other, span }
            }
        }
    }

    pub(super) fn parse_echo(&mut self) -> Stmt {
        let start = self.peek().span.start;
        self.bump();
        if !self.eat(Tk::LParen) {
            self.error_here(
                "expected `(` after `echo`",
                Some("Call it as `echo(value)`.".into()),
            );
        }
        let value = self.parse_expr();
        self.expect(Tk::RParen, "`)`");
        Stmt::Echo {
            value,
            span: Span::new(start, self.prev_span.end),
        }
    }

    pub(super) fn parse_return(&mut self) -> Stmt {
        let start = self.peek().span.start;
        self.bump();
        let value = self.parse_expr();
        Stmt::Return {
            value,
            span: Span::new(start, self.prev_span.end),
        }
    }

    /// `else if` nests the next `if` inside this one, so each link counts
    /// toward the nesting limit.
    pub(super) fn parse_if(&mut self) -> Stmt {
        if !self.enter() {
            self.leave();
            return Stmt::Expr {
                expr: Expr::Error {
                    span: self.peek().span,
                },
                span: self.peek().span,
            };
        }
        let stmt = self.parse_if_body();
        self.leave();
        stmt
    }

    fn parse_if_body(&mut self) -> Stmt {
        let start = self.peek().span.start;
        self.bump();
        let cond = self.parse_expr();
        let then_branch = self.parse_block();
        let else_branch = if self.consume_else() {
            if self.at(Tk::If) {
                Some(ElseBranch::If(Box::new(self.parse_if())))
            } else {
                Some(ElseBranch::Block(self.parse_block()))
            }
        } else {
            None
        };
        Stmt::If {
            cond,
            then_branch,
            else_branch,
            span: Span::new(start, self.prev_span.end),
        }
    }

    pub(super) fn parse_repeat(&mut self) -> Stmt {
        let start = self.peek().span.start;
        self.bump();
        let count = self.parse_expr();
        let body = self.parse_block();
        Stmt::Repeat {
            count,
            body,
            span: Span::new(start, self.prev_span.end),
        }
    }

    pub(super) fn parse_for(&mut self) -> Stmt {
        let start = self.peek().span.start;
        self.bump();
        let (mut name, mut name_span) = self.expect_ident();
        // `for i, x in xs` (v0.28): the first name is the index.
        let mut index = None;
        if self.eat(Tk::Comma) {
            let (element, element_span) = self.expect_ident();
            index = Some((name, name_span));
            (name, name_span) = (element, element_span);
        }
        if !self.eat(Tk::In) {
            self.error_here(
                "expected `in` in a `for` loop",
                Some("Write `for name in array { ... }`.".into()),
            );
        }
        self.range_ok = true;
        let mut iter = self.parse_expr();
        // `for i in 0..n` and `for i in 1..=n` (v0.28).
        let inclusive = self.at(Tk::DotDotEq);
        if self.eat(Tk::DotDot) || self.eat(Tk::DotDotEq) {
            let end = self.parse_expr();
            let span = iter.span().merge(end.span());
            iter = Expr::Range {
                start: Box::new(iter),
                end: Box::new(end),
                inclusive,
                span,
            };
            if let Some((_, index_span)) = &index {
                self.error(
                    *index_span,
                    "a range has no index: its numbers are the index",
                    Some(format!("Write `for {name} in ...` with one name.")),
                );
            }
        }
        let body = self.parse_block();
        Stmt::For {
            name,
            name_span,
            index,
            iter,
            body,
            span: Span::new(start, self.prev_span.end),
        }
    }

    /// `match subject { Variant(bindings) { ... } ... else { ... } }`. Arms
    /// are separated by newlines. `else`, if present, is checked to be last by
    /// the type checker, so a misplaced one gets a precise diagnostic.
    pub(super) fn parse_match(&mut self) -> Stmt {
        let (subject, arms, else_arm, span) = self.parse_match_parts();
        Stmt::Match {
            subject,
            arms,
            else_arm,
            span,
        }
    }

    /// The pieces of a `match`, shared by the statement and the expression.
    pub(super) fn parse_match_parts(&mut self) -> (Expr, Vec<MatchArm>, Option<Block>, Span) {
        let start = self.peek().span.start;
        self.bump();
        let subject = self.parse_expr();
        let mut arms = Vec::new();
        let mut else_arm: Option<Block> = None;
        let mut misplaced_else: Option<Span> = None;
        if !self.expect(Tk::LBrace, "`{`") {
            let span = Span::new(start, self.prev_span.end);
            return (subject, arms, else_arm, span);
        }
        self.skip_nl();
        while !self.at(Tk::RBrace) && !self.at(Tk::Eof) {
            let before = self.pos;
            if self.at(Tk::Else) {
                let else_span = self.bump().span;
                let block = self.parse_block();
                if else_arm.is_some() {
                    misplaced_else.get_or_insert(else_span);
                }
                else_arm = Some(block);
            } else {
                let arm_start = self.peek().span.start;
                let (variant, variant_span, literal) = if self.literal_pattern_follows() {
                    let mut literal = self.parse_literal_pattern();
                    if !self.at(Tk::LBrace) && !self.at(Tk::If) {
                        // `1 + 1 { ... }`: one error, then on to the block.
                        let span = literal.span().merge(self.peek().span);
                        self.error_id(
                            span,
                            ErrorId::MatchPattern,
                            "a pattern is a single value, such as `0`, `-1`, `\"quit\"`, or `true`",
                            Some("Compute other values in a guard instead: `x if x == 1 + 1 { ... }`.".into()),
                        );
                        while !self.at(Tk::LBrace) && !self.at(Tk::Newline) && !self.at(Tk::Eof) {
                            self.bump();
                        }
                        literal = Expr::Error { span };
                    }
                    (String::new(), literal.span(), Some(literal))
                } else {
                    let (variant, span) = self.expect_ident();
                    (variant, span, None)
                };
                if (!variant.is_empty() || literal.is_some()) && else_arm.is_some() {
                    misplaced_else.get_or_insert(variant_span);
                }
                let bindings = if literal.is_none() && self.eat(Tk::LParen) {
                    self.parse_pattern_bindings()
                } else {
                    Vec::new()
                };
                // `if cond` (v0.27): the arm runs only when `cond` holds.
                let guard = self.eat(Tk::If).then(|| self.parse_expr());
                let body = self.parse_block();
                arms.push(MatchArm {
                    variant,
                    variant_span,
                    bindings,
                    literal,
                    guard,
                    body,
                    span: Span::new(arm_start, self.prev_span.end),
                });
            }
            self.skip_nl();
            if self.pos == before {
                self.bump();
            }
        }
        self.expect(Tk::RBrace, "`}`");
        if let Some(span) = misplaced_else {
            self.error_id(
                span,
                ErrorId::MatchPattern,
                "`else` must be the last arm of a `match`, and there can be only one",
                Some("Move the `else` arm to the end.".into()),
            );
        }
        let span = Span::new(start, self.prev_span.end);
        (subject, arms, else_arm, span)
    }

    /// A literal arm starts with a number, `-`, a string, `true`, or `false`.
    pub(super) fn literal_pattern_follows(&self) -> bool {
        matches!(
            self.peek().kind.class(),
            Tk::Int | Tk::Float | Tk::Minus | Tk::String | Tk::True | Tk::False
        )
    }

    /// `0`, `-1`, `"quit"`, `true` (v0.27). Anything else in its place,
    /// such as an interpolated string or `1 + 1`, is `SFR-E0043`.
    fn parse_literal_pattern(&mut self) -> Expr {
        let expr = self.parse_unary();
        let ok = match &expr {
            Expr::Int { .. } | Expr::Bool { .. } => true,
            Expr::Unary {
                op: UnaryOp::Neg,
                expr: inner,
                ..
            } => matches!(inner.as_ref(), Expr::Int { .. }),
            Expr::Str { parts, .. } => parts.iter().all(|p| matches!(p, StrPart::Text(_))),
            _ => false,
        };
        if !ok {
            self.error_id(
                expr.span(),
                ErrorId::MatchPattern,
                "a pattern here is an `int`, a plain `string`, or `true` / `false`",
                Some("Write the value itself, such as `0`, `-1`, `\"quit\"`, or `true`. Compare anything else in a guard: `x if x == ...`.".into()),
            );
            return Expr::Error { span: expr.span() };
        }
        expr
    }

    /// After `(` in a pattern: `field` or `field: name`, comma-separated.
    pub(super) fn parse_pattern_bindings(&mut self) -> Vec<PatBinding> {
        let mut bindings = Vec::new();
        while !self.at(Tk::RParen) && !self.at(Tk::Eof) {
            let (field, field_span) = self.expect_ident();
            if field.is_empty() {
                break;
            }
            let mut sub = None;
            let (name, name_span) = if self.eat(Tk::Colon) {
                // `field: pattern` (v0.31): a literal, `Name(...)`, or a name.
                if self.literal_pattern_follows() {
                    let literal = self.parse_literal_pattern();
                    let span = literal.span();
                    sub = Some(Pattern::Literal(literal));
                    (String::new(), span)
                } else {
                    let (name, span) = self.expect_ident();
                    if self.eat(Tk::LParen) {
                        let fields = self.parse_pattern_bindings();
                        sub = Some(Pattern::Fields {
                            name: name.clone(),
                            span,
                            fields,
                        });
                    }
                    (name, span)
                }
            } else {
                (field.clone(), field_span)
            };
            bindings.push(PatBinding {
                field,
                field_span,
                name,
                name_span,
                sub,
            });
            if !self.eat(Tk::Comma) {
                break;
            }
        }
        self.expect(Tk::RParen, "`)`");
        bindings
    }

    pub(super) fn consume_else(&mut self) -> bool {
        let mark = self.mark();
        self.skip_nl();
        if self.eat(Tk::Else) {
            true
        } else {
            self.reset(mark);
            false
        }
    }
}
