//! `if` and `match` used as values (v0.22).
//!
//! A branch is an ordinary block. In a value position the block's last
//! statement is its value. A branch that ends in another `if` or `match`
//! statement is read as an expression, so those nest without extra syntax.

use super::Parser;
use crate::ast::*;
use crate::lexer::Tk;
use crate::span::Span;

impl Parser<'_> {
    pub(super) fn parse_if_expr(&mut self) -> Expr {
        if !self.enter() {
            self.leave();
            return Expr::Error {
                span: self.peek().span,
            };
        }
        let expr = self.parse_if_expr_body();
        self.leave();
        expr
    }

    fn parse_if_expr_body(&mut self) -> Expr {
        let start = self.peek().span.start;
        self.bump();
        let cond = self.parse_expr();
        let then_branch = value_block(self.parse_block());
        let else_branch = if self.consume_else() {
            if self.at(Tk::If) {
                let inner = self.parse_if_expr();
                Some(else_if_block(inner))
            } else {
                Some(value_block(self.parse_block()))
            }
        } else {
            None
        };
        Expr::If {
            cond: Box::new(cond),
            then_branch,
            else_branch,
            span: Span::new(start, self.prev_span.end),
        }
    }

    /// `fn(params) -> type { ... }` (v0.25). The body is a value block, so
    /// a trailing `if` or `match` is its value, as in a branch. Parameter
    /// types and `-> type` may be left out (v0.45): `fn(x) { x * 2 }`.
    pub(super) fn parse_lambda(&mut self) -> Expr {
        if !self.enter() {
            self.leave();
            return Expr::Error {
                span: self.peek().span,
            };
        }
        let start = self.peek().span.start;
        self.bump();
        let params = self.parse_closure_params();
        let ret = if self.eat(Tk::Arrow) {
            Some(self.parse_type())
        } else if self.at(Tk::LBrace) {
            None
        } else {
            self.error_here(
                "expected `->` and a result type, or `{` to start the closure's body",
                Some(
                    "Write `fn(x) { x * 2 }`, or with the result type, `fn(x) -> int { x * 2 }`."
                        .into(),
                ),
            );
            // Read what follows as a result type written without `->`.
            Some(self.parse_type())
        };
        let body = value_block(self.parse_block());
        self.leave();
        Expr::Lambda {
            params,
            ret,
            body,
            captures: Vec::new(),
            span: Span::new(start, self.prev_span.end),
        }
    }

    /// `(a, b: int)`: a closure's parameters, each a name with an optional
    /// `: type` (v0.45).
    fn parse_closure_params(&mut self) -> Vec<ClosureParam> {
        self.expect(Tk::LParen, "`(`");
        let mut params = Vec::new();
        if !self.at(Tk::RParen) && !self.at(Tk::Eof) {
            loop {
                let param_start = self.peek().span.start;
                let (name, name_span) = self.expect_ident();
                let ty = if self.eat(Tk::Colon) {
                    Some(self.parse_type())
                } else {
                    None
                };
                params.push(ClosureParam {
                    name,
                    name_span,
                    ty,
                    span: Span::new(param_start, self.prev_span.end),
                });
                if !self.eat(Tk::Comma) {
                    break;
                }
                if self.at(Tk::RParen) {
                    self.error_here(
                        "trailing commas are not allowed",
                        Some("Remove the comma after the last parameter.".into()),
                    );
                    break;
                }
            }
        }
        self.expect(Tk::RParen, "`)`");
        params
    }

    pub(super) fn parse_match_expr(&mut self) -> Expr {
        if !self.enter() {
            self.leave();
            return Expr::Error {
                span: self.peek().span,
            };
        }
        let (subject, arms, else_arm, span) = self.parse_match_parts();
        self.leave();
        match_value(subject, arms, else_arm, span)
    }
}

/// `else if ...` as the block `else { if ... }`, spanning exactly the nested
/// `if` so the formatter can print it back as `else if`.
fn else_if_block(inner: Expr) -> Block {
    let span = inner.span();
    Block {
        stmts: vec![Stmt::Expr { expr: inner, span }],
        span,
    }
}

fn match_value(subject: Expr, arms: Vec<MatchArm>, else_arm: Option<Block>, span: Span) -> Expr {
    Expr::Match {
        subject: Box::new(subject),
        arms: arms
            .into_iter()
            .map(|arm| MatchArm {
                body: value_block(arm.body),
                ..arm
            })
            .collect(),
        else_arm: else_arm.map(value_block),
        span,
    }
}

/// Make the last statement of a value block an expression when it is an `if`
/// or `match` statement. The rest of the block is left as written.
fn value_block(mut block: Block) -> Block {
    if let Some(last) = block.stmts.pop() {
        block.stmts.push(match last {
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                span,
            } => Stmt::Expr {
                expr: if_value(cond, then_branch, else_branch, span),
                span,
            },
            Stmt::Match {
                subject,
                arms,
                else_arm,
                span,
            } => Stmt::Expr {
                expr: match_value(subject, arms, else_arm, span),
                span,
            },
            other => other,
        });
    }
    block
}

fn if_value(cond: Expr, then_branch: Block, else_branch: Option<ElseBranch>, span: Span) -> Expr {
    let else_branch = else_branch.map(|branch| match branch {
        ElseBranch::Block(block) => value_block(block),
        ElseBranch::If(inner) => match *inner {
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                span,
            } => else_if_block(if_value(cond, then_branch, else_branch, span)),
            other => Block {
                span: other.span(),
                stmts: vec![other],
            },
        },
    });
    Expr::If {
        cond: Box::new(cond),
        then_branch: value_block(then_branch),
        else_branch,
        span,
    }
}
