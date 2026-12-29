//! Top-level items: `main`, functions, structs, enums, traits, `impl`
//! blocks, imports, and tests.

use super::Parser;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::lexer::{Tk, TokenKind};
use crate::span::Span;

impl Parser<'_> {
    pub(super) fn parse_item(&mut self) -> Option<Item> {
        // `pub` (v0.53) before a function, struct, enum, trait, or constant.
        // Anywhere else `pub` is an ordinary name, so a function named
        // `pub` (`pub(x: int) -> int`) keeps working.
        if self.pub_follows() {
            let pub_span = self.bump().span;
            let mut item = self.parse_item();
            match &mut item {
                Some(Item::Function(f)) => f.public = true,
                Some(Item::Struct(s)) => s.public = true,
                Some(Item::Enum(e)) => e.public = true,
                Some(Item::Trait(t)) => t.public = true,
                Some(Item::Const(c)) => c.public = true,
                // A re-export (v0.60): only of the names it lists.
                Some(Item::Import(import)) if import.names.is_some() => import.public = true,
                Some(Item::Import(import)) => {
                    let what = match &import.alias {
                        Some((alias, _)) => format!("the alias `{alias}`"),
                        None => "a whole file".to_string(),
                    };
                    self.error_id(
                        pub_span,
                        ErrorId::Reexport,
                        format!("`pub import` re-exports the names it lists, not {what}"),
                        Some(format!(
                            "List the items to re-export: `pub import \"{}\" (name, other)`. Their users then reach them through this file.",
                            import.path
                        )),
                    );
                }
                Some(_) => {
                    self.error(
                        pub_span,
                        "`pub` marks a function, struct, enum, trait, or constant",
                        Some("Remove `pub`. Imports, `impl` blocks, tests, and `main` are never reached through an import alias; an `impl`'s methods go wherever its type goes.".into()),
                    );
                }
                None => {}
            }
            return item;
        }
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
        if self.at(Tk::Trait) {
            return Some(Item::Trait(self.parse_trait()));
        }
        if self.at(Tk::Import) {
            return self.parse_import().map(Item::Import);
        }
        if self.at(Tk::Const) {
            return Some(Item::Const(self.parse_const()));
        }
        // `@entry` before a top-level function (v0.78).
        if self.at(Tk::At) && self.entry_follows() {
            return self.parse_entry();
        }
        // `@` starts an item only as `@allow(...)` (v0.52). Patterns, the
        // other place `@` appears, are never at the top level.
        if self.at(Tk::At) {
            let parsed = self.parse_allow();
            if parsed.is_none() {
                self.sync_toplevel();
            }
            return parsed.map(Item::Allow);
        }
        if self.at(Tk::Enum) {
            return Some(Item::Enum(self.parse_enum()));
        }
        if self.test_follows() {
            return self.parse_test().map(Item::Test);
        }
        if self.at(Tk::Ident) {
            return Some(Item::Function(self.parse_function()));
        }
        self.error_here(
            "expected `main`, a function, a struct, an enum, a `trait`, an `impl` block, a `test`, a `const`, or `@allow`",
            Some("Top-level items are `main { ... }`, `name(params) -> type { ... }`, `struct Name { field: type }`, `enum Name { Variant }`, `trait Name { method(self: &Self) -> type }`, `impl Name { ... }`, `test \"name\" { ... }`, `const NAME := value`, or `@allow(read: \"dir/\")`.".into()),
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
                invariants: Vec::new(),
                span: Span::new(start, self.prev_span.end),
                public: false,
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
            self.reject_member_pub(
                "a struct's fields go wherever the struct goes; write `pub struct`",
            );
            // `invariant cond` (v0.74) ends the fields.
            if self.contract_word(self.pos) == Some(ContractKind::Invariant) {
                break;
            }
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
            // `field: type := value` (v0.41).
            let default = self.eat(Tk::ColonEq).then(|| self.parse_expr());
            fields.push(FieldDecl {
                name: fname,
                name_span: fname_span,
                ty,
                default,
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
            if self.contract_word(self.pos) == Some(ContractKind::Invariant) {
                self.error_here(
                    "trailing commas are not allowed",
                    Some("Remove the comma after the last field: the `invariant` clauses follow the fields, one per line.".into()),
                );
            }
        }
        self.skip_nl();
        // `invariant cond` (v0.74), one per line, after the fields.
        let mut invariants = Vec::new();
        while self.contract_word(self.pos) == Some(ContractKind::Invariant) {
            invariants.push(self.parse_contract(ContractKind::Invariant));
            if !self.at(Tk::RBrace) && !self.at(Tk::Newline) && !self.at(Tk::Eof) {
                break;
            }
            self.skip_nl();
        }
        if !self.eat(Tk::RBrace) {
            let (message, fix) = if invariants.is_empty() {
                (
                    "expected `,` or `}` in a struct declaration",
                    "Separate fields with commas and close the struct with `}`.",
                )
            } else {
                (
                    "expected `invariant` or `}` after a struct's invariants",
                    "Write the fields first, then each `invariant <condition>` on its own line, then `}`.",
                )
            };
            self.error_here(message, Some(fix.into()));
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
            invariants,
            span: Span::new(start, self.prev_span.end),
            public: false,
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
                public: false,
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
            public: false,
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
            if self.at(Tk::ColonEq) {
                self.error_here(
                    "a variant's fields have no default values",
                    Some("Only struct fields take a default, `field: type := value`. Write the value where the variant is built.".into()),
                );
                self.bump();
                let _ = self.parse_expr();
            }
            fields.push(FieldDecl {
                name: fname,
                name_span: fname_span,
                ty,
                default: None,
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

    /// `const NAME := expr` or `const NAME: type := expr` (v0.36).
    fn parse_const(&mut self) -> ConstDecl {
        let start = self.peek().span.start;
        self.bump();
        let (name, name_span) = self.expect_ident();
        let ty = self.eat(Tk::Colon).then(|| self.parse_type());
        let init = if self.eat(Tk::ColonEq) {
            if self.at_expr_boundary() {
                self.error_here(
                    "expected the constant's value after `:=`",
                    Some("Write `const NAME := value`.".into()),
                );
                Expr::Error {
                    span: self.peek().span,
                }
            } else {
                self.parse_expr()
            }
        } else {
            // One error, then read `const X = 1` as if `:=` had been written.
            self.error_here(
                "expected `:=` in a constant",
                Some("Write `const NAME := value`.".into()),
            );
            if self.eat(Tk::Eq) && !self.at_expr_boundary() {
                self.parse_expr()
            } else {
                self.sync_toplevel();
                Expr::Error {
                    span: self.prev_span,
                }
            }
        };
        ConstDecl {
            name,
            name_span,
            ty,
            init,
            span: Span::new(start, self.prev_span.end),
            public: false,
        }
    }

    /// `import "path"` (v0.20), or `import "path" as name` (v0.53). The
    /// path is a plain string: no interpolation. `as` is only special here.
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
        let mut alias = None;
        if matches!(&self.peek().kind, TokenKind::Ident(word) if word == "as") {
            self.bump();
            let (name, span) = self.expect_ident();
            if name.is_empty() {
                return None;
            }
            alias = Some((name, span));
        }
        // `(area, Circle as Disc)` (v0.60): newlines are spaces inside.
        let mut names = None;
        if self.at(Tk::LParen) {
            names = Some(self.parse_import_names()?);
        }
        Some(ImportDecl {
            path,
            span: Span::new(start, self.prev_span.end),
            alias,
            names,
            public: false,
        })
    }

    /// The list of an import (v0.60), from `(` through `)`: names, each
    /// with an optional `as other`, separated by commas, at least one.
    fn parse_import_names(&mut self) -> Option<Vec<ImportName>> {
        self.bump();
        let mut names = Vec::new();
        loop {
            if self.at(Tk::RParen) && !names.is_empty() {
                break;
            }
            if !matches!(self.peek().kind, TokenKind::Ident(_)) {
                self.error_here(
                    "expected the name of an item to import, such as `import \"shapes.sfr\" (area, Circle)`",
                    Some("List one or more `pub` items of the file, separated by commas; `name as other` imports one under another name.".into()),
                );
                return None;
            }
            let (name, span) = self.expect_ident();
            let mut rename = None;
            if matches!(&self.peek().kind, TokenKind::Ident(word) if word == "as") {
                self.bump();
                let (other, other_span) = self.expect_ident();
                if other.is_empty() {
                    return None;
                }
                rename = Some((other, other_span));
            }
            names.push(ImportName { name, span, rename });
            if !self.eat(Tk::Comma) {
                break;
            }
        }
        if !self.expect(Tk::RParen, "`)`") {
            return None;
        }
        Some(names)
    }

    /// `@` followed by the word `entry` (v0.78).
    pub(super) fn entry_follows(&self) -> bool {
        matches!(&self.peek_at(1).kind, TokenKind::Ident(name) if name == "entry")
    }

    /// `@entry`, then on the next line a top-level function, `pub` or
    /// not (v0.78): a function a host may call with JSON
    /// arguments. The mark on anything else is `SFR-E0120`; `entry` is an
    /// ordinary name everywhere else.
    fn parse_entry(&mut self) -> Option<Item> {
        let start = self.bump().span;
        let word = self.bump().span;
        let mark = start.merge(word);
        self.skip_nl();
        let item = self.parse_item();
        match item {
            Some(Item::Function(mut func)) => {
                if func.entry.is_some() {
                    self.error_id(
                        mark,
                        ErrorId::EntryMark,
                        format!("`{}` is marked `@entry` twice", func.name),
                        Some("Write `@entry` once, on the line before the function.".into()),
                    );
                }
                func.entry = Some(mark);
                Some(Item::Function(func))
            }
            // `@allow` declares something for the whole file; it is
            // written before the mark, not between it and its function.
            Some(Item::Allow(decl)) => {
                self.error_id(
                    mark,
                    ErrorId::EntryMark,
                    "`@entry` marks the function after it, and `@allow(...)` stands between them",
                    Some(format!("Write `{}` first, on a line of its own, and `@entry` on the line just before the function.", decl.text())),
                );
                Some(Item::Allow(decl))
            }
            Some(other) => {
                let what = match &other {
                    Item::Main(_) => "`main`",
                    Item::Struct(_) => "a struct",
                    Item::Enum(_) => "an enum",
                    Item::Impl(_) => "an `impl` block",
                    Item::Trait(_) => "a trait",
                    Item::Import(_) => "an `import`",
                    Item::Test(_) => "a test",
                    Item::Const(_) => "a constant",
                    Item::Allow(_) => "`@allow`",
                    Item::Function(_) => "a function",
                };
                self.error_id(
                    mark,
                    ErrorId::EntryMark,
                    format!("`@entry` marks a top-level function, not {what}"),
                    Some("Remove `@entry` here. A host calls a top-level function with JSON arguments: write `@entry` on its own line just before one, such as `vat(net: money[EUR], rate: decimal) -> money[EUR] { ... }`.".into()),
                );
                Some(other)
            }
            None => None,
        }
    }

    /// `@allow(read)` or `@allow(write: "dir/")` (v0.52), or `@allow(env)`
    /// and `@allow(env: "NAME")` (v0.67), or `@allow(db_read: "NAME")` and
    /// `@allow(db_write: "NAME")` (v0.86). `allow`, `read`, `write`, and
    /// `env` are ordinary names everywhere else. One capability per
    /// declaration; the directory or name is a plain string, checked later.
    fn parse_allow(&mut self) -> Option<AllowDecl> {
        let start = self.bump().span.start;
        let word = self.peek().clone();
        if !matches!(&word.kind, TokenKind::Ident(name) if name == "allow") {
            self.error(
                word.span,
                "expected `allow` or `entry` after `@`: the only marks are `@allow(...)` and `@entry`",
                Some("Mark a function a host may call with `@entry` on the line before it. Declare file access with `@allow(read)`, `@allow(read: \"data/\")`, `@allow(write)`, or `@allow(write: \"out/\")`, and environment variables with `@allow(env)` or `@allow(env: \"HOME\")`.".into()),
            );
            return None;
        }
        self.bump();
        if !self.expect(Tk::LParen, "`(`") {
            return None;
        }
        let capability = self.peek().clone();
        let kind = match &capability.kind {
            TokenKind::Ident(name) => AllowKind::from_name(name),
            _ => None,
        };
        let Some(kind) = kind else {
            self.error(
                capability.span,
                format!(
                    "`@allow` takes `read`, `write`, `env`, `db_read`, `db_write`, `args`, `stdin`, or `reveal`, found {}",
                    capability.kind.describe()
                ),
                Some("SARFAR programs can be allowed to read and write files and to read environment variables: `@allow(read)` for `read_file`, `@allow(write)` for `write_file`, `@allow(env)` for `env`; to use a database, `@allow(db_read: \"shop\")` or `@allow(db_write: \"shop\")`; `@allow(args)` for `args()` and `@allow(stdin)` for `read_line()`, which only `--strict` requires; and a file that takes a secret value out declares `@allow(reveal)` for `reveal`.".into()),
            );
            return None;
        };
        self.bump();
        let mut dir = None;
        // v0.76: `@allow(reveal)` marks the file; it names nothing.
        if kind == AllowKind::Reveal && self.at(Tk::Colon) {
            self.error_here(
                "`@allow(reveal)` takes nothing after `reveal`",
                Some(
                    "Write `@allow(reveal)`: it says that code in this file may call `reveal`."
                        .into(),
                ),
            );
            return None;
        }
        if self.eat(Tk::Colon) {
            let tok = self.bump();
            let text = match &tok.kind {
                TokenKind::String(pieces) => match pieces.as_slice() {
                    [crate::lexer::StringPiece::Text(text)] => Some(text.clone()),
                    [] => Some(String::new()),
                    _ => None,
                },
                _ => None,
            };
            let Some(text) = text else {
                if kind.is_database() {
                    let kind = kind.name();
                    self.error(
                        tok.span,
                        format!("the database of `@allow` is a plain string, such as `@allow({kind}: \"shop\")`"),
                        Some("Write the name in quotes, without `{...}` interpolation: the one the program calls the database by.".into()),
                    );
                    return None;
                }
                self.error(
                    tok.span,
                    "the directory of `@allow` is a plain string, such as `@allow(read: \"data/\")`",
                    Some("Write the directory in quotes, without `{...}` interpolation, relative to the directory of the file you run.".into()),
                );
                return None;
            };
            dir = Some((text, tok.span));
        }
        if self.at(Tk::Comma) {
            self.error_here(
                "`@allow` declares one capability",
                Some("Write one declaration per line: `@allow(read)` and `@allow(write)`.".into()),
            );
            return None;
        }
        if !self.expect(Tk::RParen, "`)`") {
            return None;
        }
        Some(AllowDecl {
            kind,
            kind_span: capability.span,
            dir,
            span: Span::new(start, self.prev_span.end),
        })
    }

    /// `pub` followed by something other than `(` or `[`: the start of a
    /// public item (v0.53), not a function named `pub`.
    fn pub_follows(&self) -> bool {
        matches!(&self.peek().kind, TokenKind::Ident(name) if name == "pub")
            && !matches!(
                self.tokens.get(self.pos + 1).map(|t| t.kind.class()),
                Some(Tk::LParen | Tk::LBracket | Tk::Newline | Tk::Eof)
            )
    }

    /// `pub` before a field or a method (v0.53): one error, then go on
    /// as if it were not there.
    /// `@entry` before a method (v0.78): only a top-level
    /// function can be called by a host, so what is called is found by
    /// its name alone, never through a type or a trait.
    fn reject_member_entry(&mut self) {
        if !(self.at(Tk::At) && self.entry_follows()) {
            return;
        }
        let mark = self.bump().span.merge(self.bump().span);
        self.skip_nl();
        self.error_id(
            mark,
            ErrorId::EntryMark,
            "`@entry` marks a top-level function, not a method",
            Some("Remove `@entry` here, and write it on its own line before a top-level function that calls the method, `name(value: Type, ...) -> ... { return value.method(...) }`. A host calls an entry by its name alone, never through a type or a trait.".into()),
        );
    }

    fn reject_member_pub(&mut self, why: &str) {
        let is_pub = matches!(&self.peek().kind, TokenKind::Ident(name) if name == "pub")
            && matches!(
                self.tokens.get(self.pos + 1).map(|t| t.kind.class()),
                Some(Tk::Ident)
            );
        if is_pub {
            let span = self.bump().span;
            self.error(
                span,
                format!("`pub` cannot go here: {why}"),
                Some("Remove `pub` here. Only top-level functions, structs, enums, traits, and constants are marked `pub`.".into()),
            );
        }
    }

    /// `test` followed by a string (v0.24). Anywhere else `test` is an
    /// ordinary name, so programs that use it as one keep working.
    fn test_follows(&self) -> bool {
        matches!(&self.peek().kind, TokenKind::Ident(name) if name == "test")
            && matches!(
                self.tokens.get(self.pos + 1).map(|t| &t.kind),
                Some(TokenKind::String(_))
            )
    }

    /// `test "name" { ... }` (v0.24). The name is a plain, non-empty string.
    fn parse_test(&mut self) -> Option<TestDecl> {
        let start = self.peek().span.start;
        self.bump();
        let tok = self.bump();
        let name = match &tok.kind {
            TokenKind::String(pieces) => match pieces.as_slice() {
                [crate::lexer::StringPiece::Text(text)] => Some(text.clone()),
                _ => None,
            },
            _ => None,
        };
        let span = Span::new(start, self.prev_span.end);
        let body = self.parse_block();
        let Some(name) = name.filter(|n| !n.is_empty()) else {
            self.error(
                tok.span,
                "a test is named by a plain, non-empty string, such as `test \"adds numbers\" { ... }`",
                Some("Write the name without `{...}` interpolation.".into()),
            );
            return None;
        };
        Some(TestDecl {
            name,
            name_span: tok.span,
            body,
            span,
        })
    }

    /// `impl Type { function ... }` or `impl Trait for Type { function ... }`:
    /// functions separated by newlines.
    fn parse_impl(&mut self) -> ImplBlock {
        let start = self.peek().span.start;
        self.bump();
        let (mut type_name, mut type_span) = self.expect_impl_type();
        let mut trait_name = None;
        if self.eat(Tk::For) {
            trait_name = Some((type_name, type_span));
            (type_name, type_span) = self.expect_impl_type();
        }
        let mut methods = Vec::new();
        if !self.expect(Tk::LBrace, "`{`") {
            self.sync_toplevel();
            return ImplBlock {
                trait_name,
                type_name,
                type_span,
                methods,
                span: Span::new(start, self.prev_span.end),
            };
        }
        self.skip_nl();
        while !self.at(Tk::RBrace) && !self.at(Tk::Eof) {
            self.reject_member_entry();
            self.reject_member_pub("an `impl`'s methods go wherever its type goes");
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
            trait_name,
            type_name,
            type_span,
            methods,
            span: Span::new(start, self.prev_span.end),
        }
    }

    /// The type an `impl` is for: a struct or enum name, `alias.Name`
    /// through an import alias (v0.53), or a built-in type `int`, `float`,
    /// `string`, or `bool` (v0.29). Also the trait of `impl Trait for`.
    fn expect_impl_type(&mut self) -> (String, Span) {
        let name = match self.peek().kind {
            TokenKind::TyInt => "int",
            TokenKind::TyFloat => "float",
            TokenKind::TyString => "string",
            TokenKind::TyBool => "bool",
            _ => return self.expect_path(),
        };
        let span = self.bump().span;
        (name.to_string(), span)
    }

    /// A name, or `alias.Name` (v0.53) as one dotted name spanning both.
    pub(super) fn expect_path(&mut self) -> (String, Span) {
        let (name, span) = self.expect_ident();
        if name.is_empty() || !self.at(Tk::Dot) {
            return (name, span);
        }
        let follows = matches!(
            self.tokens.get(self.pos + 1).map(|t| t.kind.class()),
            Some(Tk::Ident)
        );
        if !follows {
            return (name, span);
        }
        self.bump();
        let (member, member_span) = self.expect_ident();
        (format!("{name}.{member}"), span.merge(member_span))
    }

    pub(super) fn parse_function(&mut self) -> Function {
        let start = self.peek().span.start;
        let (name, name_span) = self.expect_ident();
        let (type_params, bounds) = self.parse_bounded_type_params();
        let params = self.parse_params();
        let ret = self.parse_return_type(false);
        let contracts = self.parse_contracts(false);
        let body = self.parse_block();
        let span = Span::new(start, self.prev_span.end);
        Function {
            name,
            name_span,
            type_params,
            bounds,
            params,
            ret,
            contracts,
            body,
            span,
            public: false,
            entry: None,
        }
    }

    /// `trait Name { method(self: &Self, ...) -> type ... }`: signatures
    /// separated by newlines, with no bodies.
    fn parse_trait(&mut self) -> TraitDecl {
        let start = self.peek().span.start;
        self.bump();
        let (name, name_span) = self.expect_ident();
        let mut methods = Vec::new();
        if !self.expect(Tk::LBrace, "`{`") {
            self.sync_toplevel();
            return TraitDecl {
                name,
                name_span,
                methods,
                span: Span::new(start, self.prev_span.end),
                public: false,
            };
        }
        self.skip_nl();
        while !self.at(Tk::RBrace) && !self.at(Tk::Eof) {
            self.reject_member_pub(
                "a trait's methods go wherever the trait goes; write `pub trait`",
            );
            if !self.at(Tk::Ident) {
                self.error_here(
                    "expected a method signature inside `trait`",
                    Some("Write signatures as `name(self: &Self, ...) -> type`, one per line, with no body.".into()),
                );
                while !self.at(Tk::RBrace) && !self.at(Tk::Eof) {
                    self.bump();
                }
                break;
            }
            methods.push(self.parse_trait_method());
            self.skip_nl();
        }
        self.expect(Tk::RBrace, "`}`");
        TraitDecl {
            name,
            name_span,
            methods,
            span: Span::new(start, self.prev_span.end),
            public: false,
        }
    }

    fn parse_trait_method(&mut self) -> TraitMethod {
        let start = self.peek().span.start;
        let (name, name_span) = self.expect_ident();
        if self.at(Tk::LBracket) {
            self.error_here(
                "a trait method cannot have type parameters",
                Some("Declare the type parameters on the function that uses the trait, for example `show[T: Trait](x: &T)`.".into()),
            );
            while !self.at(Tk::LParen) && !self.at(Tk::Newline) && !self.at(Tk::Eof) {
                self.bump();
            }
        }
        let params = self.parse_params();
        let ret = self.parse_return_type(true);
        let contracts = self.parse_contracts(true);
        // A body makes it a default method (v0.29).
        let body = self.at(Tk::LBrace).then(|| self.parse_block());
        TraitMethod {
            name,
            name_span,
            params,
            ret,
            contracts,
            body,
            span: Span::new(start, self.prev_span.end),
        }
    }

    /// The contract word at token `at` (v0.74): `requires`, `ensures`, or
    /// `invariant`. They are names everywhere else, so only the places a
    /// clause may stand ask.
    fn contract_word(&self, at: usize) -> Option<ContractKind> {
        let TokenKind::Ident(name) = &self.tokens.get(at)?.kind else {
            return None;
        };
        let kind = match name.as_str() {
            "requires" => ContractKind::Requires,
            "ensures" => ContractKind::Ensures,
            "invariant" => ContractKind::Invariant,
            _ => return None,
        };
        // `invariant: bool` is a field of that name.
        let next = self.tokens.get(at + 1).map(|t| t.kind.class());
        if kind == ContractKind::Invariant && next == Some(Tk::Colon) {
            return None;
        }
        Some(kind)
    }

    /// Whether a contract clause (v0.74) follows, on this line or a later
    /// one: a function without `-> type` (v0.72) may have clauses too.
    fn clause_follows(&self) -> bool {
        let mut at = self.pos;
        while self.tokens.get(at).map(|t| t.kind.class()) == Some(Tk::Newline) {
            at += 1;
        }
        self.contract_word(at).is_some()
    }

    /// Whether the name at token `at` starts a method signature,
    /// `requires(self: &Self) -> bool` or `ensures() -> int`, not a clause:
    /// no expression starts with `(name:` or `()`.
    fn signature_follows(&self, at: usize) -> bool {
        let class = |i: usize| self.tokens.get(i).map(|t| t.kind.class());
        class(at + 1) == Some(Tk::LParen)
            && (class(at + 2) == Some(Tk::RParen)
                || (class(at + 2) == Some(Tk::Ident) && class(at + 3) == Some(Tk::Colon)))
    }

    /// `requires cond` and `ensures cond` (v0.74) between a return type and
    /// a body, any number, each on its own line or after the one before.
    /// In a trait, where a method may have no body, a name followed by a
    /// parameter list is the next method instead.
    fn parse_contracts(&mut self, in_trait: bool) -> Vec<Contract> {
        let mut contracts = Vec::new();
        loop {
            let mut at = self.pos;
            while self.tokens.get(at).map(|t| t.kind.class()) == Some(Tk::Newline) {
                at += 1;
            }
            let Some(kind) = self.contract_word(at) else {
                break;
            };
            if in_trait && self.signature_follows(at) {
                break;
            }
            self.skip_nl();
            if kind == ContractKind::Invariant {
                let span = self.peek().span;
                self.error(
                    span,
                    "`invariant` belongs to a struct, not to a function",
                    Some("Write `requires <condition>` for what must hold when the function is called, or `ensures <condition>` for what must hold for `result`, the value it returns.".into()),
                );
            }
            contracts.push(self.parse_contract(kind));
        }
        // The body's `{` may follow on the next line.
        if !contracts.is_empty() {
            let mut at = self.pos;
            while self.tokens.get(at).map(|t| t.kind.class()) == Some(Tk::Newline) {
                at += 1;
            }
            if self.tokens.get(at).map(|t| t.kind.class()) == Some(Tk::LBrace) {
                self.skip_nl();
            }
        }
        contracts
    }

    /// One clause, at its word.
    fn parse_contract(&mut self, kind: ContractKind) -> Contract {
        let word_span = self.bump().span;
        if self.at(Tk::Newline) || self.at(Tk::LBrace) || self.at(Tk::RBrace) || self.at(Tk::Eof) {
            self.error_here(
                format!("expected a condition after `{}`", kind.word()),
                Some(format!(
                    "Write a `bool` expression on the same line, for example `{} {}`.",
                    kind.word(),
                    match kind {
                        ContractKind::Requires => "amount > 0",
                        ContractKind::Ensures => "result >= 0",
                        ContractKind::Invariant => "debit == credit",
                    }
                )),
            );
            return Contract {
                kind,
                word_span,
                cond: Expr::Error { span: word_span },
                source: String::new(),
                span: word_span,
                inherited: None,
            };
        }
        let cond = self.parse_expr();
        Contract {
            kind,
            word_span,
            span: word_span.merge(cond.span()),
            // On one line, also for an `if` or `match` of several: a
            // string cannot hold a line break, so only layout is joined.
            source: crate::pretty::expr_text(&cond)
                .lines()
                .map(str::trim_start)
                .collect::<Vec<_>>()
                .join(" "),
            cond,
            inherited: None,
        }
    }

    /// `(name: type, ...)`.
    pub(super) fn parse_params(&mut self) -> Vec<Param> {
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
        params
    }

    /// `-> type`, or nothing at all for a function that returns nothing
    /// (v0.72): then the body's `{` follows the parameters, or for a
    /// trait's method without a body (`signature`) the end of its line.
    pub(super) fn parse_return_type(&mut self, signature: bool) -> Type {
        if self.eat(Tk::Arrow) {
            return self.parse_type();
        }
        let ends = signature && (self.at(Tk::Newline) || self.at(Tk::RBrace) || self.at(Tk::Eof));
        if self.at(Tk::LBrace) || ends || self.clause_follows() {
            return Type::nothing();
        }
        self.error_here(
            "expected `->` and a return type, or `{`",
            Some("Write the type the function returns after `->`, as in `name(n: int) -> int { ... }`. A function that returns nothing has no `->`: `name(n: int) { ... }`.".into()),
        );
        self.parse_type()
    }

    /// `[A, B]` after a struct or enum name (v0.16), or nothing.
    fn parse_type_params(&mut self) -> Vec<(String, Span)> {
        self.parse_type_param_list(false).0
    }

    /// `[A: Trait + Other, B]` after a function name (v0.23), or nothing.
    fn parse_bounded_type_params(&mut self) -> (Vec<(String, Span)>, Vec<Bound>) {
        self.parse_type_param_list(true)
    }

    fn parse_type_param_list(&mut self, bounds_allowed: bool) -> (Vec<(String, Span)>, Vec<Bound>) {
        let mut params = Vec::new();
        let mut bounds = Vec::new();
        if !self.eat(Tk::LBracket) {
            return (params, bounds);
        }
        loop {
            let (name, span) = self.expect_ident();
            if name.is_empty() {
                break;
            }
            if bounds_allowed && self.eat(Tk::Colon) {
                loop {
                    let (trait_name, trait_span) = self.expect_path();
                    if trait_name.is_empty() {
                        break;
                    }
                    bounds.push(Bound {
                        param: name.clone(),
                        trait_name,
                        span: trait_span,
                    });
                    if !self.eat(Tk::Plus) {
                        break;
                    }
                }
            }
            params.push((name, span));
            if !self.eat(Tk::Comma) {
                break;
            }
        }
        self.expect(Tk::RBracket, "`]`");
        (params, bounds)
    }
}
