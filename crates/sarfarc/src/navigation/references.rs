//! Find references and rename (v0.43), for `sarfar lsp`.
//!
//! **References.** The references of a declaration are exactly the places
//! whose definition ([`definition_at`](super::definition_at)) is that
//! declaration: every name token of the searched files, interpolations
//! included, is resolved the way go to definition resolves it, and kept
//! when it lands there. Comments and the text of strings hold no name
//! tokens, so they are never found, and never edited. One place counts
//! without going there: a `field` alone in a later alternative of an
//! or-pattern (v0.42), as `Ring(r)` in `Circle(r) | Ring(r)`, goes to
//! `Ring`'s field, and also binds the local the first alternative
//! declares, so it is a reference of both.
//!
//! **Searched files.** The program of the open file: the file itself and
//! every file it imports, directly or not. Then, unless the declaration is a
//! local or a parameter, the program of each other open file (`open`) that
//! contains the file the declaration is in (for the prelude, the open
//! file), with every file that program imports: so the open files that
//! import the file are searched too, and the files they import. Open files
//! are read from the text the editor holds, others from disk. A file that
//! is neither open nor imported by an open file is not searched, and
//! neither is a program that does not parse.
//!
//! **Rename** edits every reference and the declaration. A trait's method is
//! renamed together with that method in every `impl` of the trait, so the
//! impls still match the trait. `Circle(r)` in a pattern binds a local named
//! like the field: renaming the field writes `Circle(radius: r)`, renaming
//! the local `Circle(r: radius)`, in every alternative that binds it. In
//! `Some(d)` (v0.81) `d` is the local alone, and only it is renamed.
//! A rename is refused when:
//!
//! - the cursor is not on a name in code; or the name is `self`, a built-in,
//!   declared in the prelude, or not declared by the program;
//! - the new name is not a name (ASCII letters, digits, and `_`, not
//!   starting with a digit), is a keyword, or is `self` or `Self`;
//! - a program that must be searched does not parse;
//! - the renamed program would declare a name twice in one scope or
//!   namespace, as the type checker reports it (`SFR-E0007`);
//! - a use of the old or the new name would then mean another declaration:
//!   a use captured by a declaration of the new name in scope there, a use
//!   of the new name captured by the renamed declaration, or a built-in
//!   hidden by a function of its name;
//! - or the renamed program would have a type error it does not have now.
//!
//! The last three are found by renaming in memory, loading the renamed
//! program, and comparing.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use super::{ident_starts_at, visit_program, word_at, Analysis, Location, Node, Word};
use crate::ast::{Item, Pattern};
use crate::builtins::Builtin;
use crate::diagnostics::{Diagnostic, ErrorId};
use crate::lexer::{lex, lex_at, StringPiece, Token, TokenKind};
use crate::lines::LineIndex;
use crate::prelude::in_prelude;
use crate::run_options::Imports;
use crate::sources;
use crate::span::{Pos, Span};

/// One change of a rename: `new_text` in place of `span` in `file`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    pub file: String,
    pub span: Span,
    pub new_text: String,
}

/// The file name the prelude's declarations are kept under. Nothing in it
/// is ever reported.
const PRELUDE: &str = "<prelude>";

/// Every use of the symbol at `line`, `column` (1-based, scalars) of the
/// open file, and its declaration when `include_declaration` is set. `open`
/// holds the other files the editor has open, as (path, text). See the
/// module documentation for which files are searched. Sorted by file (the
/// open file first) and position; nothing when the program does not parse.
pub fn references_at(
    path: &str,
    source: &str,
    line: u32,
    column: u32,
    include_declaration: bool,
    open: &[(String, String)],
) -> Vec<Location> {
    references_at_with(
        path,
        source,
        line,
        column,
        include_declaration,
        open,
        &Imports::FileDir,
    )
}

/// [`references_at`] with the open file's imports read as `imports` says
/// (v0.57), for `sarfar mcp`. The other open files' programs are read as
/// for `references_at`: each one's imports from its own directory and
/// confined to it, so an open file inside a directory never makes the
/// search read outside that directory.
pub fn references_at_with(
    path: &str,
    source: &str,
    line: u32,
    column: u32,
    include_declaration: bool,
    open: &[(String, String)],
    imports: &Imports,
) -> Vec<Location> {
    crate::on_compiler_stack(
        || match Search::start(path, source, line, column, open, imports) {
            Ok(search) => search.references(include_declaration),
            Err(_) => Vec::new(),
        },
    )
}

/// The name at `line`, `column` and its span, when it names something that
/// can be renamed; otherwise why not.
pub fn prepare_rename_at(
    path: &str,
    source: &str,
    line: u32,
    column: u32,
) -> Result<(Span, String), String> {
    prepare_rename_at_open(path, source, line, column, &[])
}

/// [`prepare_rename_at`] with the editor's other open files (v0.47), as
/// for [`references_at`]: an imported file is read from its buffer, saved
/// or not.
pub fn prepare_rename_at_open(
    path: &str,
    source: &str,
    line: u32,
    column: u32,
    open: &[(String, String)],
) -> Result<(Span, String), String> {
    crate::on_compiler_stack(|| {
        let search = Search::start(path, source, line, column, open, &Imports::FileDir)?;
        search.renamable()?;
        Ok((search.word_span(), search.word.text.clone()))
    })
}

/// The edits that rename the symbol at `line`, `column` to `new_name` in
/// every searched file, or why it cannot be renamed. `open` is as for
/// [`references_at`]. Renaming to the same name gives no edits.
pub fn rename_at(
    path: &str,
    source: &str,
    line: u32,
    column: u32,
    new_name: &str,
    open: &[(String, String)],
) -> Result<Vec<TextEdit>, String> {
    crate::on_compiler_stack(|| {
        let search = Search::start(path, source, line, column, open, &Imports::FileDir)?;
        let decl = search.renamable()?;
        check_name(new_name)?;
        if new_name == search.word.text {
            return Ok(Vec::new());
        }
        search.rename(decl, new_name)
    })
}

/// The new name must be a name, and not one the language keeps.
fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("the new name is empty, which is not a valid name".into());
    }
    let valid = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !valid {
        return Err(format!(
            "`{name}` is not a valid name: a name starts with a letter or `_` and has only ASCII letters, digits, and `_`"
        ));
    }
    if is_keyword(name) {
        return Err(format!(
            "`{name}` is a keyword and cannot be used as a name"
        ));
    }
    match name {
        "self" => Err("`self` is reserved for a method's receiver".into()),
        "Self" => Err("`Self` is reserved for the type that implements a trait".into()),
        _ => Ok(()),
    }
}

/// Whether a field may have the name `name`.
pub(crate) fn is_field_name(name: &str) -> bool {
    check_name(name).is_ok()
}

/// True when the lexer does not read `word` as a name.
fn is_keyword(word: &str) -> bool {
    !matches!(
        lex("<name>", word).tokens.first().map(|t| &t.kind),
        Some(TokenKind::Ident(_))
    )
}

/// A built-in function, or a method of a built-in type such as `Map`.
fn is_builtin(name: &str) -> bool {
    Builtin::all().any(|b| b.name().rsplit('.').next() == Some(name))
}

// ---------------------------------------------------------------- files

/// The files the editor has open, by resolved path, each with the name
/// the caller gave it and its text. A file has one name in every result.
#[derive(Clone)]
struct Files {
    open: HashMap<PathBuf, (String, String)>,
}

/// The key a file is known by, also when it is not on disk (v0.47).
fn resolved(path: &str) -> PathBuf {
    sources::resolve(Path::new(path))
}

impl Files {
    fn new(path: &str, source: &str, open: &[(String, String)]) -> Files {
        let mut files = Files {
            open: HashMap::new(),
        };
        for (other, text) in open {
            files.set(other, text.clone());
        }
        files.set(path, source.to_string());
        files
    }

    fn set(&mut self, name: &str, text: String) {
        self.open.insert(resolved(name), (name.to_string(), text));
    }

    /// The text of an open file, by its resolved path.
    fn text(&self, path: &Path) -> Option<String> {
        self.open.get(path).map(|(_, text)| text.clone())
    }

    /// The caller's name for an open file, or the path as loaded.
    fn name(&self, path: &str) -> String {
        self.open
            .get(&resolved(path))
            .map_or_else(|| path.to_string(), |(name, _)| name.clone())
    }
}

/// One loaded program, with its files under the names the caller knows.
struct Unit {
    cx: Analysis,
    diagnostics: Vec<Diagnostic>,
    /// Name, text, and the line its first line is in the program, in load
    /// order: the program's own file first.
    files: Vec<(String, String, u32)>,
    /// Each file's name by the path it was loaded from.
    names: HashMap<String, String>,
}

impl Unit {
    fn load(path: &str, source: &str, files: &Files) -> Option<Unit> {
        Unit::load_in(path, source, files, &Imports::FileDir)
    }

    /// [`Unit::load`] with imports read as `imports` says (v0.57).
    fn load_in(path: &str, source: &str, files: &Files, imports: &Imports) -> Option<Unit> {
        let (cx, diagnostics) = Analysis::load_in(path, source, imports, &|p| files.text(p))?;
        let mut names = HashMap::new();
        let mut listed = Vec::new();
        for (file, text, first_line) in cx.map.files() {
            let name = files.name(file);
            names.insert(file.to_string(), name.clone());
            listed.push((name, text.to_string(), first_line));
        }
        Some(Unit {
            cx,
            diagnostics,
            files: listed,
            names,
        })
    }

    fn has_file(&self, name: &str) -> bool {
        self.files.iter().any(|(file, _, _)| file == name)
    }

    /// A span of the program as a file name and that file's own lines.
    /// The prelude's spans are kept as they are, under [`PRELUDE`].
    fn place(&self, span: Span) -> Location {
        match self.cx.map.locate(span) {
            Some((file, span)) => Location {
                file: self.names.get(&file).cloned().unwrap_or(file),
                span,
            },
            None => Location {
                file: PRELUDE.to_string(),
                span,
            },
        }
    }

    /// The declaration the name `text` at `pos` of the program stands for:
    /// what go to definition finds there.
    fn meaning(&self, text: &str, pos: Pos) -> Option<Location> {
        let word = Word {
            text: text.to_string(),
            start: pos,
        };
        self.cx.resolve(&word).map(|span| self.place(span))
    }

    /// Like [`Unit::meaning`], at a position in a file's own lines.
    fn meaning_in(&self, file: &str, text: &str, pos: Pos) -> Option<Location> {
        let (_, _, first_line) = self.files.iter().find(|(name, _, _)| name == file)?;
        self.meaning(text, Pos::new(first_line + pos.line - 1, pos.column))
    }

    /// Every name token spelled as one of `names`, in interpolations too,
    /// with its span in the program.
    fn tokens(&self, names: &[&str]) -> Vec<(String, Span)> {
        let mut out = Vec::new();
        for (name, text, first_line) in &self.files {
            collect(&lex_at(name, text, *first_line).tokens, names, &mut out);
        }
        out
    }

    /// The `field` patterns that bind a local named like the field, each
    /// with that local's declaration. In an or-pattern (v0.42) that is
    /// where the first alternative binds the name, also for a `field` in
    /// another alternative.
    fn shorthands(&self) -> Vec<(Location, Option<Location>)> {
        let mut spans = Vec::new();
        visit_program(&self.cx.program, &mut |node| {
            let (pattern, names) = match node {
                Node::Arm { arm } => {
                    let mut names = Vec::new();
                    self.cx.pattern_names(&arm.pattern, true, &mut names);
                    (&arm.pattern, names)
                }
                // `for` and `:=` (v0.66): every name binds.
                Node::Destructure { pattern } => (pattern, pattern.binds()),
                _ => return,
            };
            let mut fields = Vec::new();
            self.cx.field_names(pattern, &mut fields);
            for (field, span) in fields {
                let local = names.iter().find(|(name, _)| *name == field);
                spans.push((span, local.map(|(_, decl)| *decl)));
            }
        });
        spans
            .into_iter()
            .map(|(span, local)| (self.place(span), local.map(|decl| self.place(decl))))
            .collect()
    }
}

fn collect(tokens: &[Token], names: &[&str], out: &mut Vec<(String, Span)>) {
    for token in tokens {
        match &token.kind {
            TokenKind::Ident(text) if names.contains(&text.as_str()) => {
                out.push((text.clone(), token.span))
            }
            TokenKind::String(pieces) | TokenKind::Lines(pieces) => {
                for piece in pieces {
                    if let StringPiece::Expr(inner) = piece {
                        collect(inner, names, out);
                    }
                }
            }
            _ => {}
        }
    }
}

impl Analysis {
    /// Every `field` alone in `pattern`, in each alternative of an
    /// or-pattern. `d` in `Some(d)` (v0.81) names no field.
    fn field_names<'p>(&self, pattern: &'p Pattern, out: &mut Vec<(&'p str, Span)>) {
        match pattern {
            Pattern::Fields { name, span, fields } => {
                let lone = self.lone_name(name, *span, fields);
                for binding in fields {
                    if !binding.is_shorthand() {
                        self.field_names(&binding.pattern, out);
                    } else if !lone {
                        out.push((&binding.field, binding.field_span));
                    }
                }
            }
            Pattern::Tuple { elems: parts, .. } | Pattern::Or { alts: parts, .. } => {
                for part in parts {
                    self.field_names(part, out);
                }
            }
            Pattern::At { pattern, .. } => self.field_names(pattern, out),
            Pattern::Name { .. }
            | Pattern::Literal(_)
            | Pattern::Range { .. }
            | Pattern::Wildcard(_) => {}
        }
    }

    /// The declarations renamed with `decl`: a trait's method goes with
    /// that method in every `impl` of the trait, and the other way round.
    fn rename_group(&self, decl: Span) -> Vec<Span> {
        let family = |trait_name: &str, method: &str| -> Vec<Span> {
            let mut out: Vec<Span> = self
                .trait_decl(trait_name)
                .into_iter()
                .flat_map(|t| t.methods.iter().filter(|m| m.name == method))
                .map(|m| m.name_span)
                .collect();
            for item in &self.program.items {
                if let Item::Impl(block) = item {
                    if block
                        .trait_name
                        .as_ref()
                        .is_some_and(|(t, _)| t == trait_name)
                    {
                        let methods = block.methods.iter().filter(|m| m.name == method);
                        out.extend(methods.map(|m| m.name_span));
                    }
                }
            }
            out
        };
        for item in &self.program.items {
            match item {
                Item::Trait(t) => {
                    if let Some(m) = t.methods.iter().find(|m| m.name_span == decl) {
                        return family(&t.name, &m.name);
                    }
                }
                Item::Impl(block) => {
                    let found = block.methods.iter().find(|m| m.name_span == decl);
                    if let (Some((trait_name, _)), Some(m)) = (&block.trait_name, found) {
                        let declared = self
                            .trait_decl(trait_name)
                            .is_some_and(|t| t.methods.iter().any(|tm| tm.name == m.name));
                        if declared {
                            return family(trait_name, &m.name);
                        }
                    }
                }
                _ => {}
            }
        }
        vec![decl]
    }

    /// A local or a parameter, which only its own function can use: a
    /// declaration that is not an item or a member.
    fn is_local(&self, decl: Span) -> bool {
        self.declared_at(decl.start).is_none()
    }
}

// ---------------------------------------------------------------- search

/// The open file's program, the name at the cursor, and what it names.
struct Search<'a> {
    path: String,
    open: &'a [(String, String)],
    files: Files,
    home: Unit,
    word: Word,
    /// The declaration, as a span of `home`.
    decl: Option<Span>,
}

impl<'a> Search<'a> {
    fn start(
        path: &str,
        source: &str,
        line: u32,
        column: u32,
        open: &'a [(String, String)],
        imports: &Imports,
    ) -> Result<Search<'a>, String> {
        let word = word_at(source, line, column).ok_or("there is no name here")?;
        if !ident_starts_at(&lex(path, source).tokens, word.start) {
            return Err(if is_keyword(&word.text) {
                format!("`{}` is a keyword, not a name", word.text)
            } else {
                format!(
                    "`{}` is in a comment or in the text of a string here, not in code",
                    word.text
                )
            });
        }
        let files = Files::new(path, source, open);
        let home = Unit::load_in(path, source, &files, imports)
            .ok_or("the program does not parse: fix its syntax errors first")?;
        let decl = home.cx.resolve(&word);
        Ok(Search {
            path: path.to_string(),
            open,
            files,
            home,
            word,
            decl,
        })
    }

    fn word_span(&self) -> Span {
        let start = self.word.start;
        let end = start.column + self.word.text.chars().count() as u32;
        Span::new(start, Pos::new(start.line, end))
    }

    /// The declaration to rename, or why there is none.
    fn renamable(&self) -> Result<Span, String> {
        let name = &self.word.text;
        if name == "self" {
            return Err("`self` is a method's receiver; it cannot be renamed".into());
        }
        let Some(decl) = self.decl else {
            return Err(if is_builtin(name) {
                format!("`{name}` is a built-in; it cannot be renamed")
            } else {
                format!("`{name}` does not name a declaration of this program here")
            });
        };
        if in_prelude(decl.start.line) {
            return Err(format!(
                "`{name}` is declared in the prelude; it cannot be renamed"
            ));
        }
        // `result` in an `ensures` clause (v0.74) is the language's name
        // for the returned value.
        if self.home.cx.declares_result(decl) {
            return Err(format!(
                "`{name}` is what `ensures` calls the value a function returns; it cannot be renamed"
            ));
        }
        Ok(decl)
    }

    /// The programs of the other open files that hold one of `decls` (spans
    /// of `home`), and the names of those that do not parse. None for
    /// locals, which no other file can use.
    fn others(&self, decls: &[Span]) -> (Vec<Unit>, Vec<String>) {
        let (mut units, mut broken) = (Vec::new(), Vec::new());
        if decls.iter().all(|decl| self.home.cx.is_local(*decl)) {
            return (units, broken);
        }
        let wanted: Vec<String> = decls
            .iter()
            .map(|decl| match self.home.place(*decl).file {
                file if file == PRELUDE => self.path.clone(),
                file => file,
            })
            .collect();
        let home = resolved(&self.path);
        for (path, text) in self.open {
            if resolved(path) == home {
                continue;
            }
            let (loaded, map) =
                sources::load_with(path, text, &Imports::FileDir, &|p| self.files.text(p));
            let holds = map
                .files()
                .any(|(file, _, _)| wanted.contains(&self.files.name(file)));
            if !holds {
                continue;
            }
            match loaded
                .ok()
                .and_then(|_| Unit::load(path, text, &self.files))
            {
                Some(unit) => units.push(unit),
                None => broken.push(self.files.name(path)),
            }
        }
        (units, broken)
    }

    fn references(&self, include_declaration: bool) -> Vec<Location> {
        let Some(decl) = self.decl else {
            return Vec::new();
        };
        let target = self.home.place(decl);
        let (others, _) = self.others(&[decl]);
        let mut found = Vec::new();
        for unit in std::iter::once(&self.home).chain(&others) {
            let shorthands = unit.shorthands();
            for (text, span) in unit.tokens(&[&self.word.text]) {
                let here = unit.place(span);
                // `Ring(r)` in a later alternative refers to the field and
                // binds the local of the first alternative.
                let binds = shorthands
                    .iter()
                    .any(|(at, local)| *at == here && local.as_ref() == Some(&target));
                if binds || unit.meaning(&text, span.start).as_ref() == Some(&target) {
                    found.push(here);
                }
            }
        }
        found.retain(|loc| *loc != target);
        if include_declaration {
            found.push(target);
        }
        found.retain(|loc| loc.file != PRELUDE);
        found.sort_by_key(|loc| self.order(&loc.file, loc.span.start));
        found.dedup();
        found
    }

    /// The open file first, then the others by name; by position in each.
    fn order(&self, file: &str, pos: Pos) -> (bool, String, u32, u32) {
        (file != self.path, file.to_string(), pos.line, pos.column)
    }

    fn rename(&self, decl: Span, new: &str) -> Result<Vec<TextEdit>, String> {
        let old = self.word.text.as_str();
        let spans = self.home.cx.rename_group(decl);
        if spans.iter().any(|span| in_prelude(span.start.line)) {
            return Err(format!(
                "`{old}` is declared in the prelude; it cannot be renamed"
            ));
        }
        let (others, broken) = self.others(&spans);
        if let Some(file) = broken.first() {
            return Err(format!(
                "cannot rename `{old}`: `{file}` may use it but does not parse; fix it first"
            ));
        }
        let units: Vec<&Unit> = std::iter::once(&self.home).chain(&others).collect();
        let group: Vec<Location> = spans.iter().map(|span| self.home.place(*span)).collect();
        let mut edits: BTreeMap<(bool, String, u32, u32), Edit> = BTreeMap::new();
        for unit in &units {
            let shorthands = unit.shorthands();
            for (text, span) in unit.tokens(&[old]) {
                let here = unit.place(span);
                let declares = group.contains(&here);
                let refers = unit
                    .meaning(&text, span.start)
                    .is_some_and(|meant| group.contains(&meant));
                let kind = match shorthands.iter().find(|(at, _)| *at == here) {
                    None => Kind::Name,
                    Some((_, Some(local))) if group.contains(local) => Kind::Binding,
                    Some(_) => Kind::Field,
                };
                if !declares && !refers && kind != Kind::Binding {
                    continue;
                }
                let key = self.order(&here.file, here.span.start);
                edits.insert(key, Edit { at: here, kind });
            }
        }
        let plan = Plan {
            old,
            new,
            edits: edits.into_values().collect(),
            group,
        };
        for unit in &units {
            plan.check(unit, &self.files)?;
        }
        Ok(plan
            .edits
            .iter()
            .map(|edit| TextEdit {
                file: edit.at.file.clone(),
                span: edit.at.span,
                new_text: edit.text(old, new),
            })
            .collect())
    }
}

// ---------------------------------------------------------------- rename

/// What an edit replaces: a name, or one side of `Circle(r)`, a pattern
/// that binds a local named like the field.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Name,
    /// The field is renamed: `Circle(radius: r)`.
    Field,
    /// The local is renamed: `Circle(r: radius)`.
    Binding,
}

struct Edit {
    at: Location,
    kind: Kind,
}

impl Edit {
    fn text(&self, old: &str, new: &str) -> String {
        match self.kind {
            Kind::Name => new.to_string(),
            Kind::Field => format!("{new}: {old}"),
            Kind::Binding => format!("{old}: {new}"),
        }
    }
}

/// A rename's edits, and where they move what follows them on a line.
struct Plan<'a> {
    old: &'a str,
    new: &'a str,
    edits: Vec<Edit>,
    /// The declarations renamed.
    group: Vec<Location>,
}

impl Plan<'_> {
    fn refuse(&self, why: &str) -> String {
        format!("cannot rename `{}` to `{}`: {why}", self.old, self.new)
    }

    fn edit_at(&self, loc: &Location) -> Option<&Edit> {
        self.edits
            .iter()
            .find(|e| e.at.file == loc.file && e.at.span.start == loc.span.start)
    }

    /// Where the column of `pos` in `file` is after the edits before it.
    fn column(&self, file: &str, pos: Pos) -> u32 {
        let mut column = i64::from(pos.column);
        for edit in &self.edits {
            let span = edit.at.span;
            if edit.at.file == file && span.start.line == pos.line && span.end.column <= pos.column
            {
                let width = edit.text(self.old, self.new).chars().count() as i64;
                column += width - i64::from(span.end.column - span.start.column);
            }
        }
        u32::try_from(column).unwrap_or(pos.column)
    }

    /// The text and the start of a name token after the rename. At
    /// `Circle(r)`, the first name is the field's.
    fn token(&self, here: &Location, text: &str) -> (String, Pos) {
        let pos = Pos::new(
            here.span.start.line,
            self.column(&here.file, here.span.start),
        );
        let text = match self.edit_at(here).map(|e| e.kind) {
            Some(Kind::Name | Kind::Field) => self.new,
            Some(Kind::Binding) => self.old,
            None => text,
        };
        (text.to_string(), pos)
    }

    /// Where a declaration's name starts after the rename. A local bound by
    /// `Circle(r)` moves past the field's name and the colon.
    fn decl(&self, loc: &Location) -> (String, Pos) {
        let mut column = self.column(&loc.file, loc.span.start);
        column += match self.edit_at(loc).map(|e| e.kind) {
            Some(Kind::Binding) => self.old.chars().count() as u32 + 2,
            Some(Kind::Field) => self.new.chars().count() as u32 + 2,
            _ => 0,
        };
        (loc.file.clone(), Pos::new(loc.span.start.line, column))
    }

    /// Rename in memory, load the renamed program, and refuse when a name
    /// is declared twice, a use of either name means another declaration,
    /// or there is a type error that was not there before.
    fn check(&self, unit: &Unit, files: &Files) -> Result<(), String> {
        let mut renamed = files.clone();
        let mut root = String::new();
        for (i, (name, text, _)) in unit.files.iter().enumerate() {
            let mine: Vec<&Edit> = self.edits.iter().filter(|e| e.at.file == *name).collect();
            if mine.is_empty() && i > 0 {
                continue;
            }
            let changed = apply(text, &mine, self.old, self.new);
            if i == 0 {
                root = changed.clone();
            }
            renamed.set(name, changed);
        }
        let after = Unit::load(&unit.files[0].0, &root, &renamed)
            .ok_or_else(|| self.refuse("the renamed program would not parse"))?;
        let twice = ErrorId::DuplicateDef.code();
        if let Some(diag) = new_error(&unit.diagnostics, &after.diagnostics, Some(twice)) {
            return Err(self.refuse(&diag.message));
        }
        for (text, span) in unit.tokens(&[self.old, self.new]) {
            let here = unit.place(span);
            let before = unit.meaning(&text, span.start);
            let (new_text, pos) = self.token(&here, &text);
            let now = after.meaning_in(&here.file, &new_text, pos);
            let want = before.as_ref().map(|loc| self.decl(loc));
            if now.as_ref().map(start_of) != want {
                return Err(self.refuse(&self.changed(&here, &text, before, now)));
            }
        }
        // A renamed local still binds where it is declared: `value: x`
        // renamed to a unit variant's name would match that variant.
        for decl in self.group.iter().filter(|d| unit.has_file(&d.file)) {
            let (file, pos) = self.decl(decl);
            let now = after.meaning_in(&file, self.new, pos);
            if now.as_ref().map(start_of) != Some((file, pos)) {
                let file = file_name(&decl.file);
                let line = decl.span.start.line;
                return Err(self.refuse(&format!(
                    "at line {line} of {file}, `{}` would not name the renamed declaration",
                    self.new
                )));
            }
        }
        if let Some(diag) = new_error(&unit.diagnostics, &after.diagnostics, None) {
            return Err(self.refuse(&diag.message));
        }
        Ok(())
    }

    /// Why a use would change meaning.
    fn changed(
        &self,
        here: &Location,
        text: &str,
        before: Option<Location>,
        now: Option<Location>,
    ) -> String {
        let at = format!(
            "at line {} of {}",
            here.span.start.line,
            file_name(&here.file)
        );
        let renamed = |loc: &Option<Location>, decl: &dyn Fn(&Location) -> (String, Pos)| {
            loc.as_ref()
                .is_some_and(|loc| self.group.iter().any(|d| decl(d) == start_of(loc)))
        };
        let (old, new) = (self.old, self.new);
        if text == old && now.is_some() && renamed(&before, &|d| start_of(d)) {
            format!("{at}, this use of `{old}` would mean another `{new}` that is in scope there")
        } else if text == new && renamed(&now, &|d| self.decl(d)) {
            format!("{at}, `{new}` would mean the renamed `{old}` instead")
        } else {
            format!("{at}, `{text}` would no longer mean the same declaration")
        }
    }
}

fn start_of(loc: &Location) -> (String, Pos) {
    (loc.file.clone(), loc.span.start)
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(
        || path.to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// `text` with `edits` made.
fn apply(text: &str, edits: &[&Edit], old: &str, new: &str) -> String {
    let mut sorted = edits.to_vec();
    sorted.sort_by_key(|e| Reverse((e.at.span.start.line, e.at.span.start.column)));
    let mut out = text.to_string();
    for edit in sorted {
        if let (Some(from), Some(to)) = (
            offset(text, edit.at.span.start),
            offset(text, edit.at.span.end),
        ) {
            out.replace_range(from..to, &edit.text(old, new));
        }
    }
    out
}

/// The byte offset of a 1-based line and scalar column, by the lexer's
/// line breaks (v0.47).
fn offset(text: &str, pos: Pos) -> Option<usize> {
    LineIndex::new(text).offset(pos)
}

/// A diagnostic `after` has more of than `before`, by id: preferably one
/// whose message is new. Only of id `only` when that is given.
fn new_error<'d>(
    before: &[Diagnostic],
    after: &'d [Diagnostic],
    only: Option<&str>,
) -> Option<&'d Diagnostic> {
    let count = |list: &[Diagnostic], id: &str| list.iter().filter(|d| d.id == id).count();
    let grown: Vec<&Diagnostic> = after
        .iter()
        .filter(|d| only.is_none_or(|id| d.id == id))
        .filter(|d| count(after, &d.id) > count(before, &d.id))
        .collect();
    let fresh = grown.iter().find(|d| {
        !before
            .iter()
            .any(|b| b.id == d.id && b.message == d.message)
    });
    fresh.or(grown.first()).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diag(id: ErrorId, message: &str) -> Diagnostic {
        Diagnostic::new("main.sfr", "x", id, Span::point(1, 1), message, None)
    }

    #[test]
    fn a_new_error_is_one_more_of_an_id_than_before() {
        let mismatch = diag(ErrorId::TypeMismatch, "expected `int`");
        let twice = diag(ErrorId::DuplicateDef, "`a` is already defined");
        let before = vec![mismatch.clone()];
        // The same errors as before: nothing new.
        assert!(new_error(&before, &before, None).is_none());
        let after = vec![mismatch.clone(), twice.clone()];
        assert_eq!(new_error(&before, &after, None), Some(&twice));
        let only_twice = Some(ErrorId::DuplicateDef.code());
        assert_eq!(new_error(&before, &after, only_twice), Some(&twice));
        let only_mismatch = Some(ErrorId::TypeMismatch.code());
        assert!(new_error(&before, &after, only_mismatch).is_none());
        // One more of an id: the one whose message was not there before.
        let other = diag(ErrorId::TypeMismatch, "expected `string`");
        let after = vec![mismatch.clone(), other.clone()];
        assert_eq!(new_error(&before, &after, None), Some(&other));
    }

    #[test]
    fn offsets_count_scalars_and_lines() {
        let text = "ab\n😀é x\n";
        assert_eq!(offset(text, Pos::new(1, 1)), Some(0));
        assert_eq!(offset(text, Pos::new(2, 4)), Some(3 + 4 + 2 + 1));
        assert_eq!(offset(text, Pos::new(2, 5)), Some(text.len() - 1));
    }
}
