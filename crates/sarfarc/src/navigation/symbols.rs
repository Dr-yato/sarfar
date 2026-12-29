//! The symbols of a file and of a workspace (v0.57), for the outline and
//! the workspace search of `sarfar lsp` and the `sarfar_symbols` tool of
//! `sarfar mcp`.
//!
//! **A file's symbols** are its top-level items: functions, structs,
//! enums, traits, `impl` blocks, constants, `main`, and tests, with their
//! members: fields, variants, and methods. Each has its name, its kind, its
//! signature (the head of its declaration as SARFAR writes it, such as
//! `area(s: &Shape) -> float`, `pub struct Point`, `x: int`, or
//! `Circle(r: float)`), the span of the whole declaration, and the span of
//! its name. An import with an alias, `import "geo/shapes.sfr" as shapes`,
//! is a symbol named by its alias (v0.53). Reading the one file is enough
//! for all of that, so a file whose imports fail still has its symbols.
//!
//! When the program loads ([`file_symbols_open`], [`file_symbols_with`]),
//! a constant without a written type gets the type the checker gave it, and
//! an alias lists the `pub` items it reaches, by the names the file writes
//! for them (`shapes.area`), each with its own file and spans.
//!
//! **A workspace's symbols** ([`workspace_symbols`]) are those of every
//! file the editor has open, every file those import, and every `.sfr` file
//! under the workspace's roots, found as `sarfar test <dir>` finds them:
//! hidden names are left out and links to directories are not followed.
//! A file under a root that resolves outside it (a link out of the
//! workspace) is left out, and so is a file that cannot be read or does not
//! parse. Files are read again for every search.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::{function_signature, item_name, signature, Analysis, SymbolKind};
use crate::ast::*;
use crate::docs::{Doc, Docs};
use crate::lexer::lex;
use crate::parser::parse;
use crate::run_options::Imports;
use crate::sources::{self, resolve};
use crate::span::Span;

/// A declaration and the declarations inside it (v0.57).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileSymbol {
    /// Its name: `area`, `x`, `impl Area for Point`, `test "adds"`, or,
    /// for an item an import alias reaches, `shapes.area`.
    pub name: String,
    pub kind: SymbolKind,
    /// The head of its declaration as SARFAR writes it, without a body:
    /// `pub area(s: &Shape) -> float`, `struct Pair[A, B]`, `x: int`,
    /// `Circle(r: float)`, `const LIMIT: int`, `impl Area for Point`,
    /// `main`, `test "adds"`, `import "geo/shapes.sfr" as shapes`.
    pub signature: String,
    /// The file that declares it: the file asked about, or, for an item an
    /// alias reaches, the file the alias names.
    pub file: String,
    /// The whole declaration.
    pub span: Span,
    /// Its name, or what stands for it (`main`, a test's string, an
    /// `impl`'s type).
    pub name_span: Span,
    /// The clauses of its contract (v0.74), as the formatter writes them:
    /// `requires n > 0`, `ensures sum(result) == total`, or, for a struct,
    /// `invariant debit >= 0`. Its own only: a method of an `impl` does
    /// not list what it inherits from its trait, whose method does. Left
    /// out of the JSON when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contracts: Vec<String>,
    /// Its doc comment (v0.94), the author's words, as
    /// [`crate::docs::Doc::told`] gives them. Left out of the JSON without
    /// one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_note: Option<String>,
    pub children: Vec<FileSymbol>,
}

/// A symbol found by [`workspace_symbols`]: a [`FileSymbol`] without its
/// children, with the name of the symbol it is declared in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkspaceSymbol {
    pub name: String,
    pub kind: SymbolKind,
    pub signature: String,
    /// The struct of a field, the enum of a variant, the trait of a trait
    /// method, or the type of an `impl`'s function.
    pub container: Option<String>,
    pub file: String,
    pub span: Span,
    pub name_span: Span,
}

/// The most symbols [`workspace_symbols`] returns, best matches first.
pub const MAX_WORKSPACE_SYMBOLS: usize = 1000;

/// The symbols of the file at `path`, read from `source` alone. `None` when
/// it does not parse; a file that parses but does not check, such as one
/// with an open range as a value (`SFR-E0082`), still has them (v0.64).
pub fn file_symbols(path: &str, source: &str) -> Option<Vec<FileSymbol>> {
    crate::on_compiler_stack(|| parsed(path, source))
}

/// [`file_symbols`], and when the program loads, with the files the editor
/// has open read from their text (v0.47): constants with the type the
/// checker gave them, and the `pub` items each import alias reaches.
pub fn file_symbols_open(
    path: &str,
    source: &str,
    open: &[(String, String)],
) -> Option<Vec<FileSymbol>> {
    file_symbols_with(path, source, open, &Imports::FileDir)
}

/// [`file_symbols_open`] with imports read as `imports` says, for
/// `sarfar mcp`.
pub fn file_symbols_with(
    path: &str,
    source: &str,
    open: &[(String, String)],
    imports: &Imports,
) -> Option<Vec<FileSymbol>> {
    crate::on_compiler_stack(|| {
        let mut symbols = parsed(path, source)?;
        let buffers = sources::Buffers::new(open);
        if let Some((cx, _)) = Analysis::load_in(path, source, imports, &|p| buffers.text(p)) {
            cx.complete(&mut symbols);
        }
        Some(symbols)
    })
}

/// For hover (v0.60): at a name in an import list of the file at `path`,
/// the span of that name and the head of the item it imports, as the
/// symbols write it (`pub area(s: &shapes.Shape) -> float`). `None`
/// anywhere else, or when the program does not load. `open` is as for
/// [`file_symbols_open`].
pub fn import_hover_at(
    path: &str,
    source: &str,
    line: u32,
    column: u32,
    open: &[(String, String)],
) -> Option<(Span, String)> {
    crate::on_compiler_stack(|| {
        let word = super::word_at(source, line, column)?;
        let cx = Analysis::open(path, source, open)?;
        let ns = cx.map.namespaces();
        ns.imports_at(word.start)
            .iter()
            .find(|list| super::contains(list.span, word.start))?;
        let Some(crate::namespaces::Mark::Item(internal)) = ns.mark_at(word.start) else {
            return None;
        };
        let item = cx
            .program
            .items
            .iter()
            .find(|item| item_name(item).is_some_and(|(n, _)| n == internal))?;
        let place = |span: Span| (String::new(), span, None);
        let mut symbol = symbol_of(item, &place)?;
        if let Item::Const(c) = item {
            cx.type_constant(&mut symbol, c);
        }
        let end = word.start.column + word.text.chars().count() as u32;
        // Written with the names this file uses (v0.64).
        Some((
            Span::new(word.start, crate::span::Pos::new(word.start.line, end)),
            ns.listed_names(0, &symbol.signature),
        ))
    })
}

/// The symbols of the workspace whose name matches `query`, best first:
/// those of each open file (`open`, as (path, text)), of the files they
/// import, and of every `.sfr` file under `roots`. A symbol matches when
/// its name equals `query`, starts with it, or contains it, ignoring case;
/// when its name with its container's, `Point.x`, contains it; or when the
/// letters of `query` appear in its name in order (`shp` matches `Shape`).
/// An empty query matches every symbol. An `impl` block is not listed, but
/// its functions are, in its type. At most [`MAX_WORKSPACE_SYMBOLS`].
pub fn workspace_symbols(
    query: &str,
    roots: &[PathBuf],
    open: &[(String, String)],
) -> Vec<WorkspaceSymbol> {
    crate::on_compiler_stack(|| {
        let query = query.trim().to_lowercase();
        let mut found: Vec<(u8, WorkspaceSymbol)> = Vec::new();
        for (file, text) in workspace_files(roots, open) {
            let Some(symbols) = parsed(&file, &text) else {
                continue;
            };
            for (symbol, container) in flatten(&symbols) {
                let qualified = match &container {
                    Some(container) => format!("{container}.{}", symbol.name),
                    None => symbol.name.clone(),
                };
                if let Some(rank) = rank(&query, &symbol.name, &qualified) {
                    found.push((
                        rank,
                        WorkspaceSymbol {
                            name: symbol.name.clone(),
                            kind: symbol.kind,
                            signature: symbol.signature.clone(),
                            container,
                            file: symbol.file.clone(),
                            span: symbol.span,
                            name_span: symbol.name_span,
                        },
                    ));
                }
            }
        }
        found.sort_by(|(ra, a), (rb, b)| {
            (ra, a.name.to_lowercase(), &a.file, key(a.name_span)).cmp(&(
                rb,
                b.name.to_lowercase(),
                &b.file,
                key(b.name_span),
            ))
        });
        found.truncate(MAX_WORKSPACE_SYMBOLS);
        found.into_iter().map(|(_, symbol)| symbol).collect()
    })
}

fn key(span: Span) -> (u32, u32) {
    (span.start.line, span.start.column)
}

/// How well `name` matches `query` (lower case): lower is better, `None`
/// is no match.
fn rank(query: &str, name: &str, qualified: &str) -> Option<u8> {
    if query.is_empty() {
        return Some(0);
    }
    let lower = name.to_lowercase();
    if lower == query {
        Some(0)
    } else if lower.starts_with(query) {
        Some(1)
    } else if lower.contains(query) {
        Some(2)
    } else if qualified.to_lowercase().contains(query) {
        Some(3)
    } else if in_order(query, &lower) {
        Some(4)
    } else {
        None
    }
}

/// Whether the characters of `query` appear in `name` in order.
fn in_order(query: &str, name: &str) -> bool {
    let mut rest = name.chars();
    query.chars().all(|q| rest.any(|c| c == q))
}

/// Every symbol listed by a workspace search, with its container: the
/// members of `impl` blocks in their type, the block itself left out.
fn flatten(symbols: &[FileSymbol]) -> Vec<(&FileSymbol, Option<String>)> {
    let mut out = Vec::new();
    for symbol in symbols {
        if symbol.kind == SymbolKind::Impl {
            let type_name = symbol.name.rsplit(' ').next().unwrap_or(&symbol.name);
            for child in &symbol.children {
                out.push((child, Some(type_name.to_string())));
            }
            continue;
        }
        out.push((symbol, None));
        for child in &symbol.children {
            out.push((child, Some(symbol.name.clone())));
        }
    }
    out
}

/// The files a workspace search reads, as (path, text), each once by its
/// resolved path: the open files first, with the editor's text; then the
/// files under `roots`, spelled from the root as given; then the files the
/// open files import, spelled from the importing file's directory.
fn workspace_files(roots: &[PathBuf], open: &[(String, String)]) -> Vec<(String, String)> {
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut out = Vec::new();
    for (path, text) in open {
        if seen.insert(resolve(Path::new(path))) {
            out.push((path.clone(), text.clone()));
        }
    }
    for root in roots {
        let Ok(real_root) = crate::paths::canonicalize(root) else {
            continue;
        };
        let mut found = Vec::new();
        // Every package under the root, dependencies included (v0.59).
        crate::collect_sfr_files(root, &mut found, false);
        found.sort();
        for (path, problem) in found {
            if problem.is_some() {
                continue;
            }
            // A link that leads out of the root is not followed out.
            let Ok(real) = crate::paths::canonicalize(&path) else {
                continue;
            };
            if !real.starts_with(&real_root) || seen.contains(&real) {
                continue;
            }
            let Ok(text) = crate::paths::read_text(&path) else {
                continue;
            };
            seen.insert(real);
            out.push((path.display().to_string(), text));
        }
    }
    let buffers = sources::Buffers::new(open);
    for (path, text) in open {
        let (_, map) = sources::load_with(path, text, &Imports::FileDir, &|p| buffers.text(p));
        for (file, text, _) in map.files().skip(1) {
            if seen.insert(resolve(Path::new(file))) {
                out.push((spelled_from(file, path), text.to_string()));
            }
        }
    }
    out
}

/// `file`, a resolved path, spelled from the directory of `home` as `home`
/// spells it when it is inside that directory, as the editor names it.
fn spelled_from(file: &str, home: &str) -> String {
    let key = resolve(Path::new(file));
    Path::new(home)
        .parent()
        .and_then(|dir| {
            let rest = key.strip_prefix(resolve(dir)).ok()?;
            Some(dir.join(rest).display().to_string())
        })
        .unwrap_or_else(|| file.to_string())
}

/// The symbols of one file, parsed alone.
fn parsed(path: &str, source: &str) -> Option<Vec<FileSymbol>> {
    let lexed = lex(path, source);
    if !lexed.diagnostics.is_empty() {
        return None;
    }
    let parsed = parse(path, source, lexed.tokens);
    // Also when the parser reported a mistake in code it read whole (v0.64).
    if !super::parsed_whole(&parsed.diagnostics) {
        return None;
    }
    let mut docs = Docs::default();
    docs.add(path, &parsed.program.items, source, &lexed.comments, 1);
    let here = |span: Span| (path.to_string(), span, docs.of(span).map(Doc::told));
    Some(
        parsed
            .program
            .items
            .iter()
            .filter_map(|item| symbol_of(item, &here))
            .collect(),
    )
}

/// Where a span of a declaration is: its file, and the span in that file.
/// For the span of a name, its doc comment too (v0.94).
type Place<'a> = dyn Fn(Span) -> (String, Span, Option<String>) + 'a;

fn leaf(
    name: String,
    kind: SymbolKind,
    signature: String,
    span: Span,
    name_span: Span,
    place: &Place<'_>,
) -> FileSymbol {
    let (file, span, _) = place(span);
    let (_, name_span, author_note) = place(name_span);
    FileSymbol {
        name,
        kind,
        signature,
        file,
        span,
        name_span,
        contracts: Vec::new(),
        author_note,
        children: Vec::new(),
    }
}

/// `symbol`, with the clauses of its contract (v0.74).
fn with_contracts(mut symbol: FileSymbol, contracts: &[Contract]) -> FileSymbol {
    symbol.contracts = contracts.iter().map(Contract::text).collect();
    symbol
}

fn public(public: bool) -> &'static str {
    if public {
        "pub "
    } else {
        ""
    }
}

/// `[A, B]` after a type's name, or nothing.
fn type_params(params: &[(String, Span)]) -> String {
    if params.is_empty() {
        return String::new();
    }
    let names: Vec<&str> = params.iter().map(|(p, _)| p.as_str()).collect();
    format!("[{}]", names.join(", "))
}

fn function_symbol(f: &Function, kind: SymbolKind, place: &Place<'_>) -> FileSymbol {
    let symbol = leaf(
        declared_name(&f.name).to_string(),
        kind,
        format!(
            "{}{}{}",
            if f.entry.is_some() { "@entry " } else { "" },
            public(f.public),
            function_signature(f)
        ),
        f.span,
        f.name_span,
        place,
    );
    with_contracts(symbol, &f.contracts)
}

/// A variant as its enum declares it: `Circle(r: float)`, or `Empty`.
fn variant_signature(v: &VariantDecl) -> String {
    if v.fields.is_empty() {
        return v.name.clone();
    }
    let fields: Vec<String> = v
        .fields
        .iter()
        .map(|f| format!("{}: {}", f.name, f.ty))
        .collect();
    format!("{}({})", v.name, fields.join(", "))
}

/// The symbol of a top-level item; `None` for a plain `import` and for
/// `@allow`. Spans go through `place`.
fn symbol_of(item: &Item, place: &Place<'_>) -> Option<FileSymbol> {
    let symbol = match item {
        Item::Function(f) => function_symbol(f, SymbolKind::Function, place),
        Item::Struct(s) => {
            let name = declared_name(&s.name);
            let mut symbol = leaf(
                name.to_string(),
                SymbolKind::Struct,
                format!(
                    "{}struct {name}{}",
                    public(s.public),
                    type_params(&s.type_params)
                ),
                s.span,
                s.name_span,
                place,
            );
            symbol.children = s
                .fields
                .iter()
                .map(|f| {
                    leaf(
                        f.name.clone(),
                        SymbolKind::Field,
                        format!("{}: {}", f.name, f.ty),
                        f.span,
                        f.name_span,
                        place,
                    )
                })
                .collect();
            with_contracts(symbol, &s.invariants)
        }
        Item::Enum(e) => {
            let name = declared_name(&e.name);
            let mut symbol = leaf(
                name.to_string(),
                SymbolKind::Enum,
                format!(
                    "{}enum {name}{}",
                    public(e.public),
                    type_params(&e.type_params)
                ),
                e.span,
                e.name_span,
                place,
            );
            symbol.children = e
                .variants
                .iter()
                .map(|v| {
                    leaf(
                        v.name.clone(),
                        SymbolKind::Variant,
                        variant_signature(v),
                        v.span,
                        v.name_span,
                        place,
                    )
                })
                .collect();
            symbol
        }
        Item::Trait(t) => {
            let name = declared_name(&t.name);
            let mut symbol = leaf(
                name.to_string(),
                SymbolKind::Trait,
                format!("{}trait {name}", public(t.public)),
                t.span,
                t.name_span,
                place,
            );
            symbol.children = t
                .methods
                .iter()
                .map(|m| {
                    let symbol = leaf(
                        m.name.clone(),
                        SymbolKind::Method,
                        signature(&m.name, &[], &[], &m.params, &m.ret),
                        m.span,
                        m.name_span,
                        place,
                    );
                    with_contracts(symbol, &m.contracts)
                })
                .collect();
            symbol
        }
        Item::Impl(block) => {
            let head = match &block.trait_name {
                Some((t, _)) => format!("impl {t} for {}", block.type_name),
                None => format!("impl {}", block.type_name),
            };
            let mut symbol = leaf(
                head.clone(),
                SymbolKind::Impl,
                head,
                block.span,
                block.type_span,
                place,
            );
            symbol.children = block
                .methods
                .iter()
                .map(|f| {
                    let is_method = f.params.first().is_some_and(|p| p.name == "self");
                    let kind = if is_method {
                        SymbolKind::Method
                    } else {
                        SymbolKind::Function
                    };
                    function_symbol(f, kind, place)
                })
                .collect();
            symbol
        }
        Item::Const(c) => {
            let name = declared_name(&c.name);
            let ty = c.ty.as_ref().map(|t| format!(": {t}")).unwrap_or_default();
            leaf(
                name.to_string(),
                SymbolKind::Constant,
                format!("{}const {name}{ty}", public(c.public)),
                c.span,
                c.name_span,
                place,
            )
        }
        Item::Main(m) => leaf(
            "main".into(),
            SymbolKind::Main,
            "main".into(),
            Span::new(m.span.start, m.body.span.end),
            m.span,
            place,
        ),
        Item::Test(t) => {
            let name = format!("test \"{}\"", t.name);
            leaf(
                name.clone(),
                SymbolKind::Test,
                name,
                Span::new(t.span.start, t.body.span.end),
                t.name_span,
                place,
            )
        }
        // Named by its alias; an import with only a list (v0.60), by its
        // path.
        Item::Import(
            import @ ImportDecl {
                alias: Some((alias, alias_span)),
                ..
            },
        ) => leaf(
            alias.clone(),
            SymbolKind::Module,
            import.text(),
            import.span,
            *alias_span,
            place,
        ),
        Item::Import(import @ ImportDecl { names: Some(_), .. }) => leaf(
            import.path.clone(),
            SymbolKind::Module,
            import.text(),
            import.span,
            import.span,
            place,
        ),
        Item::Import(_) | Item::Allow(_) => return None,
    };
    Some(symbol)
}

impl Analysis {
    /// The head of the declaration whose name stands at `name`, for hover
    /// (v0.94), with the names the main file uses.
    pub(super) fn head_of(&self, name: Span) -> Option<String> {
        let place = |span: Span| (String::new(), span, None);
        self.program.items.iter().find_map(|item| {
            let mut symbol = symbol_of(item, &place)?;
            if let Item::Const(c) = item {
                self.type_constant(&mut symbol, c);
            }
            let found = std::iter::once(&symbol)
                .chain(&symbol.children)
                .find(|s| s.name_span == name)?;
            let ns = self.map.namespaces();
            Some(ns.listed_names(0, &found.signature))
        })
    }

    /// What a loaded program adds to the main file's symbols: the type of
    /// each constant that does not write one, and the `pub` items each
    /// import alias reaches.
    fn complete(&self, symbols: &mut [FileSymbol]) {
        for symbol in symbols {
            match symbol.kind {
                SymbolKind::Constant => {
                    let found = self.program.items.iter().find_map(|item| match item {
                        Item::Const(c) if c.name_span == symbol.name_span => Some(c),
                        _ => None,
                    });
                    if let Some(c) = found {
                        self.type_constant(symbol, c);
                    }
                }
                SymbolKind::Module => {
                    let mut children = self.reached(symbol);
                    children.extend(self.listed(symbol));
                    symbol.children = children;
                }
                _ => {}
            }
        }
    }

    /// A constant that does not write its type gets the one the checker
    /// gave its value.
    fn type_constant(&self, symbol: &mut FileSymbol, c: &ConstDecl) {
        if c.ty.is_none() {
            let ty = self.const_type(c);
            if !ty.is_empty() {
                symbol.signature.push_str(&format!(": {ty}"));
            }
        }
    }

    /// The items the list of the import `module` brings in (v0.60), by
    /// the names this file uses for them, in the order listed.
    fn listed(&self, module: &FileSymbol) -> Vec<FileSymbol> {
        let ns = self.map.namespaces();
        let Some(list) = ns
            .imports_at(module.span.start)
            .iter()
            .find(|list| list.span == module.span)
        else {
            return Vec::new();
        };
        let place = |span: Span| {
            let (file, local) = self
                .map
                .locate(span)
                .unwrap_or_else(|| (String::new(), span));
            (file, local, self.map.docs().of(span).map(Doc::told))
        };
        list.names
            .iter()
            .filter_map(|(local, internal)| {
                let internal = internal.as_deref()?;
                let item = self
                    .program
                    .items
                    .iter()
                    .find(|item| item_name(item).is_some_and(|(n, _)| n == internal))?;
                let mut symbol = symbol_of(item, &place)?;
                symbol.name = local.clone();
                if let Item::Const(c) = item {
                    self.type_constant(&mut symbol, c);
                }
                Some(symbol)
            })
            .collect()
    }

    /// The `pub` items the alias `module` reaches, as `alias.name`.
    fn reached(&self, module: &FileSymbol) -> Vec<FileSymbol> {
        let alias = &module.name;
        let Some(members) = self
            .map
            .namespaces()
            .alias_members(alias, module.name_span.start)
        else {
            return Vec::new();
        };
        let place = |span: Span| {
            let (file, local) = self
                .map
                .locate(span)
                .unwrap_or_else(|| (String::new(), span));
            (file, local, self.map.docs().of(span).map(Doc::told))
        };
        members
            .into_iter()
            .filter_map(|member| {
                let item = self
                    .program
                    .items
                    .iter()
                    .find(|item| item_name(item).is_some_and(|(n, _)| n == member.internal))?;
                let mut symbol = symbol_of(item, &place)?;
                symbol.name = format!("{alias}.{}", member.name);
                if let Item::Const(c) = item {
                    self.type_constant(&mut symbol, c);
                }
                Some(symbol)
            })
            .collect()
    }
}
