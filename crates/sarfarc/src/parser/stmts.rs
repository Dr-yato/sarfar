//! Blocks and statements.

use super::let_fix::Pending;
use super::Parser;
use crate::ast::*;
use crate::diagnostics::{ErrorId, MAX_DIAGNOSTICS};
use crate::lexer::{Tk, TokenKind};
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
        // `@allow(...)` inside a block (v0.52): it is about a whole file.
        if self.at(Tk::At) {
            let span = self.peek().span;
            self.error(
                span,
                "`@allow(...)` is a declaration for the whole file, at the top level",
                Some("Move it out of the block, above `main` and the functions.".into()),
            );
            while !self.at(Tk::Newline) && !self.at(Tk::Eof) && !self.at(Tk::RBrace) {
                self.bump();
            }
            return Stmt::Expr {
                expr: Expr::Error { span },
                span,
            };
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
    /// since v0.66 a struct or variant pattern starts one too,
    /// `Point(x, y) :=`. Anything else inside them is checked by the type
    /// checker.
    fn tuple_let_follows(&mut self) -> bool {
        let mark = self.mark();
        if self.fields_pattern_follows() {
            self.bump();
        }
        if !self.at(Tk::LParen) {
            self.reset(mark);
            return false;
        }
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

    /// At a name followed by `(`: the start of `Name(field, ...)`, a struct
    /// or variant pattern (v0.66).
    fn fields_pattern_follows(&self) -> bool {
        matches!(&self.peek().kind, TokenKind::Ident(name) if name != "_")
            && self
                .tokens
                .get(self.pos + 1)
                .is_some_and(|t| t.kind.class() == Tk::LParen)
    }

    /// `Name(field: pattern, ...)` in `for` or `:=` (v0.66).
    fn parse_fields_pattern(&mut self) -> Pattern {
        let (name, span) = self.expect_ident();
        self.bump();
        let fields = self.parse_pattern_bindings(&name);
        Pattern::Fields { name, span, fields }
    }

    /// `(a, b) := init` after an optional `mut` (v0.32), with nested tuple
    /// patterns and `_` since v0.37, and `Point(x, y) := init` since v0.66.
    fn parse_let_tuple(&mut self, start: Pos, mutable: bool) -> Stmt {
        let fields = self.fields_pattern_follows();
        let pattern = if fields {
            self.parse_fields_pattern()
        } else {
            self.parse_tuple_pattern()
        };
        if !self.eat(Tk::ColonEq) {
            let (message, fix) = if fields {
                (
                    "expected `:=` after `Name(...)`",
                    "Write `Point(x, y) := value`.",
                )
            } else {
                ("expected `:=` after `(a, b)`", "Write `(a, b) := tuple`.")
            };
            self.error_here(message, Some(fix.into()));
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
        if self.at(Tk::LParen) || self.fields_pattern_follows() {
            return self.parse_let_tuple(start, mutable);
        }
        let (name, name_span) = self.expect_ident();
        let ty = if self.eat(Tk::Colon) {
            Some(self.parse_type())
        } else {
            None
        };
        // `mut x = 1`, `x: int = 1`: one error, and the value is read, so
        // nothing after it is reported (v0.81).
        if self.at(Tk::Eq) {
            let at = self.bump().span;
            let known = self.diagnostics.len();
            let init = self.parse_expr();
            // Past the cap nothing is reported, and no fix is looked for.
            if self.diagnostics.len() == known && known < MAX_DIAGNOSTICS {
                // Which edit is right depends on where the name is bound:
                // `let_fix.rs` writes it once the file is parsed.
                self.error(at, "expected `:=` in a binding", None);
                if self.diagnostics.len() > known {
                    self.lets.push(Pending {
                        name: name_span,
                        diagnostic: known,
                    });
                }
            }
            return Stmt::Let {
                mutable,
                name,
                name_span,
                ty,
                init,
                span: Span::new(start, self.prev_span.end),
            };
        }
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
        let keyword = self.bump().span;
        // A bare `return` (v0.72), in a function that returns nothing.
        let value = if self.at(Tk::Newline) || self.at(Tk::RBrace) || self.at(Tk::Eof) {
            Expr::nothing(Span::new(keyword.end, keyword.end))
        } else {
            self.parse_expr()
        };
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
        // `for i in 0..n` and `for i in 1..=n` (v0.28): a range written in
        // the loop counts without making a `range` value.
        let iter = self.parse_expr();
        if let (Expr::Range { .. }, Some((_, index_span))) = (&iter, &index) {
            self.error(
                *index_span,
                "a range has no index: its numbers are the index",
                Some(format!("Write `for {name} in ...` with one name.")),
            );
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

    /// The element name of a `for` loop, or a tuple pattern (v0.37) or a
    /// struct or variant pattern (v0.66), which is stored in `pattern` and
    /// stands for the hidden name.
    fn parse_for_name(&mut self, pattern: &mut Option<Pattern>) -> (String, Span) {
        if !self.at(Tk::LParen) && !self.fields_pattern_follows() {
            return self.expect_ident();
        }
        let start = self.peek().span;
        let tuple = if self.at(Tk::LParen) {
            self.parse_tuple_pattern()
        } else {
            self.parse_fields_pattern()
        };
        // The whole pattern: a struct pattern's own span is its name's.
        let span = start.merge(self.prev_span);
        *pattern = Some(tuple);
        (FOR_ITEM.to_string(), span)
    }

    /// `(p, p, ...)` (v0.37): at least two elements, each a whole pattern.
    /// After a bad element, one error and a skip to the closing `)`, so the
    /// arm or statement goes on.
    pub(super) fn parse_tuple_pattern(&mut self) -> Pattern {
        let open = self.bump().span;
        let mut elems = Vec::new();
        let mut broken = false;
        while !self.at(Tk::RParen) && !self.at(Tk::Eof) {
            let errors = self.diagnostics.len();
            let elem = self.parse_pattern();
            let empty = matches!(&elem, Pattern::Name { name, .. } if name.is_empty());
            if empty || self.diagnostics.len() > errors {
                broken = true;
                break;
            }
            elems.push(elem);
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
                let pattern = self.parse_pattern();
                if else_arm.is_some() {
                    misplaced_else.get_or_insert(pattern.span());
                }
                let ends_in_value = matches!(
                    pattern.alternatives().last(),
                    Some(Pattern::Literal(_) | Pattern::Range { .. })
                );
                if ends_in_value && !self.at(Tk::LBrace) && !self.at(Tk::If) {
                    // `1 + 1 { ... }`: one error, then on to the block.
                    let span = pattern.span().merge(self.peek().span);
                    self.error_id(
                        span,
                        ErrorId::MatchPattern,
                        "a pattern is a single value, such as `0`, `-1`, `\"quit\"`, or `true`",
                        Some(
                            "Compute other values in a guard instead: `x if x == 1 + 1 { ... }`."
                                .into(),
                        ),
                    );
                    while !self.at(Tk::LBrace) && !self.at(Tk::Newline) && !self.at(Tk::Eof) {
                        self.bump();
                    }
                }
                // `if cond` (v0.27): the arm runs only when `cond` holds.
                let guard = self.eat(Tk::If).then(|| self.parse_expr());
                let body = self.parse_block();
                arms.push(MatchArm {
                    pattern,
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

    /// A whole pattern: an optional `name @` (v0.42), then one alternative
    /// or several separated by `|` (v0.42). `@` covers all of them.
    fn parse_pattern(&mut self) -> Pattern {
        let start = self.peek().span;
        if !self.enter() {
            self.leave();
            return Pattern::Name {
                name: String::new(),
                span: start,
            };
        }
        let mut at = None;
        // `_` binds nothing, so `_ @ p` is not a binding.
        let named = match &self.peek().kind {
            TokenKind::Ident(name) if name != "_" => Some(name.clone()),
            _ => None,
        };
        if let Some(name) = named {
            let mark = self.mark();
            let name_span = self.bump().span;
            if self.eat(Tk::At) {
                at = Some((name, name_span));
            } else {
                self.reset(mark);
            }
        }
        let mut alts = vec![self.parse_alternative()];
        loop {
            if self.at(Tk::OrOr) {
                let span = self.bump().span;
                self.error(
                    span,
                    "alternatives in a pattern are separated by `|`, not `||`",
                    Some("Write one `|` between alternatives: `1 | 2`.".into()),
                );
            } else if !self.eat(Tk::Pipe) {
                break;
            }
            alts.push(self.parse_alternative());
        }
        let span = start.merge(self.prev_span);
        let pattern = if alts.len() == 1 {
            alts.pop().expect("one alternative")
        } else {
            let span = alts[0].span().merge(self.prev_span);
            Pattern::Or { alts, span }
        };
        self.leave();
        match at {
            Some((name, name_span)) => Pattern::At {
                name,
                name_span,
                pattern: Box::new(pattern),
                span,
            },
            None => pattern,
        }
    }

    /// One alternative: a name, `Name(field: pattern, ...)`, a literal, a
    /// tuple pattern or `_` (v0.37), or a range of `int`s (v0.42): `1..=9`,
    /// `0..10`, `10..`, `..0`, `..=0`.
    fn parse_alternative(&mut self) -> Pattern {
        let start = self.peek().span;
        let alt = if self.at(Tk::LParen) {
            self.parse_tuple_pattern()
        } else if self.at(Tk::DotDot) || self.at(Tk::DotDotEq) {
            let inclusive = self.at(Tk::DotDotEq);
            self.bump();
            let end = self.parse_range_end(true);
            Pattern::Range {
                start: None,
                end,
                inclusive,
                span: start.merge(self.prev_span),
            }
        } else if self.literal_pattern_follows() {
            let literal = self.parse_literal_pattern();
            if self.at(Tk::DotDot) || self.at(Tk::DotDotEq) {
                let inclusive = self.at(Tk::DotDotEq);
                self.bump();
                // `10..` has no end; `..=` always needs one.
                let end = self.parse_range_end(inclusive);
                Pattern::Range {
                    start: Some(literal),
                    end,
                    inclusive,
                    span: start.merge(self.prev_span),
                }
            } else {
                Pattern::Literal(literal)
            }
        } else {
            let (name, span) = self.expect_ident();
            if name == "_" {
                Pattern::Wildcard(span)
            } else if !name.is_empty() && self.eat(Tk::LParen) {
                let fields = self.parse_pattern_bindings(&name);
                Pattern::Fields { name, span, fields }
            } else {
                Pattern::Name { name, span }
            }
        };
        if self.at(Tk::At) {
            // `1 @ x`, `a @ b @ 1`, `1 | n @ 2`: one error, then go on.
            let span = self.bump().span;
            self.error(
                span,
                "`@` comes right after the one name at the start of a pattern",
                Some("Write `name @ pattern`, such as `n @ 1..=9` or `n @ 1 | 2`: the name binds the whole value the pattern matched.".into()),
            );
            return self.parse_alternative();
        }
        alt
    }

    /// The end of a range pattern, after `..` or `..=`. `None` when it may
    /// be left out and is.
    fn parse_range_end(&mut self, required: bool) -> Option<Expr> {
        if self.literal_pattern_follows() {
            return Some(self.parse_literal_pattern());
        }
        if required {
            let found = self.peek().kind.describe();
            self.error_here(
                format!("expected the end of the range, found {found}"),
                Some("Write an `int` after `..=` or before `..`: `1..=9`, `..=0`, `10..`.".into()),
            );
        }
        None
    }

    /// `Some(3)`, `Some((a, b))`, `Some(Paid(on))`, `Some(n @ 1..=9)` (v0.81): a pattern
    /// where a field's name must come first. One error, which writes it
    /// with the field, in place of one for every token after it. `None`
    /// when a name, or `field:`, follows.
    fn pattern_without_field(&mut self, owner: &str) -> Option<PatBinding> {
        let nested = self.at(Tk::Ident)
            && self
                .tokens
                .get(self.pos + 1)
                .is_some_and(|t| matches!(t.kind, TokenKind::LParen | TokenKind::At));
        let range = self.at(Tk::DotDot) || self.at(Tk::DotDotEq);
        if !(nested || range || self.at(Tk::LParen) || self.literal_pattern_follows()) {
            return None;
        }
        let known = self.diagnostics.len();
        let start = self.peek().span;
        let pattern = self.parse_pattern();
        let span = start.merge(self.prev_span);
        // The fields of the prelude's variants; others are declared where
        // the parser does not look.
        let field = match owner {
            "Some" | "Ok" => "value",
            "Err" => "error",
            _ => "field",
        };
        if self.diagnostics.len() == known {
            let text = crate::pretty::pattern_text(&pattern);
            let whose = if field == "field" {
                ", with the field's name as it is declared"
            } else {
                ""
            };
            self.error(
                span,
                format!("the pattern `{text}` needs the name of the field it is for"),
                Some(format!("Write `{owner}({field}: {text})`{whose}.")),
            );
        }
        Some(PatBinding {
            field: field.to_string(),
            field_span: start,
            pattern,
        })
    }

    /// After `owner(` in a pattern: `field` or `field: pattern`,
    /// comma-separated.
    pub(super) fn parse_pattern_bindings(&mut self, owner: &str) -> Vec<PatBinding> {
        let mut bindings = Vec::new();
        while !self.at(Tk::RParen) && !self.at(Tk::Eof) {
            if let Some(binding) = self.pattern_without_field(owner) {
                bindings.push(binding);
                if !self.eat(Tk::Comma) {
                    break;
                }
                continue;
            }
            let (field, field_span) = self.expect_ident();
            if field.is_empty() {
                break;
            }
            // `field: pattern` (v0.31): a name, a literal, `Name(...)`, since
            // v0.37 a tuple pattern or `_`, and since v0.42 a range, an
            // or-pattern, or `name @ pattern`.
            let pattern = if self.eat(Tk::Colon) {
                self.parse_pattern()
            } else if field == "_" {
                // `Some(_)` (v0.81): any value of the one field.
                Pattern::Wildcard(field_span)
            } else {
                Pattern::Name {
                    name: field.clone(),
                    span: field_span,
                }
            };
            bindings.push(PatBinding {
                field,
                field_span,
                pattern,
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
