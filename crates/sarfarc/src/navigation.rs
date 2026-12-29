//! Editor navigation (v0.39): go to definition, completion, and document
//! symbols, for `sarfar lsp`.
//!
//! Positions are 1-based lines and columns in Unicode scalars, as in every
//! span. Definition and completion load the program with its imports and
//! run the type pass, so they work on programs with type errors as long as
//! every file parses; otherwise they find nothing. Document symbols only
//! parse the one file.
//!
//! Definitions inside the prelude (`Option`, `Result`, `map`, ...) have no
//! file to go to, so they are not found.
//!
//! Find references and rename (v0.43) are in `navigation/references.rs`;
//! the symbols of a file and of a workspace (v0.57) in
//! `navigation/symbols.rs`, signature help (v0.57) in
//! `navigation/signature.rs`, and the brackets completion closes in code
//! that does not parse yet (v0.57) in `navigation/brackets.rs`.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::ast::*;
use crate::builtins::Builtin;
use crate::diagnostics::Diagnostic;
use crate::docs::Doc;
use crate::lexer::{lex, StringPiece, Token, TokenKind};
use crate::lines::LineIndex;
use crate::namespaces::Mark;
use crate::parser::parse;
use crate::run_options::Imports;
use crate::sources::{self, SourceMap};
use crate::span::{Pos, Span};

mod brackets;
mod references;
mod signature;
mod symbols;

pub(crate) use references::is_field_name;
pub use references::{
    prepare_rename_at, prepare_rename_at_open, references_at, references_at_with, rename_at,
    TextEdit,
};
pub use signature::{
    signature_help_at, signature_help_at_open, ParameterLabel, Signature, SignatureHelp,
};
pub use symbols::{
    file_symbols, file_symbols_open, file_symbols_with, import_hover_at, workspace_symbols,
    FileSymbol, WorkspaceSymbol, MAX_WORKSPACE_SYMBOLS,
};

/// Where something is declared: a file and the span of its name there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub file: String,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionKind {
    Keyword,
    Function,
    Method,
    Field,
    Variable,
    Struct,
    Enum,
    Variant,
    Trait,
    /// A top-level `const` (v0.36).
    Constant,
    /// An import alias (v0.53).
    Module,
}

/// One completion: the text to insert, what it is, and a short detail such
/// as a signature or a type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    pub label: String,
    pub kind: CompletionKind,
    pub detail: String,
    /// The author's text about it (v0.94), a quote in Markdown
    /// ([`crate::docs::Doc::quoted`]).
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolKind {
    Function,
    Method,
    Struct,
    Field,
    Enum,
    Variant,
    Trait,
    Impl,
    Main,
    Test,
    /// A top-level `const` (v0.36).
    Constant,
    /// An import alias, `import "geo/shapes.sfr" as shapes` (v0.57).
    Module,
}

/// A declaration in a file, with the declarations inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub kind: SymbolKind,
    /// The whole declaration.
    pub span: Span,
    /// The name, or the keyword that stands for it (`main`).
    pub name_span: Span,
    pub detail: Option<String>,
    pub children: Vec<Symbol>,
}

/// Keywords, offered by completion. `test` is not one: it is only special
/// before a string at the top level.
const KEYWORDS: &[&str] = &[
    "main", "mut", "if", "else", "repeat", "while", "break", "continue", "struct", "enum", "match",
    "impl", "trait", "import", "fn", "const", "for", "in", "return", "echo", "clone", "true",
    "false", "int", "float", "decimal", "string", "bool",
];

/// Offered by completion in addition to [`KEYWORDS`]. `dyn` (v0.56) is a
/// keyword only in a type, before a trait.
const CONTEXTUAL: &[&str] = &["test", "pub", "dyn"];

/// The words of a contract (v0.74), each a keyword only where a clause may
/// stand, and offered only there.
const CONTRACT_WORDS: [(&str, &str); 3] = [
    (
        "requires",
        "requires <condition>: must hold when the function is called",
    ),
    (
        "ensures",
        "ensures <condition>: must hold for `result`, the value the function returns",
    ),
    (
        "invariant",
        "invariant <condition>: must hold for every value of the struct",
    ),
];

/// A name used as a placeholder at the cursor, so that `p.` parses.
const PLACEHOLDER: &str = "__sarfar_complete__";

/// The declaration of the name at `line`, `column` (1-based, scalars).
/// Nothing for a keyword, or a word in a comment or in the text of a
/// string; an interpolation is code.
pub fn definition_at(path: &str, source: &str, line: u32, column: u32) -> Option<Location> {
    definition_at_open(path, source, line, column, &[])
}

/// [`definition_at`] with the files the editor has open, as (path, text)
/// (v0.47): an imported file that is open is read from its text, saved or
/// not, even when it is not on disk yet.
pub fn definition_at_open(
    path: &str,
    source: &str,
    line: u32,
    column: u32,
    open: &[(String, String)],
) -> Option<Location> {
    definition_at_with(path, source, line, column, open, &Imports::FileDir)
}

/// [`definition_at_open`] with imports read as `imports` says (v0.57), for
/// `sarfar mcp`, whose source has no directory of its own: imports are
/// read under its `root`, or not at all.
pub fn definition_at_with(
    path: &str,
    source: &str,
    line: u32,
    column: u32,
    open: &[(String, String)],
    imports: &Imports,
) -> Option<Location> {
    crate::on_compiler_stack(|| {
        let word = word_at(source, line, column)?;
        if !ident_starts_at(&lex(path, source).tokens, word.start) {
            return None;
        }
        let cx = Analysis::open_in(path, source, open, imports)?;
        let span = cx.resolve(&word)?;
        let (file, span) = cx.map.locate(span)?;
        Some(Location { file, span })
    })
}

/// For hover (v0.74): when the name at `line`, `column` is a function, a
/// method, or a struct that has a contract, where that name is written
/// and the declaration's head with its clauses, one per line, as the
/// formatter writes them. A method of an `impl` shows the clauses it
/// inherits from its trait first, each marked with the trait's name.
/// `None` for any other name, and for a declaration without clauses.
pub fn contracts_at(
    path: &str,
    source: &str,
    line: u32,
    column: u32,
    open: &[(String, String)],
) -> Option<(Span, String)> {
    crate::on_compiler_stack(|| {
        let word = word_at(source, line, column)?;
        if !ident_starts_at(&lex(path, source).tokens, word.start) {
            return None;
        }
        let cx = Analysis::open(path, source, open)?;
        let decl = cx.resolve(&word)?;
        let text = cx.contract_text(decl)?;
        let end = word.start.column + word.text.chars().count() as u32;
        Some((Span::new(word.start, Pos::new(word.start.line, end)), text))
    })
}

/// What the author wrote about a declaration (v0.94), for hover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// The name at the position asked about.
    pub span: Span,
    /// The head of the declaration as the symbols write it.
    pub head: String,
    /// The doc comment, a quote in Markdown ([`crate::docs::Doc::quoted`]).
    pub text: String,
}

/// The doc comment of what the name at `line`, `column` names. `None` for a
/// name without one.
pub fn note_at(
    path: &str,
    source: &str,
    line: u32,
    column: u32,
    open: &[(String, String)],
) -> Option<Note> {
    crate::on_compiler_stack(|| {
        let word = word_at(source, line, column)?;
        if !ident_starts_at(&lex(path, source).tokens, word.start) {
            return None;
        }
        // Most programs have none, and that needs no types.
        let buffers = sources::Buffers::new(open);
        let from = |p: &Path| buffers.text(p);
        let (_, map) = sources::load_with(path, source, &Imports::FileDir, &from);
        if map.docs().is_empty() {
            return None;
        }
        let cx = Analysis::open(path, source, open)?;
        let decl = cx.resolve(&word)?;
        let text = cx.map.docs().of(decl)?.quoted();
        let head = cx.head_of(decl)?;
        let end = word.start.column + word.text.chars().count() as u32;
        let span = Span::new(word.start, Pos::new(word.start.line, end));
        Some(Note { span, head, text })
    })
}

/// What may be written at `line`, `column`: names that start with the
/// partial name before the cursor, or after `.`, the members of the value
/// or type before the dot.
pub fn completions_at(path: &str, source: &str, line: u32, column: u32) -> Vec<Completion> {
    completions_at_open(path, source, line, column, &[])
}

/// [`completions_at`] with the files the editor has open (v0.47), as for
/// [`definition_at_open`].
pub fn completions_at_open(
    path: &str,
    source: &str,
    line: u32,
    column: u32,
    open: &[(String, String)],
) -> Vec<Completion> {
    crate::on_compiler_stack(|| completions_here(path, source, line, column, open))
}

/// Whether a parse with these diagnostics still gave the whole tree of the
/// file (v0.64): the parser also reports some mistakes in code it read in
/// full, such as an open range used as a value (`SFR-E0082`), and the
/// declarations are then all there. A syntax error (`SFR-E0005`) or code
/// nested too deeply (`SFR-E0046`) leaves parts out.
pub(crate) fn parsed_whole(diagnostics: &[crate::Diagnostic]) -> bool {
    diagnostics.iter().all(|d| {
        d.id != crate::diagnostics::ErrorId::Parse.code()
            && d.id != crate::diagnostics::ErrorId::TooDeep.code()
    })
}

/// The top-level declarations of one file, with their fields, variants,
/// and methods. `None` when the file does not parse; a file that parses
/// but has other errors still has its declarations (v0.64).
pub fn document_symbols(path: &str, source: &str) -> Option<Vec<Symbol>> {
    crate::on_compiler_stack(|| {
        let lexed = lex(path, source);
        if !lexed.diagnostics.is_empty() {
            return None;
        }
        let parsed = parse(path, source, lexed.tokens);
        if !parsed_whole(&parsed.diagnostics) {
            return None;
        }
        Some(
            parsed
                .program
                .items
                .iter()
                .filter_map(item_symbol)
                .collect(),
        )
    })
}

// ---------------------------------------------------------------- positions

fn key(pos: Pos) -> (u32, u32) {
    (pos.line, pos.column)
}

fn contains(span: Span, pos: Pos) -> bool {
    key(span.start) <= key(pos) && key(pos) < key(span.end)
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The name under the cursor, or just before it.
struct Word {
    text: String,
    start: Pos,
}

fn word_at(source: &str, line: u32, column: u32) -> Option<Word> {
    let text = LineIndex::new(source).line(line)?;
    let chars: Vec<char> = text.chars().collect();
    let mut i = column.checked_sub(1)? as usize;
    if i >= chars.len() || !is_ident(chars[i]) {
        if i == 0 || i > chars.len() || !is_ident(chars[i - 1]) {
            return None;
        }
        i -= 1;
    }
    let mut start = i;
    while start > 0 && is_ident(chars[start - 1]) {
        start -= 1;
    }
    let mut end = i;
    while end < chars.len() && is_ident(chars[end]) {
        end += 1;
    }
    let text: String = chars[start..end].iter().collect();
    if text.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    Some(Word {
        text,
        start: Pos::new(line, start as u32 + 1),
    })
}

/// True when a name token starts at `pos`, also inside an interpolation.
/// Keywords, comments, and the text of strings are not names.
fn ident_starts_at(tokens: &[Token], pos: Pos) -> bool {
    tokens.iter().any(|token| match &token.kind {
        TokenKind::Ident(_) => token.span.start == pos,
        TokenKind::String(pieces) | TokenKind::Lines(pieces) => {
            contains(token.span, pos)
                && pieces.iter().any(|piece| match piece {
                    StringPiece::Expr(inner) => ident_starts_at(inner, pos),
                    StringPiece::Text(_) => false,
                })
        }
        _ => false,
    })
}

/// The starts of the currency codes written in types, `money[EUR]`
/// (v0.75): a name between `money[` and `]`.
fn currency_codes(tokens: &[Token], out: &mut HashSet<(u32, u32)>) {
    for window in tokens.windows(4) {
        if let [Token {
            kind: TokenKind::Ident(money),
            ..
        }, Token {
            kind: TokenKind::LBracket,
            ..
        }, code @ Token {
            kind: TokenKind::Ident(_),
            ..
        }, Token {
            kind: TokenKind::RBracket,
            ..
        }] = window
        {
            if money == "money" {
                out.insert(key(code.span.start));
            }
        }
    }
}

// ---------------------------------------------------------------- analysis

/// A loaded program with the prelude, its source map, and the type of
/// every expression the type pass reached.
struct Analysis {
    program: Program,
    map: SourceMap,
    types: HashMap<Span, Type>,
    /// Where a currency code is written in a type, `EUR` in `money[EUR]`
    /// (v0.75), by its start in the program: a code is not a name, so it
    /// has no declaration, even when a struct is called `EUR`.
    codes: HashSet<(u32, u32)>,
}

/// A name bound in a function body, with its type when that is known.
struct Binding {
    name: String,
    span: Span,
    ty: Option<Type>,
}

impl Binding {
    fn detail(&self) -> String {
        self.ty.as_ref().map(Type::to_string).unwrap_or_default()
    }
}

/// Whose fields the field names of a pattern are.
enum Owner<'a> {
    Variant(&'a str, &'a str),
    Struct(&'a str),
}

/// The name of the struct or enum a type is, through a borrow.
fn type_name(ty: &Type) -> Option<&str> {
    match ty.referent() {
        Type::Named(name, _) | Type::Struct(name, _) | Type::Enum(name, _) => Some(name),
        _ => None,
    }
}

impl Analysis {
    /// The program of `path`, with imported files that the editor has open
    /// read from their text (v0.47).
    fn open(path: &str, source: &str, open: &[(String, String)]) -> Option<Analysis> {
        Analysis::open_in(path, source, open, &Imports::FileDir)
    }

    /// [`Analysis::open`] with imports read as `imports` says (v0.57).
    fn open_in(
        path: &str,
        source: &str,
        open: &[(String, String)],
        imports: &Imports,
    ) -> Option<Analysis> {
        let buffers = sources::Buffers::new(open);
        Analysis::load_in(path, source, imports, &|p| buffers.text(p)).map(|(cx, _)| cx)
    }

    /// Like [`Analysis::open`], with imported files that `open` has text for
    /// read from there (v0.43), and the type pass's diagnostics.
    /// Imports are read as `imports` says (v0.57).
    fn load_in(
        path: &str,
        source: &str,
        imports: &Imports,
        open: &dyn Fn(&Path) -> Option<String>,
    ) -> Option<(Analysis, Vec<Diagnostic>)> {
        let (loaded, map) = sources::load_with(path, source, imports, open);
        let program = crate::prelude::with_prelude(loaded.ok()?);
        let typed = crate::types::typecheck(path, source, &program);
        // With the problems of import aliases (v0.53), so that a rename
        // that would make one is refused.
        let mut diagnostics = map.name_diagnostics().to_vec();
        diagnostics.extend(typed.diagnostics);
        let mut codes = HashSet::new();
        for (name, text, first_line) in map.files() {
            currency_codes(
                &crate::lexer::lex_at(name, text, first_line).tokens,
                &mut codes,
            );
        }
        let cx = Analysis {
            program,
            map,
            types: typed.types_by_span,
            codes,
        };
        Some((cx, diagnostics))
    }

    /// The span of the declaration the word names.
    fn resolve(&self, word: &Word) -> Option<Span> {
        let pos = word.start;
        // The code in `money[EUR]` (v0.75) names a currency, nothing else.
        if self.codes.contains(&key(pos)) {
            return None;
        }
        // `allow`, `read`, and `write` in `@allow(...)` (v0.52) are not
        // names, even when an item shares one of them.
        if self
            .program
            .items
            .iter()
            .any(|item| matches!(item, Item::Allow(decl) if contains(decl.span, pos)))
        {
            return None;
        }
        if let Some(found) = self.declared_at(pos) {
            return Some(found);
        }
        // An import alias, or a name after one (v0.53).
        match self.map.namespaces().mark_at(pos) {
            Some(Mark::Alias(span)) => return Some(*span),
            Some(Mark::Item(name)) => return self.item(name),
            None => {}
        }
        if let Some(found) = self.syntactic(pos) {
            return found;
        }
        let locals = self.bindings_at(pos);
        if let Some(local) = locals.iter().rev().find(|b| b.name == word.text) {
            return Some(local.span);
        }
        // In a file imported only with an alias, its own item of the name.
        self.item(self.map.namespaces().scoped(&word.text, pos))
    }

    /// The head and the clauses of the function, method, or struct whose
    /// name is declared at `decl` (v0.74), when it has a contract.
    fn contract_text(&self, decl: Span) -> Option<String> {
        let lines = |head: String, inherited: &[Contract], from: &str, own: &[Contract]| {
            if inherited.is_empty() && own.is_empty() {
                return None;
            }
            let mut out = head;
            for clause in inherited {
                out.push_str(&format!("\n    {} // from {from}", clause.text()));
            }
            for clause in own {
                out.push_str(&format!("\n    {}", clause.text()));
            }
            Some(out)
        };
        for item in &self.program.items {
            match item {
                // An entry (v0.78) says so, with or without a
                // contract: a host may call it.
                Item::Function(f) if f.name_span == decl && f.entry.is_some() => {
                    let mut out = format!("@entry {}", function_signature(f));
                    for clause in &f.contracts {
                        out.push_str(&format!("\n    {}", clause.text()));
                    }
                    return Some(out);
                }
                Item::Function(f) if f.name_span == decl => {
                    return lines(function_signature(f), &[], "", &f.contracts);
                }
                Item::Struct(s) if s.name_span == decl => {
                    let head = format!("struct {}", declared_name(&s.name));
                    return lines(head, &[], "", &s.invariants);
                }
                Item::Trait(t) => {
                    if let Some(m) = t.methods.iter().find(|m| m.name_span == decl) {
                        let head = signature(&m.name, &[], &[], &m.params, &m.ret);
                        return lines(head, &[], "", &m.contracts);
                    }
                }
                Item::Impl(block) => {
                    if let Some(m) = block.methods.iter().find(|m| m.name_span == decl) {
                        let head = signature(&m.name, &m.type_params, &m.bounds, &m.params, &m.ret);
                        let inherited = block
                            .trait_name
                            .as_ref()
                            .and_then(|(name, _)| self.trait_decl(name))
                            .and_then(|t| t.methods.iter().find(|tm| tm.name == m.name))
                            .map(|tm| (tm.contracts.as_slice(), block.trait_name.as_ref()));
                        return match inherited {
                            Some((clauses, Some((from, _)))) => {
                                lines(head, clauses, declared_name(from), &m.contracts)
                            }
                            _ => lines(head, &[], "", &m.contracts),
                        };
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Whether `decl` is the word `ensures` of a clause (v0.74), which is
    /// what `result` resolves to inside that clause.
    pub(crate) fn declares_result(&self, decl: Span) -> bool {
        let of = |contracts: &[Contract]| contracts.iter().any(|c| c.word_span == decl);
        self.program.items.iter().any(|item| match item {
            Item::Function(f) => of(&f.contracts),
            Item::Impl(block) => block.methods.iter().any(|m| of(&m.contracts)),
            Item::Trait(t) => t.methods.iter().any(|m| of(&m.contracts)),
            _ => false,
        })
    }

    /// The name of a declaration at `pos`: an item, a method, a field, or a
    /// variant names itself there, even when another item shares the name.
    fn declared_at(&self, pos: Pos) -> Option<Span> {
        let mut names: Vec<Span> = Vec::new();
        for item in &self.program.items {
            match item {
                Item::Function(f) => names.push(f.name_span),
                Item::Impl(block) => names.extend(block.methods.iter().map(|m| m.name_span)),
                Item::Trait(t) => {
                    names.push(t.name_span);
                    names.extend(t.methods.iter().map(|m| m.name_span));
                }
                Item::Struct(s) => {
                    names.push(s.name_span);
                    names.extend(s.fields.iter().map(|f| f.name_span));
                }
                Item::Enum(e) => {
                    names.push(e.name_span);
                    for v in &e.variants {
                        names.push(v.name_span);
                        names.extend(v.fields.iter().map(|f| f.name_span));
                    }
                }
                Item::Const(c) => names.push(c.name_span),
                Item::Main(_) | Item::Test(_) | Item::Import(_) | Item::Allow(_) => {}
            }
        }
        names.into_iter().find(|span| contains(*span, pos))
    }

    /// The name at `pos` when it is a member: a field after a dot, also in
    /// an assignment; a name or field in a struct or variant literal; or a
    /// variant or field in a `match` pattern. `Some(None)` is a member
    /// that resolves to nothing, which is then not taken for a local.
    fn syntactic(&self, pos: Pos) -> Option<Option<Span>> {
        let mut found = None;
        visit_program(&self.program, &mut |node| {
            if found.is_none() {
                found = match node {
                    Node::Expr(expr) => self.in_expr(expr, pos),
                    Node::Place {
                        name,
                        name_span,
                        path,
                    } => self.in_place(name, name_span, path, pos),
                    Node::Arm { arm } => self.in_arm(arm, pos),
                    Node::Destructure { pattern } => self.in_destructure(pattern, pos),
                };
            }
        });
        found
    }

    fn in_expr(&self, expr: &Expr, pos: Pos) -> Option<Option<Span>> {
        match expr {
            Expr::Field {
                recv,
                field,
                field_span,
                ..
            } if contains(*field_span, pos) => Some(self.member(recv, field)),
            Expr::Struct {
                enum_name,
                name,
                name_span,
                fields,
                ..
            } => {
                if let Some((enum_name, enum_span)) = enum_name {
                    if contains(*enum_span, pos) {
                        return Some(self.type_decl(enum_name));
                    }
                }
                if contains(*name_span, pos) {
                    return Some(match enum_name {
                        Some((enum_name, _)) => self.variant(enum_name, name),
                        None => self.type_decl(name),
                    });
                }
                let init = fields.iter().find(|init| contains(init.name_span, pos))?;
                Some(match enum_name {
                    Some((enum_name, _)) => self.variant_field(enum_name, name, &init.name),
                    None => self.struct_field(name, &init.name),
                })
            }
            _ => None,
        }
    }

    /// A field in `name.field[i].field = value`, from the type of `name`.
    fn in_place(
        &self,
        name: &str,
        name_span: Span,
        path: &[Step],
        pos: Pos,
    ) -> Option<Option<Span>> {
        let at = path
            .iter()
            .position(|step| matches!(step, Step::Field { span, .. } if contains(*span, pos)))?;
        let Step::Field { name: field, .. } = &path[at] else {
            return None;
        };
        let ty = self.place_type(name, name_span, &path[..at]);
        Some(ty.and_then(|ty| self.struct_field(type_name(&ty)?, field)))
    }

    /// The type of `name` followed by `steps`, from the local's type.
    fn place_type(&self, name: &str, name_span: Span, steps: &[Step]) -> Option<Type> {
        let local = self
            .bindings_at(name_span.start)
            .into_iter()
            .rev()
            .find(|b| b.name == name)?;
        steps
            .iter()
            .try_fold(local.ty?, |ty, step| self.step_type(&ty, step))
    }

    /// The type of `ty[i]` or `ty.field`.
    fn step_type(&self, ty: &Type, step: &Step) -> Option<Type> {
        match step {
            Step::Field { name, .. } => {
                Some(self.struct_field_decl(type_name(ty)?, name)?.ty.clone())
            }
            Step::Index(_) => match ty.referent() {
                Type::Array(elem) | Type::Map(_, elem) => Some((**elem).clone()),
                _ => None,
            },
        }
    }

    /// The variants, fields, and struct names in an arm's pattern (v0.31),
    /// through tuple patterns (v0.37), or-patterns, and `@` (v0.42). A name
    /// that binds is not syntactic: it resolves as a local, and every
    /// alternative of an or-pattern binds it where the first one does.
    fn in_arm(&self, arm: &MatchArm, pos: Pos) -> Option<Option<Span>> {
        self.in_pattern(&arm.pattern, true, pos)
    }

    /// `top`: the pattern is the arm's own (or an alternative of it), where
    /// a name on an enum is a variant whatever its fields; elsewhere a name
    /// is a variant only when it is a unit variant of its place's enum.
    fn in_pattern(&self, pattern: &Pattern, top: bool, pos: Pos) -> Option<Option<Span>> {
        match pattern {
            // `value: None` names a unit variant; any other name binds.
            Pattern::Name { name, span } if contains(*span, pos) => {
                self.pattern_variant(name, *span, top).map(Some)
            }
            Pattern::Name { .. } => None,
            Pattern::Fields { name, span, fields } => {
                self.in_fields(name, *span, fields, pos, &|binding| {
                    self.in_pattern(binding, false, pos)
                })
            }
            Pattern::Tuple { elems, .. } => elems
                .iter()
                .find_map(|elem| self.in_pattern(elem, false, pos)),
            Pattern::Or { alts, .. } => alts.iter().find_map(|alt| self.in_pattern(alt, top, pos)),
            Pattern::At {
                name_span, pattern, ..
            } => {
                if contains(*name_span, pos) {
                    return None;
                }
                self.in_pattern(pattern, top, pos)
            }
            Pattern::Literal(_) | Pattern::Range { .. } | Pattern::Wildcard(_) => None,
        }
    }

    /// The fields and struct or variant names in the pattern of `for` or
    /// `:=` (v0.66), through tuple patterns. Every name there binds.
    fn in_destructure(&self, pattern: &Pattern, pos: Pos) -> Option<Option<Span>> {
        match pattern {
            Pattern::Fields { name, span, fields } => {
                self.in_fields(name, *span, fields, pos, &|binding| {
                    self.in_destructure(binding, pos)
                })
            }
            Pattern::Tuple { elems, .. } => {
                elems.iter().find_map(|elem| self.in_destructure(elem, pos))
            }
            _ => None,
        }
    }

    /// `Name(field: pattern, ...)`: the struct or variant at `name`, a
    /// field, or what `inner` finds in a field's pattern.
    fn in_fields(
        &self,
        name: &str,
        span: Span,
        fields: &[PatBinding],
        pos: Pos,
        inner: &dyn Fn(&Pattern) -> Option<Option<Span>>,
    ) -> Option<Option<Span>> {
        let ty = self.types.get(&span).map(Type::referent);
        let (owner, here) = match ty {
            Some(Type::Enum(enum_name, _)) => (
                Owner::Variant(enum_name, name),
                self.variant(enum_name, name),
            ),
            Some(Type::Struct(struct_name, _)) => {
                (Owner::Struct(struct_name), self.type_decl(struct_name))
            }
            _ if contains(span, pos) => return Some(None),
            _ => return None,
        };
        if contains(span, pos) {
            return Some(here);
        }
        for binding in fields {
            // `Some(d)` (v0.81): `d` is no field's name, only what
            // the pattern binds or tests for.
            if self.lone_name(name, span, fields) {
                return inner(&binding.pattern);
            }
            // `Circle(r)` binds `r`, and `r` is also the field's name.
            if contains(binding.field_span, pos) {
                return Some(match &owner {
                    Owner::Variant(enum_name, variant) => {
                        self.variant_field(enum_name, variant, &binding.field)
                    }
                    Owner::Struct(name) => self.struct_field(name, &binding.field),
                });
            }
            if let Some(found) = inner(&binding.pattern) {
                return Some(found);
            }
        }
        None
    }

    /// Whether `fields`, the inside of the pattern `name(...)` at `span`,
    /// is a lone name or `_` that stands for the one field of a variant
    /// without being its name (v0.81), as the type checker decides.
    fn lone_name(&self, name: &str, span: Span, fields: &[PatBinding]) -> bool {
        let [binding] = fields else {
            return false;
        };
        let Some(Type::Enum(enum_name, _)) = self.types.get(&span).map(Type::referent) else {
            return false;
        };
        binding.stands_alone()
            && self
                .variant_decl(enum_name, name)
                .is_some_and(|decl| matches!(&decl.fields[..], [one] if one.name != binding.field))
    }

    /// The declaration of the variant a name in a pattern stands for, when
    /// it stands for one rather than binding a value: at the top of an arm
    /// on an enum, any variant; after `field:` or in a tuple, a unit
    /// variant of that place's enum (v0.31), as the type checker decides.
    fn pattern_variant(&self, name: &str, span: Span, top: bool) -> Option<Span> {
        let ty = self.types.get(&span).map(Type::referent);
        // A struct named alone at the top of an arm on it (v0.66).
        if let Some(Type::Struct(struct_name, _)) = ty {
            let named = struct_name == name || crate::ast::declared_name(struct_name) == name;
            return if top && named {
                self.type_decl(struct_name)
            } else {
                None
            };
        }
        let Some(Type::Enum(enum_name, _)) = ty else {
            return None;
        };
        let decl = self.variant_decl(enum_name, name)?;
        (top || decl.fields.is_empty()).then_some(decl.name_span)
    }

    /// The names a pattern binds, without the variants it names. An
    /// or-pattern binds the names of its first alternative (v0.42); the
    /// type checker makes sure every alternative binds the same.
    fn pattern_names<'p>(&self, pattern: &'p Pattern, top: bool, out: &mut Vec<(&'p str, Span)>) {
        match pattern {
            Pattern::Name { name, span } => {
                if self.pattern_variant(name, *span, top).is_none() {
                    out.push((name, *span));
                }
            }
            Pattern::Fields { fields, .. } => {
                for binding in fields {
                    self.pattern_names(&binding.pattern, false, out);
                }
            }
            Pattern::Tuple { elems, .. } => {
                for elem in elems {
                    self.pattern_names(elem, false, out);
                }
            }
            Pattern::Or { alts, .. } => {
                if let Some(first) = alts.first() {
                    self.pattern_names(first, top, out);
                }
            }
            Pattern::At {
                name,
                name_span,
                pattern,
                ..
            } => {
                out.push((name, *name_span));
                self.pattern_names(pattern, top, out);
            }
            Pattern::Literal(_) | Pattern::Range { .. } | Pattern::Wildcard(_) => {}
        }
    }

    /// `recv.field`: a variant or associated function of a type named
    /// `recv`, or a field or method of the value's type. A built-in type
    /// named before the dot, `int.label` (v0.50), has its trait methods.
    fn member(&self, recv: &Expr, field: &str) -> Option<Span> {
        if let Some(name) = self.type_named(recv) {
            return self
                .variant(name, field)
                .or_else(|| self.method(name, field));
        }
        let ty = self.types.get(&recv.span())?.referent().clone();
        match &ty {
            Type::Struct(name, _) => self
                .struct_field(name, field)
                .or_else(|| self.method(name, field)),
            Type::Enum(name, _) => self.method(name, field),
            Type::Param(param) => self.bound_method(param, field, recv.span().start),
            // A method of a `dyn` (v0.56): where its trait declares it.
            Type::Dyn(traits) => traits.iter().find_map(|t| {
                self.trait_decl(t)?
                    .methods
                    .iter()
                    .find(|m| m.name == field)
                    .map(|m| m.name_span)
            }),
            other => self.method(builtin_name(other)?, field),
        }
    }

    /// The struct, enum, or built-in type (`int.label`, `money.label`,
    /// v0.50) that `recv` names when it is a bare name no local hides.
    fn type_named<'e>(&self, recv: &'e Expr) -> Option<&'e str> {
        let Expr::Name { name, span } = recv else {
            return None;
        };
        let shadowed = self.bindings_at(span.start).iter().any(|b| b.name == *name);
        let builtin = matches!(
            name.as_str(),
            "int" | "float" | "string" | "bool" | "money" | "date"
        );
        (!shadowed && (builtin || self.is_type(name))).then_some(name.as_str())
    }

    fn is_type(&self, name: &str) -> bool {
        self.program.items.iter().any(|item| {
            matches!(item, Item::Struct(s) if s.name == name)
                || matches!(item, Item::Enum(e) if e.name == name)
        })
    }

    /// A function, struct, enum, trait, or constant by name.
    fn item(&self, name: &str) -> Option<Span> {
        self.program.items.iter().find_map(|item| match item {
            Item::Function(f) if f.name == name => Some(f.name_span),
            Item::Struct(s) if s.name == name => Some(s.name_span),
            Item::Enum(e) if e.name == name => Some(e.name_span),
            Item::Trait(t) if t.name == name => Some(t.name_span),
            Item::Const(c) if c.name == name => Some(c.name_span),
            _ => None,
        })
    }

    fn type_decl(&self, name: &str) -> Option<Span> {
        self.program.items.iter().find_map(|item| match item {
            Item::Struct(s) if s.name == name => Some(s.name_span),
            Item::Enum(e) if e.name == name => Some(e.name_span),
            _ => None,
        })
    }

    fn variant(&self, enum_name: &str, variant: &str) -> Option<Span> {
        self.variant_decl(enum_name, variant).map(|v| v.name_span)
    }

    fn variant_decl(&self, enum_name: &str, variant: &str) -> Option<&VariantDecl> {
        self.program.items.iter().find_map(|item| match item {
            Item::Enum(e) if e.name == enum_name => e.variants.iter().find(|v| v.name == variant),
            _ => None,
        })
    }

    fn variant_field(&self, enum_name: &str, variant: &str, field: &str) -> Option<Span> {
        let decl = self.variant_decl(enum_name, variant)?;
        decl.fields
            .iter()
            .find(|f| f.name == field)
            .map(|f| f.name_span)
    }

    fn struct_field(&self, struct_name: &str, field: &str) -> Option<Span> {
        self.struct_field_decl(struct_name, field)
            .map(|f| f.name_span)
    }

    fn struct_field_decl(&self, struct_name: &str, field: &str) -> Option<&FieldDecl> {
        self.program.items.iter().find_map(|item| match item {
            Item::Struct(s) if s.name == struct_name => s.fields.iter().find(|f| f.name == field),
            _ => None,
        })
    }

    /// A function of an `impl` of `type_name`, or a default method of a
    /// trait the type implements without writing it (v0.29).
    fn method(&self, type_name: &str, method: &str) -> Option<Span> {
        let mut traits = Vec::new();
        for item in &self.program.items {
            if let Item::Impl(block) = item {
                if block.type_name != type_name {
                    continue;
                }
                if let Some(f) = block.methods.iter().find(|m| m.name == method) {
                    return Some(f.name_span);
                }
                if let Some((trait_name, _)) = &block.trait_name {
                    traits.push(trait_name.clone());
                }
            }
        }
        traits
            .iter()
            .find_map(|t| {
                self.trait_decl(t)?
                    .methods
                    .iter()
                    .find(|m| m.name == method)
            })
            .map(|m| m.name_span)
    }

    fn trait_decl(&self, name: &str) -> Option<&TraitDecl> {
        self.program.items.iter().find_map(|item| match item {
            Item::Trait(t) if t.name == name => Some(t),
            _ => None,
        })
    }

    /// A method called on a value of type parameter `param` at `pos`: from
    /// the traits that bound it there, or the first trait that declares it.
    fn bound_method(&self, param: &str, method: &str, pos: Pos) -> Option<Span> {
        let bounds = self.bounds_at(param, pos);
        let traits = self.program.items.iter().filter_map(|item| match item {
            Item::Trait(t) => Some(t),
            _ => None,
        });
        let (bound, other): (Vec<&TraitDecl>, Vec<&TraitDecl>) =
            traits.partition(|t| bounds.contains(&t.name.as_str()));
        bound
            .into_iter()
            .chain(other)
            .find_map(|t| t.methods.iter().find(|m| m.name == method))
            .map(|m| m.name_span)
    }

    /// The traits `param` is bounded by at `pos`. Inside a trait's default
    /// method (v0.29), `Self` is bounded by that trait.
    fn bounds_at<'a>(&'a self, param: &str, pos: Pos) -> Vec<&'a str> {
        let of = |f: &'a Function| -> Vec<&'a str> {
            f.bounds
                .iter()
                .filter(|b| b.param == param)
                .map(|b| b.trait_name.as_str())
                .collect()
        };
        for item in &self.program.items {
            match item {
                Item::Function(f) if contains(f.span, pos) => return of(f),
                Item::Impl(block) => {
                    if let Some(f) = block.methods.iter().find(|f| contains(f.span, pos)) {
                        return of(f);
                    }
                }
                Item::Trait(t) if contains(t.span, pos) => return vec![t.name.as_str()],
                _ => {}
            }
        }
        Vec::new()
    }

    // ------------------------------------------------------------ scopes

    /// Every local and parameter in scope at `pos`, outermost first, so the
    /// last one with a name is the one that name means there.
    fn bindings_at(&self, pos: Pos) -> Vec<Binding> {
        let mut out = Vec::new();
        let mut scope = Scope {
            pos,
            out: &mut out,
            cx: self,
        };
        for item in &self.program.items {
            match item {
                Item::Function(f) if contains(f.span, pos) => {
                    scope.function(&f.params, &f.body);
                    scope.contracts(&f.contracts, Some(&f.ret));
                }
                Item::Impl(block) => {
                    for f in &block.methods {
                        if contains(f.span, pos) {
                            scope.function(&f.params, &f.body);
                            scope.contracts(&f.contracts, Some(&f.ret));
                        }
                    }
                }
                Item::Trait(t) => {
                    for m in &t.methods {
                        if !contains(m.span, pos) {
                            continue;
                        }
                        match &m.body {
                            Some(body) => scope.function(&m.params, body),
                            // A signature with clauses (v0.74), which see
                            // its parameters.
                            None if !m.contracts.is_empty() => {
                                for p in &m.params {
                                    scope.push(&p.name, p.name_span, Some(p.ty.clone()));
                                }
                            }
                            None => {}
                        }
                        scope.contracts(&m.contracts, Some(&m.ret));
                    }
                }
                // An invariant (v0.74) sees the struct's fields.
                Item::Struct(decl) if decl.invariants.iter().any(|c| contains(c.span, pos)) => {
                    for field in &decl.fields {
                        scope.push(&field.name, field.name_span, Some(field.ty.clone()));
                    }
                    scope.contracts(&decl.invariants, None);
                }
                Item::Main(m) if contains(m.body.span, pos) => scope.block(&m.body),
                Item::Test(t) if contains(t.body.span, pos) => scope.block(&t.body),
                _ => {}
            }
        }
        out
    }
}

/// Collects the bindings visible at one position.
struct Scope<'a> {
    pos: Pos,
    out: &'a mut Vec<Binding>,
    cx: &'a Analysis,
}

impl Scope<'_> {
    fn push(&mut self, name: &str, span: Span, ty: Option<Type>) {
        self.out.push(Binding {
            name: name.to_string(),
            span,
            ty,
        });
    }

    fn function(&mut self, params: &[Param], body: &Block) {
        for p in params {
            self.push(&p.name, p.name_span, Some(p.ty.clone()));
        }
        if contains(body.span, self.pos) {
            self.block(body);
        }
    }

    /// The clause the position is in, if any (v0.74): `result`, declared
    /// by the word `ensures`, and the names bound inside the condition.
    /// `ret` is the return type of the function the clauses belong to.
    fn contracts(&mut self, contracts: &[Contract], ret: Option<&Type>) {
        let Some(clause) = contracts.iter().find(|c| contains(c.span, self.pos)) else {
            return;
        };
        if let (ContractKind::Ensures, Some(ret)) = (clause.kind, ret) {
            let ty = match ret {
                Type::Named(name, args) if name == "Result" && args.len() == 2 => args[0].clone(),
                other => other.clone(),
            };
            self.push(RESULT, clause.word_span, Some(ty));
        }
        self.expr(&clause.cond);
    }

    /// The type the type pass gave the expression or binding at `span`.
    fn type_at(&self, span: Span) -> Option<Type> {
        self.cx
            .types
            .get(&span)
            .filter(|t| **t != Type::Error)
            .map(|t| t.referent().clone())
    }

    fn block(&mut self, block: &Block) {
        for stmt in &block.stmts {
            if key(stmt.span().start) > key(self.pos) {
                break;
            }
            let here = contains(stmt.span(), self.pos);
            match stmt {
                Stmt::Let {
                    name,
                    name_span,
                    ty,
                    init,
                    ..
                } => {
                    if here && !contains(*name_span, self.pos) {
                        self.expr(init);
                    } else {
                        let ty = ty.clone().or_else(|| self.type_at(init.span()));
                        self.push(name, *name_span, ty);
                    }
                }
                // `(a, (b, _)) := t`: every name binds (v0.37).
                Stmt::LetTuple { pattern, init, .. } => {
                    let names = pattern.binds();
                    if here && !names.iter().any(|(_, s)| contains(*s, self.pos)) {
                        self.expr(init);
                    } else {
                        for (name, span) in names {
                            self.push(name, span, self.type_at(span));
                        }
                    }
                }
                _ if !here => {}
                Stmt::For {
                    name,
                    name_span,
                    index,
                    pattern,
                    iter,
                    body,
                    ..
                } => {
                    let names_here = contains(*name_span, self.pos)
                        || index.as_ref().is_some_and(|(_, s)| contains(*s, self.pos));
                    if contains(body.span, self.pos) || names_here {
                        if let Some((index, span)) = index {
                            self.push(index, *span, self.type_at(*span));
                        }
                        match pattern {
                            // `for (a, b) in xs` (v0.37) binds the pattern's
                            // names, not the element's hidden name.
                            Some(pattern) => {
                                for (name, span) in pattern.binds() {
                                    self.push(name, span, self.type_at(span));
                                }
                            }
                            None => self.push(name, *name_span, self.type_at(*name_span)),
                        }
                        self.block(body);
                    } else {
                        self.expr(iter);
                    }
                }
                Stmt::If {
                    cond,
                    then_branch,
                    else_branch,
                    ..
                } => {
                    self.expr(cond);
                    self.nested(then_branch);
                    match else_branch {
                        Some(ElseBranch::Block(b)) => self.nested(b),
                        Some(ElseBranch::If(inner)) => self.block(&Block {
                            stmts: vec![(**inner).clone()],
                            span: inner.span(),
                        }),
                        None => {}
                    }
                }
                Stmt::While { cond, body, .. } => {
                    self.expr(cond);
                    self.nested(body);
                }
                Stmt::Repeat { count, body, .. } => {
                    self.expr(count);
                    self.nested(body);
                }
                Stmt::Block { body, .. } => self.nested(body),
                Stmt::Match {
                    subject,
                    arms,
                    else_arm,
                    ..
                } => self.arms(subject, arms, else_arm),
                Stmt::Assign { value, .. }
                | Stmt::Echo { value, .. }
                | Stmt::Return { value, .. }
                | Stmt::Expr { expr: value, .. } => self.expr(value),
                Stmt::PlaceAssign { path, value, .. } => {
                    for step in path {
                        if let Step::Index(index) = step {
                            self.expr(index);
                        }
                    }
                    self.expr(value);
                }
                Stmt::Break { .. } | Stmt::Continue { .. } => {}
            }
        }
    }

    fn nested(&mut self, block: &Block) {
        if contains(block.span, self.pos) {
            self.block(block);
        }
    }

    fn arms(&mut self, subject: &Expr, arms: &[MatchArm], else_arm: &Option<Block>) {
        self.expr(subject);
        for arm in arms {
            if !contains(arm.span, self.pos) {
                continue;
            }
            // `n { ... }` on an `int`, `string`, or `bool` binds the value
            // (v0.27); `n @ ...` binds it too (v0.42).
            let mut names = Vec::new();
            self.cx.pattern_names(&arm.pattern, true, &mut names);
            for (name, span) in names {
                self.push(name, span, self.type_at(span));
            }
            if let Some(guard) = &arm.guard {
                self.expr(guard);
            }
            self.nested(&arm.body);
        }
        if let Some(block) = else_arm {
            self.nested(block);
        }
    }

    /// Bindings made inside an expression: closures, and `if` / `match`
    /// branches used as values.
    fn expr(&mut self, expr: &Expr) {
        if !contains(expr.span(), self.pos) {
            return;
        }
        match expr {
            Expr::Lambda { params, body, .. } => {
                // A type the closure leaves out (v0.45) is the one the type
                // pass inferred for the parameter.
                for p in params {
                    let ty = p.ty.clone().or_else(|| self.type_at(p.name_span));
                    self.push(&p.name, p.name_span, ty);
                }
                self.nested(body);
            }
            Expr::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.expr(cond);
                self.nested(then_branch);
                if let Some(b) = else_branch {
                    self.nested(b);
                }
            }
            Expr::Match {
                subject,
                arms,
                else_arm,
                ..
            } => self.arms(subject, arms, else_arm),
            other => for_each_child(other, &mut |child| self.expr(child)),
        }
    }
}

// ---------------------------------------------------------------- walking

/// What a walk over the program meets: every expression, and the names
/// the parser keeps outside expressions.
#[derive(Clone, Copy)]
enum Node<'a> {
    Expr(&'a Expr),
    /// The target of `name.field[i] = value`.
    Place {
        name: &'a str,
        name_span: Span,
        path: &'a [Step],
    },
    /// One arm of a `match`.
    Arm {
        arm: &'a MatchArm,
    },
    /// The pattern of `for` or `:=`: a tuple pattern (v0.37), or a struct
    /// or variant pattern (v0.66). Every name in it binds.
    Destructure {
        pattern: &'a Pattern,
    },
}

/// Every node of the program, parents before children.
fn visit_program<'a>(program: &'a Program, f: &mut dyn FnMut(Node<'a>)) {
    // The conditions of contract clauses (v0.74) are expressions too.
    fn visit_contracts<'a>(contracts: &'a [Contract], f: &mut dyn FnMut(Node<'a>)) {
        for clause in contracts {
            visit_expr(&clause.cond, f);
        }
    }
    for item in &program.items {
        match item {
            Item::Function(func) => {
                visit_contracts(&func.contracts, f);
                visit_block(&func.body, f);
            }
            Item::Impl(block) => {
                for method in &block.methods {
                    visit_contracts(&method.contracts, f);
                    visit_block(&method.body, f);
                }
            }
            Item::Trait(t) => {
                for method in &t.methods {
                    visit_contracts(&method.contracts, f);
                    if let Some(body) = &method.body {
                        visit_block(body, f);
                    }
                }
            }
            Item::Main(m) => visit_block(&m.body, f),
            Item::Test(t) => visit_block(&t.body, f),
            // A constant's value (v0.36): struct and variant literals.
            Item::Const(c) => visit_expr(&c.init, f),
            Item::Struct(s) => visit_contracts(&s.invariants, f),
            Item::Enum(_) | Item::Import(_) | Item::Allow(_) => {}
        }
    }
}

fn visit_block<'a>(block: &'a Block, f: &mut dyn FnMut(Node<'a>)) {
    for stmt in &block.stmts {
        visit_stmt(stmt, f);
    }
}

fn visit_stmt<'a>(stmt: &'a Stmt, f: &mut dyn FnMut(Node<'a>)) {
    match stmt {
        Stmt::LetTuple { pattern, init, .. } => {
            f(Node::Destructure { pattern });
            visit_expr(init, f);
        }
        Stmt::For {
            pattern: Some(pattern),
            iter,
            body,
            ..
        } => {
            f(Node::Destructure { pattern });
            visit_expr(iter, f);
            visit_block(body, f);
        }
        Stmt::Let { init: e, .. }
        | Stmt::Assign { value: e, .. }
        | Stmt::Echo { value: e, .. }
        | Stmt::Return { value: e, .. }
        | Stmt::Expr { expr: e, .. } => visit_expr(e, f),
        Stmt::PlaceAssign {
            name,
            name_span,
            path,
            value,
            ..
        } => {
            f(Node::Place {
                name,
                name_span: *name_span,
                path,
            });
            for step in path {
                if let Step::Index(index) = step {
                    visit_expr(index, f);
                }
            }
            visit_expr(value, f);
        }
        Stmt::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            visit_expr(cond, f);
            visit_block(then_branch, f);
            match else_branch {
                Some(ElseBranch::Block(b)) => visit_block(b, f),
                Some(ElseBranch::If(inner)) => visit_stmt(inner, f),
                None => {}
            }
        }
        Stmt::Repeat { count: e, body, .. }
        | Stmt::For { iter: e, body, .. }
        | Stmt::While { cond: e, body, .. } => {
            visit_expr(e, f);
            visit_block(body, f);
        }
        Stmt::Block { body, .. } => visit_block(body, f),
        Stmt::Match {
            subject,
            arms,
            else_arm,
            ..
        } => visit_arms(subject, arms, else_arm, f),
        Stmt::Break { .. } | Stmt::Continue { .. } => {}
    }
}

fn visit_arms<'a>(
    subject: &'a Expr,
    arms: &'a [MatchArm],
    else_arm: &'a Option<Block>,
    f: &mut dyn FnMut(Node<'a>),
) {
    visit_expr(subject, f);
    for arm in arms {
        f(Node::Arm { arm });
        if let Some(guard) = &arm.guard {
            visit_expr(guard, f);
        }
        visit_block(&arm.body, f);
    }
    if let Some(block) = else_arm {
        visit_block(block, f);
    }
}

fn visit_expr<'a>(expr: &'a Expr, f: &mut dyn FnMut(Node<'a>)) {
    f(Node::Expr(expr));
    match expr {
        Expr::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            visit_expr(cond, f);
            visit_block(then_branch, f);
            if let Some(b) = else_branch {
                visit_block(b, f);
            }
        }
        Expr::Match {
            subject,
            arms,
            else_arm,
            ..
        } => visit_arms(subject, arms, else_arm, f),
        Expr::Lambda { body, .. } => visit_block(body, f),
        other => for_each_child(other, &mut |child| visit_expr(child, f)),
    }
}

/// The direct sub-expressions of an expression that holds no block.
fn for_each_child<'a>(expr: &'a Expr, f: &mut dyn FnMut(&'a Expr)) {
    match expr {
        Expr::Str { parts, .. } => {
            for part in parts {
                if let StrPart::Expr(e) = part {
                    f(e);
                }
            }
        }
        Expr::Unary { expr: e, .. }
        | Expr::Try { expr: e, .. }
        | Expr::TempRef { expr: e, .. }
        | Expr::Clone { expr: e, .. }
        | Expr::Borrow { expr: e, .. }
        | Expr::Field { recv: e, .. } => f(e),
        Expr::Binary { left, right, .. }
        | Expr::Index {
            recv: left,
            index: right,
            ..
        }
        | Expr::Range {
            start: left,
            end: right,
            ..
        } => {
            f(left);
            f(right);
        }
        Expr::Call { callee, args, .. } | Expr::Apply { callee, args, .. } => {
            f(callee);
            for a in args {
                f(a);
            }
        }
        Expr::Array { elems, .. } | Expr::Tuple { elems, .. } | Expr::SetLit { elems, .. } => {
            for e in elems {
                f(e);
            }
        }
        Expr::Struct { fields, .. } => {
            for init in fields {
                f(&init.value);
            }
        }
        Expr::MapLit { entries, .. } => {
            for (k, v) in entries {
                f(k);
                f(v);
            }
        }
        Expr::If { .. }
        | Expr::Match { .. }
        | Expr::Lambda { .. }
        | Expr::Int { .. }
        | Expr::Float { .. }
        | Expr::Decimal { .. }
        | Expr::Bool { .. }
        | Expr::Name { .. }
        | Expr::FuncRef { .. }
        | Expr::ConstRef { .. }
        | Expr::Error { .. } => {}
    }
}

/// The name a built-in type's trait methods are registered under (v0.29),
/// `money` included (v0.46).
fn builtin_name(ty: &Type) -> Option<&'static str> {
    match ty {
        Type::Int => Some("int"),
        Type::Float => Some("float"),
        Type::String => Some("string"),
        Type::Bool => Some("bool"),
        Type::Money(_) => Some("money"),
        Type::Date => Some("date"),
        _ => None,
    }
}

// ---------------------------------------------------------------- completion

fn completions_here(
    path: &str,
    source: &str,
    line: u32,
    column: u32,
    open: &[(String, String)],
) -> Vec<Completion> {
    // Line and column 0 are not positions: both count from 1.
    let (Some(line_index), Some(column_index)) = (line.checked_sub(1), column.checked_sub(1))
    else {
        return Vec::new();
    };
    let Some(text) = LineIndex::new(source).line(line_index + 1) else {
        return Vec::new();
    };
    let chars: Vec<char> = text.chars().collect();
    let cursor = (column_index as usize).min(chars.len());
    let mut start = cursor;
    while start > 0 && is_ident(chars[start - 1]) {
        start -= 1;
    }
    let prefix: String = chars[start..cursor].iter().collect();
    // `@allow(...)` (v0.52) is read from the line itself, so it completes
    // before the declaration parses.
    let before: String = chars[..start].iter().collect();
    if let Some(found) = allow_completions(&before) {
        return found
            .into_iter()
            .filter(|c| c.label.starts_with(&prefix))
            .collect();
    }
    // Inside `money[` (v0.75): the codes of the currency table, read from
    // the line itself, since the type is not closed yet. Nothing else may
    // stand there, so nothing else is offered.
    if before.trim_end().ends_with("money[") && !before.trim_end().ends_with("].money[") {
        let word_before = before.trim_end().trim_end_matches("money[");
        let own_word = !word_before.chars().next_back().is_some_and(is_ident);
        if own_word {
            return crate::money::CURRENCIES
                .iter()
                .filter(|currency| currency.code.starts_with(&prefix))
                .map(|currency| Completion {
                    label: currency.code.to_string(),
                    kind: CompletionKind::Constant,
                    detail: match currency.places {
                        0 => "currency, no minor unit".to_string(),
                        places => format!("currency, {places} places"),
                    },
                    note: None,
                })
                .collect();
        }
    }
    // Where a contract clause may start (v0.74), its words, read from the
    // lines above: the clause is not written yet, so nothing parses.
    if before.trim().is_empty() {
        let found: Vec<Completion> = contract_completions(source, line)
            .into_iter()
            .filter(|c| c.label.starts_with(&prefix))
            .collect();
        if !found.is_empty() {
            return found;
        }
    }
    // Inside the list of an import (v0.60): the `pub` items of its file,
    // from a copy of the source whose line ends before the list.
    if let Some((path_text, head)) = import_list_before(&chars[..start]) {
        let cut = end_line_at(source, line, 0, &head);
        let Some(cx) = Analysis::open(path, &cut, open) else {
            return Vec::new();
        };
        return cx
            .list_members(&path_text, line)
            .into_iter()
            .filter(|c| c.label.starts_with(&prefix))
            .collect();
    }
    // One dot is a member; two are `..base` (v0.41) or a range (v0.28),
    // after which comes a name.
    let after_dot = start > 0 && chars[start - 1] == '.' && (start < 2 || chars[start - 2] != '.');
    // `p.` alone does not parse: complete as if a name followed the dot.
    let mut cx = if after_dot && prefix.is_empty() {
        None
    } else {
        Analysis::open(path, source, open)
    };
    if cx.is_none() {
        let patched = insert_at(source, line, cursor, PLACEHOLDER);
        cx = Analysis::open(path, &patched, open);
    }
    // A call, index, or array not closed yet, as in `map(&points, Point.`
    // (v0.54), also when it was opened on an earlier line (v0.57): complete
    // in a copy whose line ends at the cursor with what closes them.
    if cx.is_none() {
        if let Some(close) = brackets::scan(source, line, cursor).closers(line) {
            let name = if after_dot && prefix.is_empty() {
                PLACEHOLDER
            } else {
                ""
            };
            let repaired = end_line_at(source, line, cursor, &format!("{name}{close}"));
            cx = Analysis::open(path, &repaired, open);
        }
    }
    let Some(cx) = cx else {
        return Vec::new();
    };
    let at = Pos::new(line, start as u32 + 1);
    let all = if after_dot {
        // `alias.` (v0.53): what the alias reaches.
        match alias_before(&chars, start - 1).and_then(|alias| cx.alias_members(&alias, at)) {
            Some(members) => members,
            None => cx.members_at(at),
        }
    } else {
        cx.names_at(at)
    };
    let mut seen = std::collections::HashSet::new();
    all.into_iter()
        .filter(|c| c.label.starts_with(&prefix) && c.label != PLACEHOLDER)
        .filter(|c| seen.insert(c.label.clone()))
        .collect()
}

/// The contract words that may start line `line` (v0.74), judged from the
/// code lines above it: `requires` and `ensures` after a function's header
/// whose body has not opened, or after another clause of one; `invariant`
/// after a field or an invariant of a struct. Nothing anywhere else.
fn contract_completions(source: &str, line: u32) -> Vec<Completion> {
    let lines: Vec<&str> = crate::lines::lines(source).collect();
    let code = |text: &str| -> String {
        let text = text.split("//").next().unwrap_or("");
        text.trim().to_string()
    };
    let word = |index: usize| {
        let (label, detail) = CONTRACT_WORDS[index];
        completion(label, CompletionKind::Keyword, detail.to_string())
    };
    // The code lines above, nearest first.
    let above: Vec<String> = lines
        .iter()
        .take(line.saturating_sub(1) as usize)
        .rev()
        .map(|text| code(text))
        .filter(|text| !text.is_empty())
        .collect();
    let Some(last) = above.first() else {
        return Vec::new();
    };
    // `requires := 1` and `ensures = ensures + x` are a local of that name.
    let clause = |text: &str, word: &str| {
        text.strip_prefix(word)
            .is_some_and(|rest| rest.starts_with(' ') && !rest.trim_start().starts_with([':', '=']))
    };
    // After a header that ends with its return type, or a clause of one.
    // A header is a name, perhaps with type parameters, and its
    // parameters: `f: fn(int) -> int := g` in a body is not one.
    let header = |text: &str| {
        let text = text.strip_prefix("pub ").unwrap_or(text);
        let name = text.split(['(', '[']).next().unwrap_or("");
        !name.is_empty()
            && name.chars().all(is_ident)
            && text.contains(") -> ")
            && !text.contains(":=")
            && !text.ends_with('{')
            && !text.ends_with('}')
    };
    if clause(last, "requires") || clause(last, "ensures") || header(last) {
        return vec![word(0), word(1)];
    }
    // Inside a struct: after its last field, or one of its invariants.
    let field = |text: &str| {
        text.split_once(':')
            .is_some_and(|(name, _)| !name.is_empty() && name.chars().all(is_ident))
            && !text.ends_with(',')
    };
    if clause(last, "invariant") || field(last) {
        for text in &above {
            if text.ends_with('}') {
                break;
            }
            let opens = text.ends_with('{');
            let head = text.strip_prefix("pub ").unwrap_or(text);
            if opens && head.starts_with("struct ") {
                return vec![word(2)];
            }
            if opens {
                break;
            }
        }
    }
    Vec::new()
}

/// Inside the list of an import on this line, where a name goes (v0.60):
/// `import "geo/shapes.sfr" (` or `(area, ` before the cursor, with `pub`
/// and an alias allowed, but not right after `as`. The path, and the
/// import without its list and its `pub`, which loads without them.
fn import_list_before(before: &[char]) -> Option<(String, String)> {
    let text: String = before.iter().collect();
    let rest = text.trim_start();
    let rest = rest.strip_prefix("pub ").map_or(rest, str::trim_start);
    let rest = rest.strip_prefix("import")?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let close = rest.find('"')?;
    let path = &rest[..close];
    let after = &rest[close + 1..];
    let paren = after.find('(')?;
    let head = after[..paren].trim();
    let alias_ok = head.is_empty()
        || head
            .strip_prefix("as ")
            .is_some_and(|alias| alias.trim().chars().all(is_ident));
    let inside = &after[paren + 1..];
    if !alias_ok || inside.contains(')') {
        return None;
    }
    let last = inside.rsplit(',').next().unwrap_or("").trim();
    if !last.is_empty() {
        return None;
    }
    let head = format!("import \"{path}\" {head}");
    Some((path.to_string(), head))
}

/// The name before the dot at `dot`, when nothing but space comes before
/// it: `shapes.`, but not `p.shapes.`.
fn alias_before(chars: &[char], dot: usize) -> Option<String> {
    let mut start = dot;
    while start > 0 && is_ident(chars[start - 1]) {
        start -= 1;
    }
    if start == dot || (start > 0 && chars[start - 1] == '.') {
        return None;
    }
    Some(chars[start..dot].iter().collect())
}

/// After `@` at the start of a line, `allow`; inside `@allow(`, the two
/// capabilities (v0.52). `None` anywhere else.
fn allow_completions(before: &str) -> Option<Vec<Completion>> {
    let text = before.trim_start();
    if text == "@" {
        return Some(vec![completion(
            "allow",
            CompletionKind::Keyword,
            "@allow(read), @allow(write: \"dir/\"), or @allow(env: \"NAME\"): what this file uses"
                .into(),
        )]);
    }
    let inside = text
        .strip_prefix('@')?
        .trim_start()
        .strip_prefix("allow")?
        .trim_start()
        .strip_prefix('(')?;
    if !inside.trim().is_empty() {
        return None;
    }
    Some(
        AllowKind::WRITTEN
            .into_iter()
            .map(|kind| {
                completion(
                    kind.name(),
                    CompletionKind::Keyword,
                    match kind {
                        AllowKind::DbRead => {
                            "`: \"shop\"`: this file reads the database `shop`".into()
                        }
                        AllowKind::DbWrite => {
                            "`: \"shop\"`: this file reads and changes the database `shop`".into()
                        }
                        kind => format!("lets this file call `{}`", kind.function()),
                    },
                )
            })
            .collect(),
    )
}

/// `source` with `text` inserted at scalar `index` of line `line`, before
/// the line's break.
fn insert_at(source: &str, line: u32, index: usize, text: &str) -> String {
    let column = u32::try_from(index).unwrap_or(u32::MAX).saturating_add(1);
    let Some(at) = LineIndex::new(source).offset(Pos::new(line, column)) else {
        return source.to_string();
    };
    let mut out = String::with_capacity(source.len() + text.len());
    out.push_str(&source[..at]);
    out.push_str(text);
    out.push_str(&source[at..]);
    out
}

/// `source` with line `line` cut at scalar `index` and ended with `text`.
fn end_line_at(source: &str, line: u32, index: usize, text: &str) -> String {
    let column = u32::try_from(index).unwrap_or(u32::MAX).saturating_add(1);
    let Some(at) = LineIndex::new(source).offset(Pos::new(line, column)) else {
        return source.to_string();
    };
    let end = source[at..]
        .find(['\n', '\r'])
        .map_or(source.len(), |n| at + n);
    format!("{}{text}{}", &source[..at], &source[end..])
}

fn completion(label: &str, kind: CompletionKind, detail: String) -> Completion {
    Completion {
        label: label.to_string(),
        kind,
        detail,
        note: None,
    }
}

impl Analysis {
    /// The completion of what is declared at `name`, with its doc comment
    /// (v0.94).
    fn noted(&self, name: Span, mut completion: Completion) -> Completion {
        completion.note = self.map.docs().of(name).map(Doc::quoted);
        completion
    }

    /// Locals first, then the program's items, import aliases, built-ins,
    /// and keywords. The items of a file imported only with an alias are
    /// offered in that file alone; elsewhere, after its alias (v0.53).
    fn names_at(&self, pos: Pos) -> Vec<Completion> {
        let mut out: Vec<Completion> = self
            .bindings_at(pos)
            .into_iter()
            .rev()
            .map(|b| completion(&b.name, CompletionKind::Variable, b.detail()))
            .collect();
        let ns = self.map.namespaces();
        for item in &self.program.items {
            let Some((name, at)) = item_name(item) else {
                continue;
            };
            if let Some(label) = ns.visible_name(name, at, pos) {
                out.extend(self.item_completion(item, label));
            }
        }
        // The names import lists bring in (v0.60), as the file writes them.
        for (local, internal, _) in ns.imported_at(pos) {
            let item = self
                .program
                .items
                .iter()
                .find(|item| item_name(item).is_some_and(|(n, _)| n == internal));
            if let Some(found) = item.and_then(|item| self.item_completion(item, local)) {
                out.push(found);
            }
        }
        for (alias, path) in ns.aliases_at(pos) {
            out.push(completion(
                alias,
                CompletionKind::Module,
                format!("import \"{path}\""),
            ));
        }
        for builtin in Builtin::all().filter(|b| !b.is_map() && !b.is_set()) {
            out.push(completion(
                builtin.name(),
                CompletionKind::Function,
                "built-in".into(),
            ));
        }
        for word in KEYWORDS.iter().chain(CONTEXTUAL) {
            out.push(completion(word, CompletionKind::Keyword, String::new()));
        }
        out
    }

    /// The completion for a top-level item, under `label`.
    fn item_completion(&self, item: &Item, label: &str) -> Option<Completion> {
        let (kind, detail, name) = match item {
            Item::Function(f) => (CompletionKind::Function, function_signature(f), f.name_span),
            Item::Struct(s) => (CompletionKind::Struct, "struct".into(), s.name_span),
            Item::Enum(e) => (CompletionKind::Enum, "enum".into(), e.name_span),
            Item::Trait(t) => (CompletionKind::Trait, "trait".into(), t.name_span),
            Item::Const(c) => (CompletionKind::Constant, self.const_type(c), c.name_span),
            _ => return None,
        };
        Some(self.noted(name, completion(label, kind, detail)))
    }

    /// Inside the list of the import of `path` on line `line` of this file
    /// (v0.60): the `pub` items of the file it loads.
    fn list_members(&self, path: &str, line: u32) -> Vec<Completion> {
        let ns = self.map.namespaces();
        let Some(list) = ns
            .imports_at(Pos::new(line, 1))
            .iter()
            .find(|list| list.path == path && list.span.start.line == line)
        else {
            return Vec::new();
        };
        ns.list_members(list)
            .into_iter()
            .filter_map(|member| {
                let item = self
                    .program
                    .items
                    .iter()
                    .find(|item| item_name(item).is_some_and(|(n, _)| n == member.internal))?;
                self.item_completion(item, &member.name)
            })
            .collect()
    }

    /// After `alias.` (v0.53): the `pub` items of the file it names, or
    /// `None` when `alias` is not an import alias at `pos`.
    fn alias_members(&self, alias: &str, pos: Pos) -> Option<Vec<Completion>> {
        let members = self.map.namespaces().alias_members(alias, pos)?;
        Some(
            members
                .into_iter()
                .filter_map(|member| {
                    let item =
                        self.program.items.iter().find(|item| {
                            item_name(item).is_some_and(|(n, _)| n == member.internal)
                        })?;
                    self.item_completion(item, &member.name)
                })
                .collect(),
        )
    }

    /// A constant's type: as written, or as the type pass found it.
    fn const_type(&self, c: &ConstDecl) -> String {
        match &c.ty {
            Some(ty) => ty.to_string(),
            None => match self.types.get(&c.init.span()) {
                Some(ty) if *ty != Type::Error => ty.to_string(),
                _ => String::new(),
            },
        }
    }

    /// After `recv.`: the variants and functions of a type named `recv`,
    /// or the fields and methods of the value's type. Also after a dot in
    /// the target of an assignment, `p.x = ...`.
    fn members_at(&self, pos: Pos) -> Vec<Completion> {
        let mut recv = None;
        let mut place = None;
        visit_program(&self.program, &mut |node| {
            if recv.is_some() || place.is_some() {
                return;
            }
            match node {
                Node::Expr(Expr::Field {
                    recv: r,
                    field_span,
                    ..
                }) if contains(*field_span, pos) => recv = Some(r.as_ref()),
                Node::Place {
                    name,
                    name_span,
                    path,
                } => {
                    let at = path.iter().position(
                        |step| matches!(step, Step::Field { span, .. } if contains(*span, pos)),
                    );
                    if let Some(at) = at {
                        place = Some(self.place_type(name, name_span, &path[..at]));
                    }
                }
                _ => {}
            }
        });
        if let Some(ty) = place {
            return ty.map_or_else(Vec::new, |ty| self.members_of(&ty, pos));
        }
        let Some(recv) = recv else {
            return Vec::new();
        };
        if let Some(name) = self.type_named(recv) {
            let mut out = self.variants_of(name);
            out.extend(self.functions_of(name, true));
            return out;
        }
        match self.types.get(&recv.span()) {
            Some(ty) => self.members_of(ty, pos),
            None => Vec::new(),
        }
    }

    /// The fields and methods of a value of type `ty` at `pos`. For an
    /// array, a string, a number, or `money`, which have no fields, then
    /// the built-ins that can be written as its methods (v0.72),
    /// `xs.push(v)`, each with the call it stands for. A declared method
    /// of the same name comes first and is the one kept.
    fn members_of(&self, ty: &Type, pos: Pos) -> Vec<Completion> {
        let mut out = self.declared_members_of(ty, pos);
        if !matches!(
            ty.referent(),
            Type::Array(_)
                | Type::String
                | Type::Int
                | Type::Float
                | Type::Decimal
                | Type::Money(_)
                // v0.76: `s.mask(4)`.
                | Type::Secret(_)
        ) {
            return out;
        }
        let declared: Vec<&str> = self
            .program
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Function(f) => Some(f.name.as_str()),
                Item::Struct(s) => Some(s.name.as_str()),
                Item::Enum(e) => Some(e.name.as_str()),
                _ => None,
            })
            .collect();
        let value = ty.referent();
        for builtin in Builtin::all() {
            let name = builtin.name();
            if !crate::types::builtin_is_method_of(builtin, value) || declared.contains(&name) {
                continue;
            }
            // The receiver as the built-in takes it.
            let first = if builtin.reads_only() {
                value.clone()
            } else {
                Type::RefMut(Box::new(value.clone()))
            };
            let (params, ret) = crate::types::builtin_signature(builtin, &[Some(first)], false);
            let params: Vec<String> = params
                .iter()
                .map(|(name, ty)| format!("{name}: {ty}"))
                .collect();
            out.push(completion(
                name,
                CompletionKind::Method,
                format!("{name}({}) -> {ret}", params.join(", ")),
            ));
        }
        out
    }

    /// The fields and declared methods of a value of type `ty` at `pos`.
    fn declared_members_of(&self, ty: &Type, pos: Pos) -> Vec<Completion> {
        match ty.referent() {
            Type::Map(..) => Builtin::all()
                .filter_map(|b| b.name().strip_prefix("Map."))
                .map(|m| completion(m, CompletionKind::Method, "map method".into()))
                .collect(),
            Type::Set(_) => Builtin::all()
                .filter_map(|b| b.name().strip_prefix("Set."))
                .map(|m| completion(m, CompletionKind::Method, "set method".into()))
                .collect(),
            Type::Tuple(elems) => elems
                .iter()
                .enumerate()
                .map(|(i, t)| completion(&i.to_string(), CompletionKind::Field, t.to_string()))
                .collect(),
            // `r.start`, `r.end`, `r.step` (v0.58).
            Type::Range => RANGE_FIELDS
                .iter()
                .map(|f| completion(f, CompletionKind::Field, Type::Int.to_string()))
                .collect(),
            Type::Param(param) => {
                let mut out = Vec::new();
                for name in self.bounds_at(param, pos) {
                    if let Some(decl) = self.trait_decl(name) {
                        out.extend(self.trait_methods(decl));
                    }
                }
                out
            }
            // The methods of a `dyn`'s traits (v0.56).
            Type::Dyn(traits) => {
                let mut out = Vec::new();
                for name in traits {
                    if let Some(decl) = self.trait_decl(name) {
                        out.extend(self.trait_methods(decl));
                    }
                }
                out
            }
            other => {
                let name = match type_name(other) {
                    Some(name) => name,
                    None => match builtin_name(other) {
                        Some(name) => name,
                        None => return Vec::new(),
                    },
                };
                let mut out = self.fields_of(name);
                out.extend(self.functions_of(name, false));
                out
            }
        }
    }

    fn trait_methods(&self, decl: &TraitDecl) -> Vec<Completion> {
        let method = |m: &TraitMethod| {
            let head = signature(&m.name, &[], &[], &m.params, &m.ret);
            let completion = completion(&m.name, CompletionKind::Method, head);
            self.noted(m.name_span, completion)
        };
        decl.methods.iter().map(method).collect()
    }

    fn variants_of(&self, enum_name: &str) -> Vec<Completion> {
        let mut out = Vec::new();
        for item in &self.program.items {
            if let Item::Enum(e) = item {
                if e.name == enum_name {
                    for v in &e.variants {
                        out.push(self.noted(
                            v.name_span,
                            completion(&v.name, CompletionKind::Variant, variant_text(&e.name, v)),
                        ));
                    }
                }
            }
        }
        out
    }

    fn fields_of(&self, struct_name: &str) -> Vec<Completion> {
        let mut out = Vec::new();
        for item in &self.program.items {
            if let Item::Struct(s) = item {
                if s.name == struct_name {
                    for f in &s.fields {
                        out.push(self.noted(
                            f.name_span,
                            completion(&f.name, CompletionKind::Field, f.ty.to_string()),
                        ));
                    }
                }
            }
        }
        out
    }

    /// The `impl` functions of a type, with the default methods of the
    /// traits it implements. Methods only, unless `all`.
    fn functions_of(&self, type_name: &str, all: bool) -> Vec<Completion> {
        let mut out = Vec::new();
        let mut traits = Vec::new();
        for item in &self.program.items {
            if let Item::Impl(block) = item {
                if block.type_name != type_name {
                    continue;
                }
                for f in &block.methods {
                    let is_method = f.params.first().is_some_and(|p| p.name == "self");
                    if is_method || all {
                        let kind = if is_method {
                            CompletionKind::Method
                        } else {
                            CompletionKind::Function
                        };
                        out.push(self.noted(
                            f.name_span,
                            completion(&f.name, kind, function_signature(f)),
                        ));
                    }
                }
                if let Some((trait_name, _)) = &block.trait_name {
                    traits.push(trait_name.clone());
                }
            }
        }
        for t in traits {
            if let Some(decl) = self.trait_decl(&t) {
                out.extend(self.trait_methods(decl));
            }
        }
        out
    }
}

// ---------------------------------------------------------------- symbols

fn signature(
    name: &str,
    type_params: &[(String, Span)],
    bounds: &[Bound],
    params: &[Param],
    ret: &Type,
) -> String {
    let mut out = name.to_string();
    if !type_params.is_empty() {
        let shown: Vec<String> = type_params
            .iter()
            .map(|(p, _)| {
                let traits: Vec<&str> = bounds
                    .iter()
                    .filter(|b| b.param == *p)
                    .map(|b| b.trait_name.as_str())
                    .collect();
                if traits.is_empty() {
                    p.clone()
                } else {
                    format!("{p}: {}", traits.join(" + "))
                }
            })
            .collect();
        out.push_str(&format!("[{}]", shown.join(", ")));
    }
    let params: Vec<String> = params
        .iter()
        .map(|p| format!("{}: {}", p.name, p.ty))
        .collect();
    out.push_str(&format!("({}){}", params.join(", "), ret.arrow()));
    out
}

/// A function's signature, under the name it was declared with.
pub(crate) fn function_signature(f: &Function) -> String {
    signature(
        declared_name(&f.name),
        &f.type_params,
        &f.bounds,
        &f.params,
        &f.ret,
    )
}

/// A top-level item's name in the program, and where it is declared.
fn item_name(item: &Item) -> Option<(&str, Pos)> {
    match item {
        Item::Function(f) => Some((&f.name, f.name_span.start)),
        Item::Struct(s) => Some((&s.name, s.name_span.start)),
        Item::Enum(e) => Some((&e.name, e.name_span.start)),
        Item::Trait(t) => Some((&t.name, t.name_span.start)),
        Item::Const(c) => Some((&c.name, c.name_span.start)),
        _ => None,
    }
}

fn variant_text(enum_name: &str, v: &VariantDecl) -> String {
    if v.fields.is_empty() {
        return format!("{enum_name}.{}", v.name);
    }
    let fields: Vec<String> = v
        .fields
        .iter()
        .map(|f| format!("{}: {}", f.name, f.ty))
        .collect();
    format!("{enum_name}.{}({})", v.name, fields.join(", "))
}

fn method_symbol(f: &Function) -> Symbol {
    let is_method = f.params.first().is_some_and(|p| p.name == "self");
    Symbol {
        name: f.name.clone(),
        kind: if is_method {
            SymbolKind::Method
        } else {
            SymbolKind::Function
        },
        span: f.span,
        name_span: f.name_span,
        detail: Some(function_signature(f)),
        children: Vec::new(),
    }
}

fn item_symbol(item: &Item) -> Option<Symbol> {
    let symbol = match item {
        Item::Function(f) => Symbol {
            kind: SymbolKind::Function,
            ..method_symbol(f)
        },
        Item::Struct(s) => Symbol {
            name: s.name.clone(),
            kind: SymbolKind::Struct,
            span: s.span,
            name_span: s.name_span,
            detail: None,
            children: s
                .fields
                .iter()
                .map(|f| Symbol {
                    name: f.name.clone(),
                    kind: SymbolKind::Field,
                    span: f.span,
                    name_span: f.name_span,
                    detail: Some(f.ty.to_string()),
                    children: Vec::new(),
                })
                .collect(),
        },
        Item::Enum(e) => Symbol {
            name: e.name.clone(),
            kind: SymbolKind::Enum,
            span: e.span,
            name_span: e.name_span,
            detail: None,
            children: e
                .variants
                .iter()
                .map(|v| Symbol {
                    name: v.name.clone(),
                    kind: SymbolKind::Variant,
                    span: v.span,
                    name_span: v.name_span,
                    detail: Some(variant_text(&e.name, v)),
                    children: Vec::new(),
                })
                .collect(),
        },
        Item::Trait(t) => Symbol {
            name: t.name.clone(),
            kind: SymbolKind::Trait,
            span: t.span,
            name_span: t.name_span,
            detail: None,
            children: t
                .methods
                .iter()
                .map(|m| Symbol {
                    name: m.name.clone(),
                    kind: SymbolKind::Method,
                    span: m.span,
                    name_span: m.name_span,
                    detail: Some(signature(&m.name, &[], &[], &m.params, &m.ret)),
                    children: Vec::new(),
                })
                .collect(),
        },
        Item::Impl(block) => Symbol {
            name: match &block.trait_name {
                Some((t, _)) => format!("impl {t} for {}", block.type_name),
                None => format!("impl {}", block.type_name),
            },
            kind: SymbolKind::Impl,
            span: block.span,
            name_span: block.type_span,
            detail: None,
            children: block.methods.iter().map(method_symbol).collect(),
        },
        Item::Main(m) => Symbol {
            name: "main".into(),
            kind: SymbolKind::Main,
            span: Span::new(m.span.start, m.body.span.end),
            name_span: m.span,
            detail: None,
            children: Vec::new(),
        },
        Item::Test(t) => Symbol {
            name: format!("test \"{}\"", t.name),
            kind: SymbolKind::Test,
            span: Span::new(t.span.start, t.body.span.end),
            name_span: t.name_span,
            detail: None,
            children: Vec::new(),
        },
        Item::Const(c) => Symbol {
            name: c.name.clone(),
            kind: SymbolKind::Constant,
            span: c.span,
            name_span: c.name_span,
            detail: c.ty.as_ref().map(Type::to_string),
            children: Vec::new(),
        },
        Item::Import(_) | Item::Allow(_) => return None,
    };
    Some(symbol)
}
