//! Recursive-descent parser for the SARFAR grammar.
//!
//! On a syntax error the parser records a diagnostic and keeps going so one
//! file can report more than one mistake. Later phases do not run when any
//! parse diagnostic was produced.

use crate::ast::*;
use crate::diagnostics::{Diagnostic, ErrorId, MAX_DIAGNOSTICS};
use crate::lexer::{Tk, Token, TokenKind, I64_MIN_MAGNITUDE};
use crate::span::{Pos, Span};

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
}

impl Parser<'_> {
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

    fn parse_item(&mut self) -> Option<Item> {
        if self.at(Tk::Main) {
            let span = self.peek().span;
            self.bump();
            let body = self.parse_block();
            return Some(Item::Main(Main { span, body }));
        }
        if self.at(Tk::Struct) {
            return Some(Item::Struct(self.parse_struct()));
        }
        if self.at(Tk::Enum) {
            return Some(Item::Enum(self.parse_enum()));
        }
        if self.at(Tk::Ident) {
            return Some(Item::Function(self.parse_function()));
        }
        self.error_here(
            "expected `main`, a function, a struct, or an enum declaration",
            Some("Top-level items are `main { ... }`, `name(params) -> type { ... }`, `struct Name { field: type }`, or `enum Name { Variant }`.".into()),
        );
        self.sync_toplevel();
        None
    }

    /// `struct Name { field: type, ... }`. Fields are separated by commas;
    /// newlines around them are allowed. There is at least one field and no
    /// trailing comma.
    fn parse_struct(&mut self) -> StructDecl {
        let start = self.peek().span.start;
        self.bump();
        let (name, name_span) = self.expect_ident();
        let mut fields = Vec::new();
        if !self.expect(Tk::LBrace, "`{`") {
            self.sync_toplevel();
            return StructDecl {
                name,
                name_span,
                fields,
                span: Span::new(start, self.prev_span.end),
            };
        }
        self.skip_nl();
        if self.at(Tk::RBrace) {
            self.error_here(
                "a struct needs at least one field",
                Some("Declare a field, for example `struct Point { x: int }`.".into()),
            );
        }
        while !self.at(Tk::RBrace) && !self.at(Tk::Eof) {
            let field_start = self.peek().span.start;
            let (fname, fname_span) = self.expect_ident();
            if fname.is_empty() {
                break;
            }
            if !self.eat(Tk::Colon) {
                self.error_here(
                    "expected `:` and a type after the field name",
                    Some("Write fields as `name: type`.".into()),
                );
                break;
            }
            let ty = self.parse_type();
            fields.push(FieldDecl {
                name: fname,
                name_span: fname_span,
                ty,
                span: Span::new(field_start, self.prev_span.end),
            });
            self.skip_nl();
            if !self.eat(Tk::Comma) {
                break;
            }
            self.skip_nl();
            if self.at(Tk::RBrace) {
                self.error_here(
                    "trailing commas are not allowed",
                    Some("Remove the comma after the last field.".into()),
                );
            }
        }
        self.skip_nl();
        if !self.eat(Tk::RBrace) {
            self.error_here(
                "expected `,` or `}` in a struct declaration",
                Some("Separate fields with commas and close the struct with `}`.".into()),
            );
            while !self.at(Tk::RBrace) && !self.at(Tk::Eof) {
                self.bump();
            }
            self.eat(Tk::RBrace);
        }
        StructDecl {
            name,
            name_span,
            fields,
            span: Span::new(start, self.prev_span.end),
        }
    }

    /// `enum Name { Variant(field: type, ...), Bare, ... }`. Variants are
    /// separated by commas; newlines around them are allowed. At least one
    /// variant, no trailing comma.
    fn parse_enum(&mut self) -> EnumDecl {
        let start = self.peek().span.start;
        self.bump();
        let (name, name_span) = self.expect_ident();
        let mut variants = Vec::new();
        if !self.expect(Tk::LBrace, "`{`") {
            self.sync_toplevel();
            return EnumDecl {
                name,
                name_span,
                variants,
                span: Span::new(start, self.prev_span.end),
            };
        }
        self.skip_nl();
        if self.at(Tk::RBrace) {
            self.error_here(
                "an enum needs at least one variant",
                Some("Declare a variant, for example `enum Answer { Yes, No }`.".into()),
            );
        }
        while !self.at(Tk::RBrace) && !self.at(Tk::Eof) {
            let variant_start = self.peek().span.start;
            let (vname, vname_span) = self.expect_ident();
            if vname.is_empty() {
                break;
            }
            let fields = if self.eat(Tk::LParen) {
                self.parse_variant_fields()
            } else {
                Vec::new()
            };
            variants.push(VariantDecl {
                name: vname,
                name_span: vname_span,
                fields,
                span: Span::new(variant_start, self.prev_span.end),
            });
            self.skip_nl();
            if !self.eat(Tk::Comma) {
                break;
            }
            self.skip_nl();
            if self.at(Tk::RBrace) {
                self.error_here(
                    "trailing commas are not allowed",
                    Some("Remove the comma after the last variant.".into()),
                );
            }
        }
        self.skip_nl();
        if !self.eat(Tk::RBrace) {
            self.error_here(
                "expected `,` or `}` in an enum declaration",
                Some("Separate variants with commas and close the enum with `}`.".into()),
            );
            while !self.at(Tk::RBrace) && !self.at(Tk::Eof) {
                self.bump();
            }
            self.eat(Tk::RBrace);
        }
        EnumDecl {
            name,
            name_span,
            variants,
            span: Span::new(start, self.prev_span.end),
        }
    }

    /// After `(`: `field: type, ...)`. A variant written with `()` needs a field.
    fn parse_variant_fields(&mut self) -> Vec<FieldDecl> {
        let mut fields = Vec::new();
        if self.at(Tk::RParen) {
            self.error_here(
                "a variant with parentheses needs at least one field",
                Some("Drop the `()` for a variant without fields.".into()),
            );
        }
        while !self.at(Tk::RParen) && !self.at(Tk::Eof) {
            let field_start = self.peek().span.start;
            let (fname, fname_span) = self.expect_ident();
            if fname.is_empty() || !self.eat(Tk::Colon) {
                if !fname.is_empty() {
                    self.error_here(
                        "expected `:` and a type after the field name",
                        Some("Write fields as `name: type`.".into()),
                    );
                }
                break;
            }
            let ty = self.parse_type();
            fields.push(FieldDecl {
                name: fname,
                name_span: fname_span,
                ty,
                span: Span::new(field_start, self.prev_span.end),
            });
            if !self.eat(Tk::Comma) {
                break;
            }
            if self.at(Tk::RParen) {
                self.error_here(
                    "trailing commas are not allowed",
                    Some("Remove the comma after the last field.".into()),
                );
            }
        }
        if !self.expect(Tk::RParen, "`)`") {
            while !self.at(Tk::RParen) && !self.at(Tk::Eof) && !self.at(Tk::Newline) {
                self.bump();
            }
            self.eat(Tk::RParen);
        }
        fields
    }

    fn parse_function(&mut self) -> Function {
        let start = self.peek().span.start;
        let (name, name_span) = self.expect_ident();
        self.expect(Tk::LParen, "`(`");
        let mut params = Vec::new();
        if !self.at(Tk::RParen) && !self.at(Tk::Eof) {
            loop {
                let param_start = self.peek().span.start;
                let (pname, pname_span) = self.expect_ident();
                if !self.eat(Tk::Colon) {
                    self.error_here(
                        "expected `:` and a type after the parameter name",
                        Some("Write parameters as `name: type`.".into()),
                    );
                }
                let ty = self.parse_type();
                let span = Span::new(param_start, self.prev_span.end);
                params.push(Param {
                    name: pname,
                    name_span: pname_span,
                    ty,
                    span,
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
        if !self.eat(Tk::Arrow) {
            self.error_here(
                "expected `->` and a return type",
                Some("Every function declares its return type: `-> int`.".into()),
            );
        }
        let ret = self.parse_type();
        let body = self.parse_block();
        let span = Span::new(start, self.prev_span.end);
        Function {
            name,
            name_span,
            params,
            ret,
            body,
            span,
        }
    }

    fn parse_block(&mut self) -> Block {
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

    fn parse_stmt(&mut self) -> Stmt {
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
        if self.at(Tk::Mut) || self.looks_like_let() {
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

    fn looks_like_let(&mut self) -> bool {
        if !self.at(Tk::Ident) {
            return false;
        }
        let mark = self.mark();
        self.bump();
        let yes = self.at(Tk::ColonEq) || self.at(Tk::Colon);
        self.reset(mark);
        yes
    }

    fn parse_let(&mut self) -> Stmt {
        let start = self.peek().span.start;
        let mutable = self.eat(Tk::Mut);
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

    fn finish_assign(&mut self, target: Expr, start: Pos) -> Stmt {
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

    fn parse_echo(&mut self) -> Stmt {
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

    fn parse_return(&mut self) -> Stmt {
        let start = self.peek().span.start;
        self.bump();
        let value = self.parse_expr();
        Stmt::Return {
            value,
            span: Span::new(start, self.prev_span.end),
        }
    }

    fn parse_if(&mut self) -> Stmt {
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

    fn parse_repeat(&mut self) -> Stmt {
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

    fn parse_for(&mut self) -> Stmt {
        let start = self.peek().span.start;
        self.bump();
        let (name, name_span) = self.expect_ident();
        if !self.eat(Tk::In) {
            self.error_here(
                "expected `in` in a `for` loop",
                Some("Write `for name in array { ... }`.".into()),
            );
        }
        let iter = self.parse_expr();
        let body = self.parse_block();
        Stmt::For {
            name,
            name_span,
            iter,
            body,
            span: Span::new(start, self.prev_span.end),
        }
    }

    /// `match subject { Variant(bindings) { ... } ... else { ... } }`. Arms
    /// are separated by newlines. `else`, if present, is checked to be last by
    /// the type checker, so a misplaced one gets a precise diagnostic.
    fn parse_match(&mut self) -> Stmt {
        let start = self.peek().span.start;
        self.bump();
        let subject = self.parse_expr();
        let mut arms = Vec::new();
        let mut else_arm: Option<Block> = None;
        let mut misplaced_else: Option<Span> = None;
        if !self.expect(Tk::LBrace, "`{`") {
            return Stmt::Match {
                subject,
                arms,
                else_arm,
                span: Span::new(start, self.prev_span.end),
            };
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
                let (variant, variant_span) = self.expect_ident();
                if !variant.is_empty() && else_arm.is_some() {
                    misplaced_else.get_or_insert(variant_span);
                }
                let bindings = if self.eat(Tk::LParen) {
                    self.parse_pattern_bindings()
                } else {
                    Vec::new()
                };
                let body = self.parse_block();
                arms.push(MatchArm {
                    variant,
                    variant_span,
                    bindings,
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
        Stmt::Match {
            subject,
            arms,
            else_arm,
            span: Span::new(start, self.prev_span.end),
        }
    }

    /// After `(` in a pattern: `field` or `field: name`, comma-separated.
    fn parse_pattern_bindings(&mut self) -> Vec<PatBinding> {
        let mut bindings = Vec::new();
        while !self.at(Tk::RParen) && !self.at(Tk::Eof) {
            let (field, field_span) = self.expect_ident();
            if field.is_empty() {
                break;
            }
            let (name, name_span) = if self.eat(Tk::Colon) {
                self.expect_ident()
            } else {
                (field.clone(), field_span)
            };
            bindings.push(PatBinding {
                field,
                field_span,
                name,
                name_span,
            });
            if !self.eat(Tk::Comma) {
                break;
            }
        }
        self.expect(Tk::RParen, "`)`");
        bindings
    }

    fn consume_else(&mut self) -> bool {
        let mark = self.mark();
        self.skip_nl();
        if self.eat(Tk::Else) {
            true
        } else {
            self.reset(mark);
            false
        }
    }

    fn parse_expr(&mut self) -> Expr {
        self.parse_or()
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
        while let Some(op) = self.eat_binop(ops) {
            let right = next(self);
            let span = left.span().merge(right.span());
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                span,
            };
        }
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
            let expr = self.parse_unary();
            return Expr::Unary {
                op: UnaryOp::Neg,
                span: Span::new(start, expr.span().end),
                expr: Box::new(expr),
            };
        }
        if self.at(Tk::Bang) {
            let start = self.peek().span.start;
            self.bump();
            let expr = self.parse_unary();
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
            let expr = self.parse_unary();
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
        loop {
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
            return Type::Named(name);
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
