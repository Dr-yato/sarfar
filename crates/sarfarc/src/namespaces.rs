//! Namespaced imports and `pub` (v0.53).
//!
//! `import "geo/shapes.sfr" as shapes` reaches the items of that file as
//! `shapes.area(c)`, `shapes.Circle(r: 2)`, `shapes.Shape.Square(side: 1)`,
//! `shapes.PI`, and, in types, `shapes.Circle`. Only items marked `pub` can
//! be used that way (`SFR-E0077`).
//!
//! **Namespaces.** The file you run, and every file that some file imports
//! without an alias, form the program's one shared namespace, exactly as in
//! v0.20: wherever such an import is written, its items join that namespace
//! and `pub` makes no difference. A file that is only ever imported with an
//! alias is a *module*: its items stay in a namespace of their own, so two
//! modules, and the program, may each declare an `area`. Code in a module
//! sees its own items first, then the names its import lists bring, the
//! items of the files it imports plainly itself, the built-ins, and the
//! prelude. Since v0.74 it does not see the rest of the shared namespace:
//! an item of the program that imports the module is undefined in it
//! (`SFR-E0006`), so that program cannot put a function of its own behind
//! a name the module calls.
//!
//! **How it is built.** This pass runs once all files are loaded and before
//! any check, and leaves a program in which every item has one name:
//! an item of a module is renamed `prefix.name`, where `prefix` is the
//! alias of the first import (in load order) that names its file, or that
//! alias with `#2`, `#3`, ... when another module already has it. `.` never
//! occurs in a declared name, so these names cannot clash with any other.
//! Every use is renamed to match: `alias.name` through an alias, and a
//! module's bare uses of its own items, unless a local of that name is in
//! scope. The type checker, the move checker, and the interpreter then see
//! an ordinary program, which is why ownership, borrowing, traits, and
//! static dispatch need no new rules. Diagnostics name a module's items by
//! that prefix (`shapes.Circle`), except that a suggested fix for code in
//! the module writes them by their bare names, as the module does; printed
//! values use the declared name.
//!
//! **Lists and re-exports (v0.60).** `import "geo/shapes.sfr" (area, Circle
//! as Disc)` makes the listed `pub` items names of the importing file: a
//! bare use of `area` or `Disc` there is renamed to the item's name in the
//! loaded program, after locals and the module's own items. A list is not a
//! plain import, so a file imported only with lists is a module too; its
//! prefix is its alias if any import gives one, else its file name. `pub
//! import` adds the listed names to the importing file's `pub` items, so an
//! alias or a list of that file reaches them; re-exports are resolved until
//! nothing changes, and a name re-exported in a cycle is `SFR-E0086`. A
//! listed name that clashes with another name of its file is `SFR-E0085`.
//!
//! An alias is only an alias in its own file. It may not be the name of an
//! item that file sees, of a built-in, of another alias of that file for
//! another file, or of a local anywhere in that file, and it is not a value
//! on its own (`SFR-E0078`). So `alias.` followed by a name always means
//! the alias, and editors find those paths from the tokens alone.

use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::builtins::Builtin;
use crate::diagnostics::{Diagnostic, ErrorId};
use crate::lexer::{StringPiece, Token, TokenKind};
use crate::span::{Pos, Span};

/// What starts the name a module's bare use gets when it would reach an
/// item of the program that imports the module (v0.74). No name can start
/// so, and no item has such a name, so the use is undefined.
pub(crate) const HIDDEN: char = '~';

/// One loaded file, before its items join the program.
pub(crate) struct LoadedFile {
    pub path: String,
    pub text: String,
    pub items: Vec<Item>,
    /// Each import with the index of the file it loads, `None` when the
    /// import failed (the program is then not resolved at all).
    pub imports: Vec<(ImportDecl, Option<usize>)>,
    pub tokens: Vec<Token>,
}

/// What a top-level item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberKind {
    Function,
    Struct,
    Enum,
    Trait,
    Constant,
}

impl MemberKind {
    /// A struct, enum, or trait: what a type position can name.
    fn is_type(self) -> bool {
        matches!(
            self,
            MemberKind::Struct | MemberKind::Enum | MemberKind::Trait
        )
    }

    fn noun(self) -> &'static str {
        match self {
            MemberKind::Function => "a function",
            MemberKind::Struct => "a struct",
            MemberKind::Enum => "an enum",
            MemberKind::Trait => "a trait",
            MemberKind::Constant => "a constant",
        }
    }
}

/// A top-level item of a file, as an alias of that file reaches it.
#[derive(Debug, Clone)]
pub struct Member {
    /// The name the item was declared with.
    pub name: String,
    /// Its name in the loaded program.
    pub internal: String,
    pub kind: MemberKind,
    pub public: bool,
}

/// `import "path" as name` in one file.
#[derive(Debug, Clone)]
struct Alias {
    target: usize,
    /// The alias in the `import` line.
    span: Span,
    /// The path as written.
    path: String,
}

/// A name an import list brings into a file (v0.60).
#[derive(Debug, Clone)]
struct Single {
    /// The item's name in the loaded program.
    internal: String,
    /// The name in the list, `as other` when there is one.
    span: Span,
    /// The path of the import, as written.
    path: String,
}

/// One import of a file that resolved, for editors (v0.60).
#[derive(Debug, Clone)]
pub struct ImportList {
    /// The whole `import` line.
    pub span: Span,
    /// The path as written.
    pub path: String,
    target: usize,
    /// Each listed name the file uses, with the item's name in the loaded
    /// program when the file has one of that name.
    pub names: Vec<(String, Option<String>)>,
}

/// What a name in an alias path stands for, for editors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mark {
    /// The alias itself; the span of its declaration in the `import`.
    Alias(Span),
    /// An item of the aliased file, by its name in the loaded program.
    Item(String),
}

/// What loading learned about aliases and modules, kept with the
/// [`SourceMap`](crate::sources::SourceMap).
#[derive(Debug, Default)]
pub struct Namespaces {
    /// Per file, by load index: its aliases.
    aliases: Vec<HashMap<String, Alias>>,
    /// Per file: the aliases that are also the name of an item it sees.
    /// That clash is reported once, at the `import`; the bare name still
    /// means the item.
    clashes: Vec<HashSet<String>>,
    /// Per file: listed names that clash with a built-in function or an
    /// item of the prelude (v0.64). That clash is `SFR-E0085` at the
    /// `import`; a use of the name stands for nothing, so no second error
    /// follows from checking it as the built-in.
    listed_clashes: Vec<HashSet<String>>,
    /// Per file: the prefix of a module's items; `None` in the shared
    /// namespace.
    prefixes: Vec<Option<String>>,
    /// Per file: its top-level items, by declared name.
    members: Vec<HashMap<String, Member>>,
    /// Per file: the files it reaches through plain imports, its own and
    /// those of the files they name (v0.74). A module sees the items of
    /// these files of the shared namespace, and of no other.
    plain: Vec<HashSet<usize>>,
    /// The names of the prelude's items (v0.74). In a module such a name,
    /// like a built-in's, is the prelude's whatever the importing program
    /// declares.
    prelude: HashSet<String>,
    /// Per file: the names its import lists bring (v0.60), by the name the
    /// file uses.
    singles: Vec<HashMap<String, Single>>,
    /// Per file: its imports that resolved, with their lists (v0.60).
    lists: Vec<Vec<ImportList>>,
    /// The names in alias paths, the aliases in `import` lines, and the
    /// names in import lists (v0.60), by where they start in the loaded
    /// program.
    marks: HashMap<Pos, Mark>,
    /// Problems found, with spans already in each file's own lines.
    pub(crate) diagnostics: Vec<Diagnostic>,
}

/// The load index of the file a line of the loaded program is in;
/// `usize::MAX` for the prelude and for code the compiler generates.
fn file_of(line: u32) -> usize {
    crate::sources::file_index(line).unwrap_or(usize::MAX)
}

impl Namespaces {
    /// What the name starting at `pos` stands for, when it is part of an
    /// alias path or the alias of an `import`.
    pub fn mark_at(&self, pos: Pos) -> Option<&Mark> {
        self.marks.get(&pos)
    }

    /// The name `name` written at `pos` has in the loaded program, when it
    /// is not a local: in a module, the module's own item of that name.
    /// Also a name an import list of that file brings (v0.60).
    pub fn scoped<'a>(&'a self, name: &'a str, pos: Pos) -> &'a str {
        let file = file_of(pos.line);
        let own = match self.members.get(file) {
            Some(own) if self.is_module(file) => own.get(name).map(|m| m.internal.as_str()),
            _ => None,
        };
        own.or_else(|| self.imported(name, pos)).unwrap_or(name)
    }

    /// The item an import list of the file that holds `pos` brings in as
    /// `name` (v0.60), by its name in the loaded program.
    pub fn imported(&self, name: &str, pos: Pos) -> Option<&str> {
        let single = self.singles.get(file_of(pos.line))?.get(name)?;
        Some(&single.internal)
    }

    /// The names the import lists of the file that holds `pos` bring in
    /// (v0.60): the name the file uses, the item's name in the loaded
    /// program, and the path of the import.
    pub fn imported_at(&self, pos: Pos) -> Vec<(&str, &str, &str)> {
        let mut out: Vec<(&str, &str, &str)> = self
            .singles
            .get(file_of(pos.line))
            .map(|singles| {
                singles
                    .iter()
                    .map(|(name, s)| (name.as_str(), s.internal.as_str(), s.path.as_str()))
                    .collect()
            })
            .unwrap_or_default();
        out.sort();
        out
    }

    /// The imports of the file that holds `pos` that resolved, with their
    /// lists (v0.60).
    pub fn imports_at(&self, pos: Pos) -> &[ImportList] {
        self.lists.get(file_of(pos.line)).map_or(&[], Vec::as_slice)
    }

    /// The `pub` items of the file the import `list` loads, by name: what
    /// its list may name (v0.60).
    pub fn list_members(&self, list: &ImportList) -> Vec<&Member> {
        let mut out: Vec<&Member> = self.members[list.target]
            .values()
            .filter(|m| m.public)
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    /// Whether the file at load index `file` has a `pub` item, declared or
    /// re-exported (v0.64): what makes a file with no `main` a library for
    /// `sarfar check`.
    pub fn has_pub_items(&self, file: usize) -> bool {
        self.members
            .get(file)
            .is_some_and(|members| members.values().any(|m| m.public))
    }

    /// Whether the file at load index `file` is a module.
    pub fn is_module(&self, file: usize) -> bool {
        self.prefixes.get(file).is_some_and(Option::is_some)
    }

    /// Whether the bare name `name`, written in the module `file`, would
    /// reach an item of the shared namespace that the module does not
    /// import (v0.74): an item of the program that imports the module, or
    /// of a file that program imports. A module sees its own items, the
    /// names its import lists bring, the items of the files it imports
    /// plainly, the built-ins, and the prelude. Until v0.73 it saw the
    /// whole shared namespace, so the importing program could put its own
    /// function behind a name a library calls.
    fn hidden(&self, file: usize, name: &str) -> bool {
        if !self.is_module(file)
            || self.prelude.contains(name)
            || Builtin::from_name(name).is_some()
        {
            return false;
        }
        let mut found = false;
        for (other, members) in self.members.iter().enumerate() {
            if self.is_module(other) || !members.contains_key(name) {
                continue;
            }
            if self.plain[file].contains(&other) {
                return false;
            }
            found = true;
        }
        found
    }

    /// The `pub` items `alias` reaches in the file that holds `pos`.
    pub fn alias_members(&self, alias: &str, pos: Pos) -> Option<Vec<&Member>> {
        let file = file_of(pos.line);
        let target = self.aliases.get(file)?.get(alias)?.target;
        let mut out: Vec<&Member> = self.members[target].values().filter(|m| m.public).collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Some(out)
    }

    /// The aliases of the file that holds `pos`, with the path each names.
    pub fn aliases_at(&self, pos: Pos) -> Vec<(&str, &str)> {
        let file = file_of(pos.line);
        let mut out: Vec<(&str, &str)> = self
            .aliases
            .get(file)
            .map(|aliases| {
                aliases
                    .iter()
                    .map(|(name, alias)| (name.as_str(), alias.path.as_str()))
                    .collect()
            })
            .unwrap_or_default();
        out.sort();
        out
    }

    /// `fix`, a suggested fix for code in the file at load index `file`,
    /// with that file's own items written as the file itself writes them.
    /// In a module, `shapes.Circle.area(&c)` becomes `Circle.area(&c)`:
    /// messages name its items through the prefix, but a fix is an edit to
    /// that file, where the prefix is not a name.
    ///
    /// Likewise an item an import list brings in (v0.60) is written by the
    /// name the file uses for it: `shapes.Circle` becomes `Circle`, or
    /// `Disc` after `(Circle as Disc)`.
    pub(crate) fn local_fix(&self, file: usize, fix: &str) -> String {
        let fix = self.module_fix(file, fix);
        self.listed_names(file, &fix)
    }

    /// `text`, about code in the file at load index `file`, with each item
    /// an import list of that file brings in written by the name the file
    /// uses for it (v0.64): `inner.Named` becomes `Named`, or `N` after
    /// `(Named as N)`. Messages, types, and hover use it; other items keep
    /// their prefix.
    pub fn listed_names(&self, file: usize, text: &str) -> String {
        let Some(singles) = self.singles.get(file) else {
            return text.to_string();
        };
        let mut out = text.to_string();
        let mut renamed: Vec<(&str, &str)> = singles
            .iter()
            .filter(|(_, single)| single.internal.contains('.'))
            .map(|(local, single)| (single.internal.as_str(), local.as_str()))
            .collect();
        // Longer names first, so `a.Circle` is not cut by `a.C`.
        renamed.sort_by_key(|(internal, _)| std::cmp::Reverse(internal.len()));
        for (internal, local) in renamed {
            out = replace_name(&out, internal, local);
        }
        out
    }

    /// [`Namespaces::local_fix`] for the module's own items.
    fn module_fix(&self, file: usize, fix: &str) -> String {
        let (Some(Some(prefix)), Some(own)) = (self.prefixes.get(file), self.members.get(file))
        else {
            return fix.to_string();
        };
        let needle = format!("{prefix}.");
        let name_char = |c: char| c.is_alphanumeric() || c == '_';
        let mut out = String::with_capacity(fix.len());
        let mut rest = fix;
        while let Some(at) = rest.find(&needle) {
            let before = rest[..at].chars().next_back();
            let after = &rest[at + needle.len()..];
            let name_len = after.find(|c: char| !name_char(c)).unwrap_or(after.len());
            out.push_str(&rest[..at]);
            if !before.is_some_and(|c| name_char(c) || c == '.' || c == '#')
                && own.contains_key(&after[..name_len])
            {
                out.push_str(&after[..name_len]);
            } else {
                out.push_str(&rest[at..at + needle.len() + name_len]);
            }
            rest = &after[name_len..];
        }
        out.push_str(rest);
        out
    }

    /// The name an item named `internal` in the loaded program is written
    /// with at `pos`, or `None` when it cannot be written there by a bare
    /// name: an item of a module other than the one `pos` is in.
    pub fn visible_name<'a>(
        &self,
        internal: &'a str,
        declared_at: Pos,
        pos: Pos,
    ) -> Option<&'a str> {
        let home = file_of(declared_at.line);
        if crate::prelude::in_prelude(declared_at.line) || !self.is_module(home) {
            return Some(internal);
        }
        (home == file_of(pos.line)).then(|| declared_name(internal))
    }
}

/// `text` with every whole name `from` written `to`: not inside a longer
/// name or path (`xshapes.Circle`, `a.shapes.Circle`, `shapes.Circles`).
fn replace_name(text: &str, from: &str, to: &str) -> String {
    let name_char = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(from) {
        let before = rest[..at].chars().next_back();
        let after = rest[at + from.len()..].chars().next();
        out.push_str(&rest[..at]);
        if before.is_some_and(|c| name_char(c) || c == '.' || c == '#')
            || after.is_some_and(name_char)
        {
            out.push_str(from);
        } else {
            out.push_str(to);
        }
        rest = &rest[at + from.len()..];
    }
    out.push_str(rest);
    out
}

/// Join the files' items into one program, renaming as the module
/// documentation says. Items of imported files come first, then the main
/// file's, as in v0.20.
pub(crate) fn resolve(files: Vec<LoadedFile>) -> (Vec<Item>, Namespaces) {
    let count = files.len();
    // The shared namespace: the main file and every file imported plainly.
    let mut shared = vec![false; count];
    shared[0] = true;
    for file in &files {
        for (import, target) in &file.imports {
            // An import with a list (v0.60) is not a plain one.
            if let (None, None, Some(t)) = (&import.alias, &import.names, target) {
                shared[*t] = true;
            }
        }
    }
    // What each file reaches through plain imports (v0.74).
    let mut plain: Vec<HashSet<usize>> = vec![HashSet::new(); count];
    for (index, reached) in plain.iter_mut().enumerate() {
        let mut todo = vec![index];
        while let Some(at) = todo.pop() {
            for (import, target) in &files[at].imports {
                if let (None, None, Some(t)) = (&import.alias, &import.names, target) {
                    if reached.insert(*t) {
                        todo.push(*t);
                    }
                }
            }
        }
    }
    let mut ns = Namespaces {
        plain,
        prelude: members(&crate::prelude::items(), None)
            .into_keys()
            .collect(),
        prefixes: vec![None; count],
        aliases: vec![HashMap::new(); count],
        clashes: vec![HashSet::new(); count],
        listed_clashes: vec![HashSet::new(); count],
        singles: vec![HashMap::new(); count],
        lists: vec![Vec::new(); count],
        ..Namespaces::default()
    };
    // Each module's prefix: the first alias that names it.
    let mut used: HashSet<String> = HashSet::new();
    for file in &files {
        for (import, target) in &file.imports {
            let (Some((alias, _)), Some(t)) = (&import.alias, target) else {
                continue;
            };
            if shared[*t] || ns.prefixes[*t].is_some() {
                continue;
            }
            let mut prefix = alias.clone();
            let mut n = 2;
            while used.contains(&prefix) {
                prefix = format!("{alias}#{n}");
                n += 1;
            }
            used.insert(prefix.clone());
            ns.prefixes[*t] = Some(prefix);
        }
    }
    // A file imported only through lists (v0.60) is a module too, whose
    // prefix is its file name.
    for (index, file) in files.iter().enumerate() {
        if shared[index] || ns.prefixes[index].is_some() {
            continue;
        }
        let stem: String = std::path::Path::new(&file.path)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default()
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let mut prefix = stem.clone();
        let mut n = 2;
        while used.contains(&prefix) {
            prefix = format!("{stem}#{n}");
            n += 1;
        }
        used.insert(prefix.clone());
        ns.prefixes[index] = Some(prefix);
    }
    ns.members = files
        .iter()
        .enumerate()
        .map(|(i, file)| members(&file.items, ns.prefixes[i].as_deref()))
        .collect();
    let mut diags: Vec<(usize, Diagnostic)> = Vec::new();
    let taken = shared_names(&files, &shared);
    for (index, file) in files.iter().enumerate() {
        declare_aliases(&mut ns, index, file, &taken, &mut diags);
    }
    import_lists(&mut ns, &files, &shared, &taken, &mut diags);
    for (index, file) in files.iter().enumerate() {
        if !ns.aliases[index].is_empty() {
            let mut paths = Vec::new();
            alias_paths(&file.tokens, &ns.aliases[index], &mut paths);
            for path in paths {
                mark_path(&mut ns, index, &path, &files, &mut diags);
            }
        }
        for alias in ns.aliases[index].values() {
            ns.marks.insert(alias.span.start, Mark::Alias(alias.span));
        }
    }
    let variants: HashSet<String> = files
        .iter()
        .flat_map(|f| f.items.iter())
        .filter_map(|item| match item {
            Item::Enum(e) => Some(e.variants.iter().map(|v| v.name.clone())),
            _ => None,
        })
        .flatten()
        .collect();
    let mut main_items = Vec::new();
    let mut items = Vec::new();
    for (index, file) in files.into_iter().enumerate() {
        let generics: HashMap<String, Vec<String>> = file
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Struct(s) => Some((s.name.clone(), &s.type_params)),
                Item::Enum(e) => Some((e.name.clone(), &e.type_params)),
                _ => None,
            })
            .map(|(name, params)| (name, params.iter().map(|(p, _)| p.clone()).collect()))
            .collect();
        let mut walker = Walker {
            ns: &ns,
            file: index,
            variants: &variants,
            generics,
            scopes: Vec::new(),
            type_params: Vec::new(),
            diags: Vec::new(),
        };
        let mut own = Vec::new();
        for mut item in file.items {
            if matches!(item, Item::Import(_)) {
                continue;
            }
            walker.item(&mut item);
            own.push(item);
        }
        for (span, message, fix) in walker.diags {
            diags.push((
                index,
                Diagnostic::new(
                    &file.path,
                    &file.text,
                    ErrorId::AliasConflict,
                    span,
                    message,
                    Some(fix),
                ),
            ));
        }
        if index == 0 {
            main_items = own;
        } else {
            items.extend(own);
        }
    }
    items.extend(main_items);
    diags.sort_by_key(|(file, d)| (*file, d.span.start.line, d.span.start.column));
    ns.diagnostics = diags.into_iter().map(|(_, d)| d).collect();
    (items, ns)
}

/// A file's top-level items by declared name, the first of each name.
fn members(items: &[Item], prefix: Option<&str>) -> HashMap<String, Member> {
    let mut out = HashMap::new();
    for item in items {
        let (name, kind, public) = match item {
            Item::Function(f) => (&f.name, MemberKind::Function, f.public),
            Item::Struct(s) => (&s.name, MemberKind::Struct, s.public),
            Item::Enum(e) => (&e.name, MemberKind::Enum, e.public),
            Item::Trait(t) => (&t.name, MemberKind::Trait, t.public),
            Item::Const(c) => (&c.name, MemberKind::Constant, c.public),
            _ => continue,
        };
        let internal = match prefix {
            Some(prefix) => format!("{prefix}.{name}"),
            None => name.clone(),
        };
        out.entry(name.clone()).or_insert(Member {
            name: name.clone(),
            internal,
            kind,
            public,
        });
    }
    out
}

/// What every file sees by a bare name, with what it is: the shared
/// namespace's items, the prelude's, and the built-ins.
fn shared_names(files: &[LoadedFile], shared: &[bool]) -> HashMap<String, &'static str> {
    let mut out = builtin_names();
    for (name, member) in members(&crate::prelude::items(), None) {
        // Named as the prelude's, so a clash does not blame the program
        // (added at integration with v0.61, whose prelude gained `hex`).
        let noun = match member.kind {
            MemberKind::Function => "a function of the prelude",
            MemberKind::Struct => "a struct of the prelude",
            MemberKind::Enum => "an enum of the prelude",
            MemberKind::Trait => "a trait of the prelude",
            MemberKind::Constant => "a constant of the prelude",
        };
        out.insert(name, noun);
    }
    for (file, is_shared) in files.iter().zip(shared) {
        if *is_shared {
            for (name, member) in members(&file.items, None) {
                out.insert(name, member.kind.noun());
            }
        }
    }
    out
}

/// Record the aliases of `file`, and report the ones that clash.
fn declare_aliases(
    ns: &mut Namespaces,
    index: usize,
    file: &LoadedFile,
    taken: &HashMap<String, &'static str>,
    diags: &mut Vec<(usize, Diagnostic)>,
) {
    for (import, target) in &file.imports {
        let (Some((alias, span)), Some(target)) = (&import.alias, target) else {
            continue;
        };
        let mut problem = None;
        if let Some(earlier) = ns.aliases[index].get(alias) {
            if earlier.target != *target {
                let line = crate::sources::local_line(earlier.span.start.line);
                problem = Some((
                    format!(
                        "the import alias `{alias}` already names `{}` in this file (line {line})",
                        earlier.path
                    ),
                    format!(
                        "Import `{}` under another name: `import \"{}\" as other`.",
                        import.path, import.path
                    ),
                ));
            }
        } else {
            let own = ns.prefixes[index]
                .is_some()
                .then(|| ns.members[index].get(alias))
                .flatten()
                .map(|m| m.kind.noun());
            if let Some(what) = own.or_else(|| taken.get(alias).copied()) {
                ns.clashes[index].insert(alias.clone());
                problem = Some((
                    format!("the import alias `{alias}` is already the name of {what}"),
                    format!(
                        "Import the file under another name, such as `import \"{}\" as {}_file`, or rename the item.",
                        import.path, alias
                    ),
                ));
            }
            ns.aliases[index].insert(
                alias.clone(),
                Alias {
                    target: *target,
                    span: *span,
                    path: import.path.clone(),
                },
            );
        }
        if let Some((message, fix)) = problem {
            diags.push((
                index,
                Diagnostic::new(
                    &file.path,
                    &file.text,
                    ErrorId::AliasConflict,
                    *span,
                    message,
                    Some(fix),
                ),
            ));
        }
    }
}

/// `alias . name` in a file's tokens, interpolations included: the alias
/// with its span, and the name with its span. An alias right after a `.`
/// is a field or method of something else.
struct PathUse {
    alias: String,
    alias_span: Span,
    member: String,
    member_span: Span,
}

fn alias_paths(tokens: &[Token], aliases: &HashMap<String, Alias>, out: &mut Vec<PathUse>) {
    for (i, token) in tokens.iter().enumerate() {
        match &token.kind {
            TokenKind::Ident(name) if aliases.contains_key(name) => {
                let after_dot = i > 0 && matches!(tokens[i - 1].kind, TokenKind::Dot);
                if after_dot {
                    continue;
                }
                let (Some(dot), Some(member)) = (tokens.get(i + 1), tokens.get(i + 2)) else {
                    continue;
                };
                if let (TokenKind::Dot, TokenKind::Ident(member_name)) = (&dot.kind, &member.kind) {
                    out.push(PathUse {
                        alias: name.clone(),
                        alias_span: token.span,
                        member: member_name.clone(),
                        member_span: member.span,
                    });
                }
            }
            TokenKind::String(pieces) | TokenKind::Lines(pieces) => {
                for piece in pieces {
                    if let StringPiece::Expr(inner) = piece {
                        alias_paths(inner, aliases, out);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Mark one `alias.name` for editors, and report a name the file does not
/// declare (`SFR-E0006`) or does not make `pub` (`SFR-E0077`).
fn mark_path(
    ns: &mut Namespaces,
    index: usize,
    path: &PathUse,
    files: &[LoadedFile],
    diags: &mut Vec<(usize, Diagnostic)>,
) {
    let alias = &ns.aliases[index][&path.alias];
    ns.marks
        .insert(path.alias_span.start, Mark::Alias(alias.span));
    let file = &files[index];
    let diag = |id: ErrorId, message: String, fix: String| {
        Diagnostic::new(
            &file.path,
            &file.text,
            id,
            path.member_span,
            message,
            Some(fix),
        )
    };
    match ns.members[alias.target].get(&path.member) {
        Some(member) => {
            ns.marks
                .insert(path.member_span.start, Mark::Item(member.internal.clone()));
            if !member.public {
                diags.push((
                    index,
                    diag(
                        ErrorId::NotPublic,
                        format!(
                            "`{}` is not `pub` in `{}`, so `{}.{}` cannot use it",
                            path.member, alias.path, path.alias, path.member
                        ),
                        format!(
                            "Write `pub` before {} `{}` in `{}`. Only `pub` functions, structs, enums, traits, and constants can be used through an import alias.",
                            member.kind.noun(),
                            path.member,
                            alias.path
                        ),
                    ),
                ));
            }
        }
        None => {
            let mut public: Vec<&str> = ns.members[alias.target]
                .values()
                .filter(|m| m.public)
                .map(|m| m.name.as_str())
                .collect();
            public.sort_unstable();
            let fix = if public.is_empty() {
                format!(
                    "`{}` has no `pub` items. Mark the ones to share with `pub`.",
                    alias.path
                )
            } else {
                let shown: Vec<String> = public.iter().take(12).map(|n| format!("`{n}`")).collect();
                format!(
                    "Check the spelling. `{}` makes these `pub`: {}.",
                    path.alias,
                    shown.join(", ")
                )
            };
            diags.push((
                index,
                diag(
                    ErrorId::UndefinedName,
                    format!(
                        "`{}`, imported as `{}`, declares no `{}`",
                        alias.path, path.alias, path.member
                    ),
                    fix,
                ),
            ));
        }
    }
}

/// One name in an import list (v0.60), with where it is.
struct Entry {
    /// The importing file and the file the import loads.
    file: usize,
    target: usize,
    /// `pub import`: a re-export.
    public: bool,
    name: String,
    name_span: Span,
    /// The name the importing file uses, and where it is written.
    local: String,
    local_span: Span,
    path: String,
}

/// Resolve the import lists (v0.60): add re-exports to their files' `pub`
/// items, bring each listed name into its file, mark the names for
/// editors, and report a name the file lacks (`SFR-E0006`) or does not
/// make `pub` (`SFR-E0077`), a cycle of re-exports (`SFR-E0086`), and a
/// name that clashes with another of the file (`SFR-E0085`).
fn import_lists(
    ns: &mut Namespaces,
    files: &[LoadedFile],
    shared: &[bool],
    taken: &HashMap<String, &'static str>,
    diags: &mut Vec<(usize, Diagnostic)>,
) {
    let mut entries: Vec<Entry> = Vec::new();
    for (index, file) in files.iter().enumerate() {
        for (import, target) in &file.imports {
            let Some(target) = *target else {
                continue;
            };
            let names = import.names.as_deref().unwrap_or_default();
            ns.lists[index].push(ImportList {
                span: import.span,
                path: import.path.clone(),
                target,
                names: Vec::new(),
            });
            for listed in names {
                let (local, local_span) = listed.local();
                entries.push(Entry {
                    file: index,
                    target,
                    public: import.public,
                    name: listed.name.clone(),
                    name_span: listed.span,
                    local: local.to_string(),
                    local_span,
                    path: import.path.clone(),
                });
            }
        }
    }
    // Re-exports join their file's `pub` items, also those of a file that
    // re-exports a re-export: until nothing changes.
    let mut added = vec![false; entries.len()];
    loop {
        let mut changed = false;
        for (i, entry) in entries.iter().enumerate() {
            if added[i] || !entry.public {
                continue;
            }
            let Some(member) = ns.members[entry.target].get(&entry.name) else {
                continue;
            };
            added[i] = true;
            changed = true;
            if !member.public {
                continue;
            }
            let member = Member {
                name: entry.local.clone(),
                ..member.clone()
            };
            ns.members[entry.file]
                .entry(entry.local.clone())
                .or_insert(member);
        }
        if !changed {
            break;
        }
    }
    let builtins = builtin_names();
    for entry in &entries {
        let file = &files[entry.file];
        let diag = |id: ErrorId, span: Span, message: String, fix: String| {
            (
                entry.file,
                Diagnostic::new(&file.path, &file.text, id, span, message, Some(fix)),
            )
        };
        let Some(member) = ns.members[entry.target].get(&entry.name).cloned() else {
            if let Some(problem) = unresolved(ns, &entries, entry) {
                diags.push(diag(problem.0, entry.name_span, problem.1, problem.2));
            }
            continue;
        };
        ns.marks
            .insert(entry.name_span.start, Mark::Item(member.internal.clone()));
        ns.marks
            .insert(entry.local_span.start, Mark::Item(member.internal.clone()));
        if let Some(list) = ns.lists[entry.file]
            .iter_mut()
            .find(|list| contains(list.span, entry.name_span.start))
        {
            list.names
                .push((entry.local.clone(), Some(member.internal.clone())));
        }
        if !member.public {
            let what = if entry.public { "re-export" } else { "import" };
            diags.push(diag(
                ErrorId::NotPublic,
                entry.name_span,
                format!(
                    "`{}` is not `pub` in `{}`, so this file cannot {what} it",
                    entry.name, entry.path
                ),
                format!(
                    "Write `pub` before {} `{}` in `{}`. Only `pub` functions, structs, enums, traits, and constants can be imported by name.",
                    member.kind.noun(),
                    entry.name,
                    entry.path
                ),
            ));
        }
        let local = entry.local.as_str();
        let line_of = |span: Span| crate::sources::local_line(span.start.line);
        let clash = if let Some(earlier) = ns.singles[entry.file].get(local) {
            (earlier.internal != member.internal).then(|| {
                format!(
                    "`{local}` is already imported from `{}` in this file (line {})",
                    earlier.path,
                    line_of(earlier.span)
                )
            })
        } else if let Some(own) = file_items(&file.items).get(local) {
            Some(format!(
                "`{local}` is already the name of {} in this file",
                own.noun()
            ))
        } else if let Some(alias) = ns.aliases[entry.file].get(local) {
            Some(format!(
                "`{local}` is already an import alias in this file (line {})",
                line_of(alias.span)
            ))
        } else if let Some(what) = builtins.get(local) {
            if *what == "a built-in function" {
                ns.listed_clashes[entry.file].insert(local.to_string());
            }
            Some(format!("`{local}` is already the name of {what}"))
        } else if shared[entry.file] && local != member.internal {
            // In the shared namespace, a name another file declares.
            taken.get(local).map(|what| {
                if what.ends_with("of the prelude") {
                    ns.listed_clashes[entry.file].insert(local.to_string());
                    format!("`{local}` is already the name of {what}")
                } else {
                    format!("`{local}` is already the name of {what} of this program")
                }
            })
        } else {
            None
        };
        match clash {
            Some(message) => {
                let other = if entry.local == entry.name {
                    format!("{}_", entry.name)
                } else {
                    format!("{}_", entry.local)
                };
                diags.push(diag(
                    ErrorId::ImportedNameClash,
                    entry.local_span,
                    message,
                    format!(
                        "Import it under another name, such as `{} as {other}`, or import the file with an alias and write `alias.{}`.",
                        entry.name, entry.name
                    ),
                ));
            }
            None => {
                ns.singles[entry.file].insert(
                    entry.local.clone(),
                    Single {
                        internal: member.internal.clone(),
                        span: entry.local_span,
                        path: entry.path.clone(),
                    },
                );
            }
        }
    }
}

/// Why a listed name has no item: the file does not declare it
/// (`SFR-E0006`), or it re-exports it in a cycle (`SFR-E0086`). `None`
/// when the name leads to a re-export that fails elsewhere, which is
/// reported there.
fn unresolved(
    ns: &Namespaces,
    entries: &[Entry],
    start: &Entry,
) -> Option<(ErrorId, String, String)> {
    // Follow re-exports of the name until one has no next step, or the
    // chain comes back to where it started.
    let next = |file: usize, name: &str| {
        entries
            .iter()
            .find(|e| e.public && e.file == file && e.local == name)
    };
    let mut seen: Vec<(usize, &str)> = Vec::new();
    let (mut file, mut name) = (start.target, start.name.as_str());
    while let Some(step) = next(file, name) {
        if step.file == start.file && step.local == start.local {
            return Some((
                ErrorId::Reexport,
                format!(
                    "`{}` is re-exported in a cycle: `{}` re-exports it from a file that re-exports it from here",
                    start.name, start.path
                ),
                "Re-export the item from the file that declares it.".to_string(),
            ));
        }
        if seen.contains(&(step.file, step.local.as_str())) {
            return None;
        }
        seen.push((step.file, step.local.as_str()));
        (file, name) = (step.target, step.name.as_str());
    }
    if !seen.is_empty() {
        return None;
    }
    let mut public: Vec<&str> = ns.members[start.target]
        .values()
        .filter(|m| m.public)
        .map(|m| m.name.as_str())
        .collect();
    public.sort_unstable();
    let fix = if public.is_empty() {
        format!(
            "`{}` has no `pub` items. Mark the ones to share with `pub`.",
            start.path
        )
    } else {
        let shown: Vec<String> = public.iter().take(12).map(|n| format!("`{n}`")).collect();
        format!(
            "Check the spelling. `{}` makes these `pub`: {}.",
            start.path,
            shown.join(", ")
        )
    };
    Some((
        ErrorId::UndefinedName,
        format!("`{}` declares no `{}`", start.path, start.name),
        fix,
    ))
}

/// The names a file declares itself, with what each is.
fn file_items(items: &[Item]) -> HashMap<String, MemberKind> {
    members(items, None)
        .into_iter()
        .map(|(name, member)| (name, member.kind))
        .collect()
}

/// The built-in functions and types, and `self` / `Self`, with what each
/// is: names an import list cannot bring in.
fn builtin_names() -> HashMap<String, &'static str> {
    let mut out: HashMap<String, &'static str> = HashMap::new();
    for builtin in Builtin::all() {
        if !builtin.name().contains('.') {
            out.insert(builtin.name().to_string(), "a built-in function");
        }
    }
    for name in ["Map", "Set", "money", "range", "date"] {
        out.insert(name.to_string(), "a built-in type");
    }
    for name in ["self", "Self"] {
        out.insert(name.to_string(), "a reserved name");
    }
    out
}

fn contains(span: Span, pos: Pos) -> bool {
    (span.start.line, span.start.column) <= (pos.line, pos.column)
        && (pos.line, pos.column) < (span.end.line, span.end.column)
}

/// Renames the uses in one file's items.
struct Walker<'a> {
    ns: &'a Namespaces,
    file: usize,
    /// Every variant name of the program. A name pattern spelled like one
    /// is taken for that variant, not for a new local.
    variants: &'a HashSet<String>,
    /// The type parameters of this file's structs and enums, by declared
    /// name: an `impl` of one sees them.
    generics: HashMap<String, Vec<String>>,
    scopes: Vec<HashSet<String>>,
    /// Type parameters in scope: they hide the module's types.
    type_params: Vec<String>,
    /// Alias problems: the span, the message, and the fix.
    diags: Vec<(Span, String, String)>,
}

impl Walker<'_> {
    fn aliases(&self) -> &HashMap<String, Alias> {
        &self.ns.aliases[self.file]
    }

    /// The module's own item `name`, when this file is a module.
    fn own(&self, name: &str) -> Option<&Member> {
        if self.ns.is_module(self.file) {
            self.ns.members[self.file].get(name)
        } else {
            None
        }
    }

    fn rename_decl(&self, name: &mut String) {
        if let Some(member) = self.own(name) {
            *name = member.internal.clone();
        }
    }

    /// A use of a bare name that is not a local: the module's own item of
    /// that name, or the item an import list brings in as it (v0.60).
    fn rename_use(&self, name: &mut String) {
        if let Some(member) = self.own(name) {
            *name = member.internal.clone();
        } else if let Some(single) = self.ns.singles[self.file].get(name.as_str()) {
            *name = single.internal.clone();
        } else if self.ns.hidden(self.file, name) {
            // An item of the program that imports this module (v0.74) is
            // not one the module sees: the name becomes one no item has,
            // which the type checker reports as undefined in the module.
            *name = format!("{HIDDEN}{name}");
        }
    }

    /// `alias.name` through an alias of this file: the item's name in the
    /// program. `None` for a name the file does not declare, which the
    /// token pass reported.
    fn through(&self, alias: &str, member: &str) -> Option<String> {
        let target = self.aliases()[alias].target;
        self.ns.members[target]
            .get(member)
            .map(|m| m.internal.clone())
    }

    fn is_local(&self, name: &str) -> bool {
        self.scopes.iter().any(|scope| scope.contains(name))
    }

    fn bind(&mut self, name: &str, span: Span) {
        if let Some(alias) = self.aliases().get(name) {
            let line = crate::sources::local_line(alias.span.start.line);
            self.diags.push((
                span,
                format!("`{name}` is already an import alias in this file (line {line}), so it cannot also name a local"),
                format!("Rename the local, or import the file under another name: `import \"{}\" as other`.", alias.path),
            ));
        }
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string());
        }
    }

    fn item(&mut self, item: &mut Item) {
        match item {
            Item::Function(func) => {
                self.rename_decl(&mut func.name);
                self.function(func, &[]);
            }
            Item::Struct(decl) => {
                self.rename_decl(&mut decl.name);
                self.type_params = decl.type_params.iter().map(|(p, _)| p.clone()).collect();
                for field in &mut decl.fields {
                    self.ty(&mut field.ty);
                    if let Some(default) = &mut field.default {
                        self.expr(default);
                    }
                }
                // An invariant (v0.74) sees the fields as locals.
                if !decl.invariants.is_empty() {
                    let fields = decl.fields.iter().map(|f| f.name.clone()).collect();
                    self.scopes.push(fields);
                    for clause in &mut decl.invariants {
                        self.expr(&mut clause.cond);
                    }
                    self.scopes.pop();
                }
                self.type_params.clear();
            }
            Item::Enum(decl) => {
                self.rename_decl(&mut decl.name);
                self.type_params = decl.type_params.iter().map(|(p, _)| p.clone()).collect();
                for variant in &mut decl.variants {
                    for field in &mut variant.fields {
                        self.ty(&mut field.ty);
                    }
                }
                self.type_params.clear();
            }
            Item::Trait(decl) => {
                self.rename_decl(&mut decl.name);
                for method in &mut decl.methods {
                    self.scopes.push(HashSet::new());
                    for param in &mut method.params {
                        self.ty(&mut param.ty);
                        self.bind(&param.name, param.name_span);
                    }
                    self.ty(&mut method.ret);
                    self.contracts(&mut method.contracts);
                    if let Some(body) = &mut method.body {
                        self.block(body);
                    }
                    self.scopes.pop();
                }
            }
            Item::Impl(block) => {
                // An `impl` of the module's own generic type sees its
                // type parameters.
                let params = self.type_params_of(&block.type_name);
                self.type_name(&mut block.type_name);
                if let Some((trait_name, _)) = &mut block.trait_name {
                    self.type_name(trait_name);
                }
                for method in &mut block.methods {
                    self.function(method, &params);
                }
            }
            Item::Const(decl) => {
                self.rename_decl(&mut decl.name);
                if let Some(ty) = &mut decl.ty {
                    self.ty(ty);
                }
                self.expr(&mut decl.init);
            }
            Item::Main(main) => self.block(&mut main.body),
            Item::Test(test) => self.block(&mut test.body),
            // `@allow` (v0.52) names no item: its file is its span's.
            Item::Import(_) | Item::Allow(_) => {}
        }
    }

    /// The type parameters of this file's own struct or enum `name`.
    fn type_params_of(&self, name: &str) -> Vec<String> {
        self.generics.get(name).cloned().unwrap_or_default()
    }

    fn function(&mut self, func: &mut Function, outer: &[String]) {
        self.type_params = outer.to_vec();
        self.type_params
            .extend(func.type_params.iter().map(|(p, _)| p.clone()));
        for bound in &mut func.bounds {
            self.type_name(&mut bound.trait_name);
        }
        self.scopes.push(HashSet::new());
        for param in &mut func.params {
            self.ty(&mut param.ty);
            self.bind(&param.name, param.name_span);
        }
        self.ty(&mut func.ret);
        self.contracts(&mut func.contracts);
        self.block(&mut func.body);
        self.scopes.pop();
        self.type_params.clear();
    }

    /// The clauses of a function (v0.74), whose parameters are the
    /// innermost scope. An `ensures` also sees `result`.
    fn contracts(&mut self, contracts: &mut [Contract]) {
        for clause in contracts {
            let mut scope = HashSet::new();
            if clause.kind == ContractKind::Ensures {
                scope.insert(RESULT.to_string());
            }
            self.scopes.push(scope);
            self.expr(&mut clause.cond);
            self.scopes.pop();
        }
    }

    /// A type, trait, or `impl` target written by name: `alias.Name`, or
    /// one of the module's own.
    fn type_name(&self, name: &mut String) {
        if let Some((alias, member)) = name.split_once('.') {
            if self.aliases().contains_key(alias) {
                // A name the file lacks was reported; keep it unknown.
                *name = self.through(alias, member).unwrap_or_else(|| name.clone());
            }
        } else if !self.type_params.iter().any(|p| p == name) {
            // Only a type of the file's own takes the name of a type: a
            // function or constant named `date` or `money` leaves the
            // built-in type, as it does in a file run on its own.
            match self.own(name) {
                Some(member) if !member.kind.is_type() => {}
                _ => self.rename_use(name),
            }
        }
    }

    fn ty(&mut self, ty: &mut Type) {
        match ty {
            Type::Named(name, args) => {
                if let Some((alias, member)) = name.split_once('.') {
                    if self.aliases().contains_key(alias) && self.through(alias, member).is_none() {
                        *ty = Type::Error;
                        return;
                    }
                }
                self.type_name(name);
                // `money[EUR]` (v0.75): what follows `money` is a currency
                // code, never the name of a type, so a struct `EUR` of
                // this file or another does not change what it means.
                if name == "money" {
                    return;
                }
                for arg in args {
                    self.ty(arg);
                }
            }
            Type::Array(inner)
            | Type::Ref(inner)
            | Type::RefMut(inner)
            | Type::Set(inner)
            | Type::Secret(inner) => self.ty(inner),
            Type::Map(key, value) => {
                self.ty(key);
                self.ty(value);
            }
            Type::Fn(params, ret) => {
                for param in params {
                    self.ty(param);
                }
                self.ty(ret);
            }
            Type::Tuple(elems) => {
                for elem in elems {
                    self.ty(elem);
                }
            }
            // `dyn shapes.Shape` (v0.56): each trait as after `impl`. A name
            // the file lacks was reported; the type is then unknown.
            Type::Dyn(traits) => {
                for name in traits.iter_mut() {
                    if let Some((alias, member)) = name.split_once('.') {
                        if self.aliases().contains_key(alias)
                            && self.through(alias, member).is_none()
                        {
                            *ty = Type::Error;
                            return;
                        }
                    }
                    self.type_name(name);
                }
            }
            Type::Struct(..)
            | Type::Enum(..)
            | Type::Int
            | Type::Float
            | Type::Decimal
            | Type::Money(_)
            | Type::Date
            | Type::Range
            | Type::String
            | Type::Bool
            | Type::Param(_)
            | Type::Error => {}
        }
    }

    fn block(&mut self, block: &mut Block) {
        self.scopes.push(HashSet::new());
        for stmt in &mut block.stmts {
            self.stmt(stmt);
        }
        self.scopes.pop();
    }

    fn stmt(&mut self, stmt: &mut Stmt) {
        match stmt {
            Stmt::Let {
                name,
                name_span,
                ty,
                init,
                ..
            } => {
                self.expr(init);
                if let Some(ty) = ty {
                    self.ty(ty);
                }
                self.bind(name, *name_span);
            }
            Stmt::LetTuple { pattern, init, .. } => {
                self.expr(init);
                for (name, span) in pattern.binds() {
                    self.bind(name, span);
                }
            }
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
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.expr(cond);
                self.block(then_branch);
                match else_branch {
                    Some(ElseBranch::Block(block)) => self.block(block),
                    Some(ElseBranch::If(inner)) => self.stmt(inner),
                    None => {}
                }
            }
            Stmt::Repeat { count: e, body, .. } | Stmt::While { cond: e, body, .. } => {
                self.expr(e);
                self.block(body);
            }
            Stmt::For {
                name,
                name_span,
                index,
                pattern,
                iter,
                body,
                ..
            } => {
                self.expr(iter);
                self.scopes.push(HashSet::new());
                if let Some((index, span)) = index {
                    self.bind(index, *span);
                }
                match pattern {
                    Some(pattern) => {
                        for (name, span) in pattern.binds() {
                            self.bind(name, span);
                        }
                    }
                    None => self.bind(name, *name_span),
                }
                self.block(body);
                self.scopes.pop();
            }
            Stmt::Block { body, .. } => self.block(body),
            Stmt::Match {
                subject,
                arms,
                else_arm,
                ..
            } => self.arms(subject, arms, else_arm),
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
        }
    }

    fn arms(&mut self, subject: &mut Expr, arms: &mut [MatchArm], else_arm: &mut Option<Block>) {
        self.expr(subject);
        for arm in arms {
            self.scopes.push(HashSet::new());
            let mut names = Vec::new();
            self.pattern_binds(&arm.pattern, &mut names);
            for (name, span) in names {
                self.bind(&name, span);
            }
            if let Some(guard) = &mut arm.guard {
                self.expr(guard);
            }
            self.block(&mut arm.body);
            self.scopes.pop();
        }
        if let Some(block) = else_arm {
            self.block(block);
        }
    }

    /// The names a `match` pattern binds. A name spelled like a variant is
    /// taken for the variant, as it nearly always is.
    fn pattern_binds(&self, pattern: &Pattern, out: &mut Vec<(String, Span)>) {
        match pattern {
            Pattern::Name { name, span } => {
                if !self.variants.contains(name) {
                    out.push((name.clone(), *span));
                }
            }
            Pattern::Fields { fields, .. } => {
                for binding in fields {
                    self.pattern_binds(&binding.pattern, out);
                }
            }
            Pattern::Tuple { elems, .. } => {
                for elem in elems {
                    self.pattern_binds(elem, out);
                }
            }
            Pattern::Or { alts, .. } => {
                if let Some(first) = alts.first() {
                    self.pattern_binds(first, out);
                }
            }
            Pattern::At {
                name,
                name_span,
                pattern,
                ..
            } => {
                out.push((name.clone(), *name_span));
                self.pattern_binds(pattern, out);
            }
            Pattern::Literal(_) | Pattern::Range { .. } | Pattern::Wildcard(_) => {}
        }
    }

    fn expr(&mut self, expr: &mut Expr) {
        match expr {
            Expr::Name { name, span } => {
                // A local named like an alias was reported where it is
                // declared; its uses are the local's.
                if self.is_local(name) || self.ns.clashes[self.file].contains(name.as_str()) {
                } else if self.ns.listed_clashes[self.file].contains(name.as_str()) {
                    // Reported at the `import` (v0.64).
                    *expr = Expr::Error { span: *span };
                } else if self.aliases().contains_key(name.as_str()) {
                    self.diags.push((
                        *span,
                        format!("`{name}` is an import alias, not a value"),
                        format!("Name one of its items, such as `{name}.item`, or a local."),
                    ));
                    *expr = Expr::Error { span: *span };
                } else {
                    self.rename_use(name);
                }
            }
            Expr::Field {
                recv, field, span, ..
            } => {
                let alias = match recv.as_ref() {
                    Expr::Name { name, .. } if self.aliases().contains_key(name.as_str()) => {
                        Some(name.clone())
                    }
                    _ => None,
                };
                match alias {
                    Some(alias) => {
                        let span = *span;
                        *expr = match self.through(&alias, field) {
                            Some(name) => Expr::Name { name, span },
                            None => Expr::Error { span },
                        };
                    }
                    None => self.expr(recv),
                }
            }
            Expr::Struct {
                enum_name,
                name,
                name_span,
                fields,
                base,
                span,
            } => {
                let mut poisoned = false;
                match enum_name {
                    // `alias.Enum.Variant(...)`.
                    Some((qualified, _)) if qualified.contains('.') => {
                        let (alias, member) = qualified
                            .split_once('.')
                            .map(|(a, m)| (a.to_string(), m.to_string()))
                            .unwrap_or_default();
                        if self.aliases().contains_key(alias.as_str()) {
                            match self.through(&alias, &member) {
                                Some(internal) => *qualified = internal,
                                None => poisoned = true,
                            }
                        }
                    }
                    // `alias.Struct(...)`.
                    Some((alias, alias_span)) if self.aliases().contains_key(alias.as_str()) => {
                        match self.through(alias, name) {
                            Some(internal) => {
                                *name_span = alias_span.merge(*name_span);
                                *name = internal;
                                *enum_name = None;
                            }
                            None => poisoned = true,
                        }
                    }
                    Some((enum_name, _)) => self.rename_use(enum_name),
                    None => self.rename_use(name),
                }
                for init in fields.iter_mut() {
                    self.expr(&mut init.value);
                }
                if let Some(base) = base {
                    self.expr(base);
                }
                if poisoned {
                    *expr = Expr::Error { span: *span };
                }
            }
            Expr::Lambda {
                params, ret, body, ..
            } => {
                self.scopes.push(HashSet::new());
                for param in params.iter_mut() {
                    if let Some(ty) = &mut param.ty {
                        self.ty(ty);
                    }
                    self.bind(&param.name, param.name_span);
                }
                if let Some(ret) = ret {
                    self.ty(ret);
                }
                self.block(body);
                self.scopes.pop();
            }
            Expr::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.expr(cond);
                self.block(then_branch);
                if let Some(block) = else_branch {
                    self.block(block);
                }
            }
            Expr::Match {
                subject,
                arms,
                else_arm,
                ..
            } => self.arms(subject, arms, else_arm),
            Expr::Str { parts, .. } => {
                for part in parts {
                    if let StrPart::Expr(inner) = part {
                        self.expr(inner);
                    }
                }
            }
            Expr::Unary { expr: e, .. }
            | Expr::Try { expr: e, .. }
            | Expr::TempRef { expr: e, .. }
            | Expr::Clone { expr: e, .. }
            | Expr::Borrow { expr: e, .. } => self.expr(e),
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
                self.expr(left);
                self.expr(right);
            }
            Expr::Call { callee, args, .. } | Expr::Apply { callee, args, .. } => {
                self.expr(callee);
                for arg in args {
                    self.expr(arg);
                }
            }
            Expr::Array { elems, .. } | Expr::Tuple { elems, .. } | Expr::SetLit { elems, .. } => {
                for elem in elems {
                    self.expr(elem);
                }
            }
            Expr::MapLit { entries, .. } => {
                for (key, value) in entries {
                    self.expr(key);
                    self.expr(value);
                }
            }
            Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::FuncRef { .. }
            | Expr::ConstRef { .. }
            | Expr::Error { .. } => {}
        }
    }
}
