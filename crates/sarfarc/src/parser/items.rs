//! Top-level items: `main`, functions, structs, and enums.

use super::Parser;
use crate::ast::*;
use crate::lexer::{Tk, TokenKind};
use crate::span::Span;

impl Parser<'_> {
    pub(super) fn parse_item(&mut self) -> Option<Item> {
        if self.at(Tk::Main) {
            let span = self.peek().span;
            self.bump();
            let body = self.parse_block();
            return Some(Item::Main(Main { span, body }));
        }
        if self.at(Tk::Struct) {
            return Some(Item::Struct(self.parse_struct()));
        }
        if self.at(Tk::Impl) {
            return Some(Item::Impl(self.parse_impl()));
        }
        if self.at(Tk::Import) {
            return self.parse_import().map(Item::Import);
        }
        if self.at(Tk::Enum) {
            return Some(Item::Enum(self.parse_enum()));
        }
        if self.at(Tk::Ident) {
            return Some(Item::Function(self.parse_function()));
        }
        self.error_here(
            "expected `main`, a function, a struct, an enum, or an `impl` block",
            Some("Top-level items are `main { ... }`, `name(params) -> type { ... }`, `struct Name { field: type }`, `enum Name { Variant }`, or `impl Name { ... }`.".into()),
        );
        self.sync_toplevel();
        None
    }

    /// `struct Name { field: type, ... }`. Fields are separated by commas;
    /// newlines around them are allowed. There is at least one field and no
    /// trailing comma.
    pub(super) fn parse_struct(&mut self) -> StructDecl {
        let start = self.peek().span.start;
        self.bump();
        let (name, name_span) = self.expect_ident();
        let type_params = self.parse_type_params();
        let mut fields = Vec::new();
        if !self.expect(Tk::LBrace, "`{`") {
            self.sync_toplevel();
            return StructDecl {
                name,
                name_span,
                type_params,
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
            type_params,
            fields,
            span: Span::new(start, self.prev_span.end),
        }
    }

    /// `enum Name { Variant(field: type, ...), Bare, ... }`. Variants are
    /// separated by commas; newlines around them are allowed. At least one
    /// variant, no trailing comma.
    pub(super) fn parse_enum(&mut self) -> EnumDecl {
        let start = self.peek().span.start;
        self.bump();
        let (name, name_span) = self.expect_ident();
        let type_params = self.parse_type_params();
        let mut variants = Vec::new();
        if !self.expect(Tk::LBrace, "`{`") {
            self.sync_toplevel();
            return EnumDecl {
                name,
                name_span,
                type_params,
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
            type_params,
            variants,
            span: Span::new(start, self.prev_span.end),
        }
    }

    /// After `(`: `field: type, ...)`. A variant written with `()` needs a field.
    pub(super) fn parse_variant_fields(&mut self) -> Vec<FieldDecl> {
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

    /// `import "path"` (v0.20). The path is a plain string: no interpolation.
    fn parse_import(&mut self) -> Option<ImportDecl> {
        let start = self.peek().span.start;
        self.bump();
        let tok = self.bump();
        let path = match &tok.kind {
            TokenKind::String(pieces) => match pieces.as_slice() {
                [crate::lexer::StringPiece::Text(text)] => Some(text.clone()),
                _ => None,
            },
            _ => None,
        };
        let Some(path) = path.filter(|p| !p.is_empty()) else {
            self.error(
                tok.span,
                "`import` needs a file path in quotes, such as `import \"geometry.sfr\"`",
                Some("Write the path as a plain string, relative to this file.".into()),
            );
            return None;
        };
        Some(ImportDecl {
            path,
            span: Span::new(start, self.prev_span.end),
        })
    }

    /// `impl Type { function ... }`: functions separated by newlines.
    fn parse_impl(&mut self) -> ImplBlock {
        let start = self.peek().span.start;
        self.bump();
        let (type_name, type_span) = self.expect_ident();
        let mut methods = Vec::new();
        if !self.expect(Tk::LBrace, "`{`") {
            self.sync_toplevel();
            return ImplBlock {
                type_name,
                type_span,
                methods,
                span: Span::new(start, self.prev_span.end),
            };
        }
        self.skip_nl();
        while !self.at(Tk::RBrace) && !self.at(Tk::Eof) {
            if !self.at(Tk::Ident) {
                self.error_here(
                    "expected a function inside `impl`",
                    Some("Write functions as `name(params) -> type { ... }`. A method's first parameter is `self: Type`, `self: &Type`, or `self: &mut Type`.".into()),
                );
                while !self.at(Tk::RBrace) && !self.at(Tk::Eof) {
                    self.bump();
                }
                break;
            }
            methods.push(self.parse_function());
            self.skip_nl();
        }
        self.expect(Tk::RBrace, "`}`");
        ImplBlock {
            type_name,
            type_span,
            methods,
            span: Span::new(start, self.prev_span.end),
        }
    }

    pub(super) fn parse_function(&mut self) -> Function {
        let start = self.peek().span.start;
        let (name, name_span) = self.expect_ident();
        let type_params = self.parse_type_params();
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
            type_params,
            params,
            ret,
            body,
            span,
        }
    }

    /// `[A, B]` after a function, struct, or enum name (v0.16), or nothing.
    fn parse_type_params(&mut self) -> Vec<(String, Span)> {
        let mut params = Vec::new();
        if !self.eat(Tk::LBracket) {
            return params;
        }
        loop {
            let (name, span) = self.expect_ident();
            if name.is_empty() {
                break;
            }
            params.push((name, span));
            if !self.eat(Tk::Comma) {
                break;
            }
        }
        self.expect(Tk::RBracket, "`]`");
        params
    }
}
