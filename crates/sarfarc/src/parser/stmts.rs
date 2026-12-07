//! Blocks and statements.

use super::Parser;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::lexer::Tk;
use crate::span::{Pos, Span};

/// The hidden name a `for` loop with a tuple pattern binds each element to
/// (v0.37). `$` cannot start a SARFAR name.
const FOR_ITEM: &str = "$item";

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

    /// `(a, b) :=` starts a destructuring binding (v0.32): parentheses on
    /// one line, then `:=`. Since v0.37 they may nest, `(a, (b, _)) :=`;
    /// anything else inside them is checked by the type checker.
    fn tuple_let_follows(&mut self) -> bool {
        if !self.at(Tk::LParen) {
            return false;
        }
        let mark = self.mark();
        let mut depth = 0usize;
        let mut ok = false;
        loop {
            match self.peek().kind.class() {
                Tk::LParen => depth += 1,
                Tk::RParen => {
                    depth -= 1;
                    if depth == 0 {
                        self.bump();
                        ok = self.at(Tk::ColonEq);
                        break;
                    }
                }
                Tk::Newline | Tk::Eof | Tk::LBrace | Tk::RBrace => break,
                _ => {}
            }
            self.bump();
        }
        self.reset(mark);
        ok
    }

    /// `(a, b) := init` after an optional `mut` (v0.32), with nested tuple
    /// patterns and `_` since v0.37.
    fn parse_let_tuple(&mut self, start: Pos, mutable: bool) -> Stmt {
        let pattern = self.parse_tuple_pattern();
        if !self.eat(Tk::ColonEq) {
            self.error_here(
                "expected `:=` after `(a, b)`",
                Some("Write `(a, b) := tuple`.".into()),
            );
        }
        let init = self.parse_expr();
        Stmt::LetTuple {
            mutable,
            pattern,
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
        // `for (a, b) in xs` (v0.37): the element is bound to a hidden name
        // that spans the pattern, then taken apart.
        let mut pattern = None;
        let (mut name, mut name_span) = self.parse_for_name(&mut pattern);
        // `for i, x in xs` (v0.28): the first name is the index.
        let mut index = None;
        if pattern.is_none() && self.eat(Tk::Comma) {
            index = Some((name, name_span));
            (name, name_span) = self.parse_for_name(&mut pattern);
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
            pattern,
            iter,
            body,
            span: Span::new(start, self.prev_span.end),
        }
    }

    /// The element name of a `for` loop, or a tuple pattern, which is
    /// stored in `pattern` and stands for the hidden name (v0.37).
    fn parse_for_name(&mut self, pattern: &mut Option<Pattern>) -> (String, Span) {
        if !self.at(Tk::LParen) {
            return self.expect_ident();
        }
        let tuple = self.parse_tuple_pattern();
        let span = tuple.span();
        *pattern = Some(tuple);
        (FOR_ITEM.to_string(), span)
    }

    /// `(p, p, ...)` (v0.37): at least two elements, each `_`, a literal, a
    /// nested tuple, `Name(...)`, or a name. After a bad element, one error
    /// and a skip to the closing `)`, so the arm or statement goes on.
    pub(super) fn parse_tuple_pattern(&mut self) -> Pattern {
        let open = self.bump().span;
        let mut elems = Vec::new();
        let mut broken = false;
        while !self.at(Tk::RParen) && !self.at(Tk::Eof) {
            let (name, name_span, sub) = self.parse_pattern_element();
            if name.is_empty() && sub.is_none() {
                broken = true;
                break;
            }
            elems.push(PatBinding {
                field: elems.len().to_string(),
                field_span: open,
                name,
                name_span,
                sub,
            });
            if !self.eat(Tk::Comma) {
                break;
            }
        }
        if broken || !self.expect(Tk::RParen, "`)`") {
            self.skip_to_close_paren();
            broken = true;
        }
        let span = Span::new(open.start, self.prev_span.end);
        if elems.len() < 2 && !broken {
            self.error(
                span,
                "a tuple pattern has at least two elements, such as `(a, b)`",
                Some("Write the element's pattern without parentheses.".into()),
            );
        }
        Pattern::Tuple { elems, span }
    }

    /// Past the `)` that closes a tuple pattern with an error in it, on the
    /// same line (v0.37). Stops before a newline, `{`, or `}`, except that a
    /// `{ ... }` closed on the same line with more of the pattern after it,
    /// such as the set literal in `({1, 2}, _)` (v0.38), is skipped.
    fn skip_to_close_paren(&mut self) {
        let mut depth = 0usize;
        loop {
            match self.peek().kind.class() {
                Tk::LParen => depth += 1,
                Tk::RParen if depth == 0 => {
                    self.bump();
                    return;
                }
                Tk::RParen => depth -= 1,
                Tk::LBrace if self.braces_inside_pattern() => {
                    let mut braces = 0usize;
                    loop {
                        match self.bump().kind.class() {
                            Tk::LBrace => braces += 1,
                            Tk::RBrace if braces == 1 => break,
                            Tk::RBrace => braces -= 1,
                            _ => {}
                        }
                    }
                    continue;
                }
                Tk::Newline | Tk::Eof | Tk::LBrace | Tk::RBrace => return,
                _ => {}
            }
            self.bump();
        }
    }

    /// At a `{`: whether its `}` comes on the same line and is followed
    /// by more of the line, so the braces are a value inside the pattern,
    /// not the block of an arm or loop.
    fn braces_inside_pattern(&self) -> bool {
        let mut braces = 0usize;
        let mut rest = self.tokens[self.pos..].iter();
        for token in rest.by_ref() {
            match token.kind.class() {
                Tk::LBrace => braces += 1,
                Tk::RBrace => {
                    braces = braces.saturating_sub(1);
                    if braces == 0 {
                        break;
                    }
                }
                Tk::Newline | Tk::Eof => return false,
                _ => {}
            }
        }
        rest.next().is_some_and(|token| {
            !matches!(
                token.kind.class(),
                Tk::Newline | Tk::Eof | Tk::LBrace | Tk::RBrace
            )
        })
    }

    /// One nested pattern: after `field:`, or an element of a tuple pattern.
    /// Returns the name a plain name binds (empty for anything else), its
    /// span, and the nested pattern, if it is not a plain name. Patterns
    /// count toward the nesting limit (v0.37).
    fn parse_pattern_element(&mut self) -> (String, Span, Option<Pattern>) {
        if !self.enter() {
            self.leave();
            return (String::new(), self.peek().span, None);
        }
        let element = self.pattern_element();
        self.leave();
        element
    }

    fn pattern_element(&mut self) -> (String, Span, Option<Pattern>) {
        if self.at(Tk::LParen) {
            let pattern = self.parse_tuple_pattern();
            return (String::new(), pattern.span(), Some(pattern));
        }
        if self.literal_pattern_follows() {
            let literal = self.parse_literal_pattern();
            let span = literal.span();
            return (String::new(), span, Some(Pattern::Literal(literal)));
        }
        let (name, span) = self.expect_ident();
        if name == "_" {
            return (String::new(), span, Some(Pattern::Wildcard(span)));
        }
        if self.eat(Tk::LParen) {
            let fields = self.parse_pattern_bindings();
            let pattern = Pattern::Fields {
                name: name.clone(),
                span,
                fields,
            };
            return (name, span, Some(pattern));
        }
        (name, span, None)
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
                // `(0, y) { ... }` (v0.37): a tuple arm.
                let mut tuple = None;
                let mut tuple_elems = Vec::new();
                let (variant, variant_span, literal) = if self.at(Tk::LParen) {
                    if let Pattern::Tuple { elems, span } = self.parse_tuple_pattern() {
                        tuple = Some(span);
                        tuple_elems = elems;
                    }
                    let span = tuple.unwrap_or(self.prev_span);
                    (String::new(), span, None)
                } else if self.literal_pattern_follows() {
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
                if (!variant.is_empty() || literal.is_some() || tuple.is_some())
                    && else_arm.is_some()
                {
                    misplaced_else.get_or_insert(variant_span);
                }
                let bindings = if tuple.is_some() {
                    tuple_elems
                } else if literal.is_none() && self.eat(Tk::LParen) {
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
                    tuple,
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
                // `field: pattern` (v0.31): a literal, `Name(...)`, a name,
                // and since v0.37 `(a, b)` or `_`.
                let (name, span, nested) = self.parse_pattern_element();
                sub = nested;
                (name, span)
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
