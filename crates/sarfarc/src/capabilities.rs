//! Capabilities declared in source (v0.52): `@allow(read)`,
//! `@allow(read: "data/")`, `@allow(write)`, `@allow(write: "out/")`,
//! since v0.67 `@allow(env)` and `@allow(env: "HOME")`, and since v0.86
//! `@allow(db_read: "shop")` and `@allow(db_write: "shop")`.
//!
//! The person who runs a program grants file access (`--allow-read[=DIR]`,
//! `--allow-write[=DIR]`, or `allow_read` / `allow_write` for `sarfar mcp`)
//! and environment variables (`--allow-env[=NAME,...]`, or `allow_env`).
//! A declaration never grants anything: it states what the code expects, so
//! that the checker can compare it with the calls (`check`, `SFR-E0075`)
//! and a run can compare it with the grant before anything runs (`grant`,
//! `SFR-E0076`). A grant wider than the declarations is narrowed to them.
//!
//! Declarations are opt-in in v0.52: a program none of whose files declares
//! anything is checked and run exactly as before. A database is new enough to
//! need none of that: a file that uses one always declares it, by its name.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ast::*;
use crate::diagnostics::{Diagnostic, ErrorId, MAX_DIAGNOSTICS};
use crate::lexer::lex;
use crate::parser::parse;
use crate::paths::canonicalize;
use crate::prelude::in_prelude;
use crate::run_options::{Access, EnvAccess, Imports, Interface, RunOptions};
use crate::sources::{file_index, local_line};
use crate::span::{Pos, Span};

/// One `@allow` declaration of the file that was checked or run, as
/// `sarfar check --output json` lists it (v0.52).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capability {
    /// `read`, `write`, (v0.67) `env`, or (v0.86) `db_read` and `db_write`.
    pub kind: String,
    /// The directory as written, or `null` for a bare declaration, which
    /// takes whatever directories the run grants.
    pub dir: Option<String>,
    /// The directory a grant must cover: `dir` inside the program's
    /// directory, written as a path from where the command runs (for
    /// `sarfar run`, the directory of the file as it was named), or for
    /// `sarfar mcp`, relative to `root` (v0.54), as its grants are. `null`
    /// for a bare declaration, and for a program given as text without a
    /// directory (`sarfar mcp` without `root`).
    pub path: Option<String>,
    /// For `@allow(env: "NAME")` (v0.67), the variable's name, which is
    /// what `--allow-env=` must list; `dir` and `path` are `null` then.
    /// For a database (v0.86), the name it is granted by. Left out of the
    /// JSON for a bare `@allow(env)` and for the file kinds, so their
    /// entries are what they were before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub file: String,
    pub span: Span,
}

/// The `@allow` declarations of a loaded program, each with the index of
/// the file it is in: 0 is the file you run.
#[derive(Debug, Clone, Default)]
pub(crate) struct Declared {
    /// The capabilities a run grants: `read`, `write`, `env`.
    decls: Vec<(usize, AllowDecl)>,
    /// `@allow(reveal)` (v0.76), which no run grants: checked against the
    /// calls of `reveal` always, whatever else the program declares.
    reveals: Vec<(usize, AllowDecl)>,
    /// `@allow(db_read: "shop")` and `@allow(db_write: "shop")` (v0.86),
    /// checked against the calls always, like `reveal`, and granted.
    databases: Vec<(usize, AllowDecl)>,
    /// Each file's path as loaded, by load index (v0.76).
    paths: Vec<String>,
    /// Every import that loaded: importing file, imported file, span.
    edges: Vec<(usize, usize, Span)>,
}

impl Declared {
    /// The declarations of `program`, as loaded with its imports.
    pub(crate) fn collect(program: &Program) -> Declared {
        let (decls, others): (Vec<_>, Vec<_>) = program
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Allow(decl) => Some((file_index(decl.span.start.line)?, decl.clone())),
                _ => None,
            })
            .partition(|(_, decl): &(usize, AllowDecl)| decl.kind.is_granted());
        let (databases, reveals) = others
            .into_iter()
            .partition(|(_, decl)| decl.kind.is_database());
        Declared {
            decls,
            reveals,
            databases,
            ..Declared::default()
        }
    }

    /// The path of loaded file `file` as a person is shown it: below the
    /// program's directory, as the file you run is named (relative to
    /// `root` under `sarfar mcp`), or as loaded when it is outside.
    fn shown_path(&self, file: usize, path: &str, imports: &Imports) -> String {
        let loaded = self.paths.get(file).cloned().unwrap_or_default();
        let (Some(base), Some(dir)) = (shown_base(path, imports), program_dir(path, imports))
        else {
            return loaded;
        };
        let real = if dir.as_os_str().is_empty() {
            canonicalize(Path::new("."))
        } else {
            canonicalize(&dir)
        };
        let Ok(real) = real else {
            return loaded;
        };
        match Path::new(&loaded).strip_prefix(&real) {
            Ok(rest) => {
                let parts: Vec<String> = rest
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                shown(&base, &parts)
            }
            Err(_) => loaded,
        }
    }

    /// The files of the program and its imports (v0.76), from the load.
    pub(crate) fn attach(&mut self, map: &crate::sources::SourceMap) {
        self.paths = map.files().map(|(path, _, _)| path.to_string()).collect();
        self.edges = map.import_edges().to_vec();
    }

    /// Whether the program declares capabilities at all. Without any, v0.52
    /// checks and runs it as before.
    pub(crate) fn any(&self) -> bool {
        !self.decls.is_empty() || !self.databases.is_empty()
    }

    /// The databases the file you run declares.
    fn main_databases(&self) -> impl Iterator<Item = &AllowDecl> {
        self.databases
            .iter()
            .filter(|(file, _)| *file == 0)
            .map(|(_, decl)| decl)
    }

    /// What the file with the load index `file` declares of the database
    /// `name`.
    pub(crate) fn database(&self, file: usize, name: &str) -> Option<&AllowDecl> {
        self.databases
            .iter()
            .filter(|(at, _)| *at == file)
            .map(|(_, decl)| decl)
            .find(|decl| {
                decl.dir
                    .as_ref()
                    .is_some_and(|(written, _)| written == name)
            })
    }

    /// The declarations of the file you run, which are the program's.
    fn main(&self) -> impl Iterator<Item = &AllowDecl> {
        self.decls
            .iter()
            .filter(|(file, _)| *file == 0)
            .map(|(_, decl)| decl)
    }

    /// Whether the declarations prove that the program changes nothing: no
    /// file and no database. They do when the file you run declares
    /// something and no `write` or `db_write`, since a run is then narrowed
    /// to what is declared; under `strict` also when it declares nothing,
    /// since every use must be declared. A program that declares nothing
    /// takes whatever the run grants, so nothing is proved of it.
    pub(crate) fn prove_read_only(&self, strict: bool) -> bool {
        let writes = |kind: AllowKind| matches!(kind, AllowKind::Write | AllowKind::DbWrite);
        (self.any() || strict)
            && !self
                .main()
                .chain(self.main_databases())
                .any(|decl| writes(decl.kind))
    }

    /// The program's declarations as `sarfar check --output json` lists
    /// them, for the file at `path` read as `imports` says.
    pub(crate) fn listed(&self, path: &str, imports: &Imports) -> Vec<Capability> {
        let base = shown_base(path, imports);
        // v0.76: `@allow(reveal)` of the file you run.
        // v0.76: `@allow(reveal)` of every file of the program, the file
        // you run first, each with its own path and line.
        let reveals: Vec<(usize, Capability)> = self
            .reveals
            .iter()
            .map(|(file, decl)| {
                let shown = match *file {
                    0 => path.to_string(),
                    _ => self.shown_path(*file, path, imports),
                };
                let mut span = decl.span;
                span.start.line = local_line(span.start.line);
                span.end.line = local_line(span.end.line);
                (
                    *file,
                    Capability {
                        kind: decl.kind.name().to_string(),
                        dir: None,
                        path: None,
                        name: None,
                        file: shown,
                        span,
                    },
                )
            })
            .collect();
        let mut listed = self
            .main()
            .chain(self.main_databases())
            .map(|decl| Capability {
                kind: decl.kind.name().to_string(),
                dir: decl
                    .dir
                    .as_ref()
                    .filter(|_| decl.kind.takes_dir())
                    .map(|(dir, _)| dir.clone()),
                path: match (&decl.dir, &base) {
                    (Some((dir, _)), Some(base)) if decl.kind.takes_dir() => {
                        components(dir).ok().map(|parts| shown(base, &parts))
                    }
                    _ => None,
                },
                name: decl
                    .dir
                    .as_ref()
                    .filter(|_| decl.kind == AllowKind::Env || decl.kind.is_database())
                    .map(|(name, _)| name.clone()),
                file: path.to_string(),
                span: decl.span,
            })
            .map(|cap| (0, cap))
            .chain(reveals)
            .collect::<Vec<_>>();
        // In source order, file by file: `@allow(reveal)` among the others.
        listed.sort_by_key(|(file, cap)| (*file, cap.span.start.line, cap.span.start.column));
        let listed: Vec<Capability> = listed.into_iter().map(|(_, cap)| cap).collect();
        listed
    }
}

// ------------------------------------------------------------ directories

/// What a declaration covers: every directory the run grants, or one
/// directory, as its parts below the program's directory; for `env`
/// (v0.67), every variable the run grants, or one variable.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Scope {
    Bare,
    Dir(Vec<String>),
    Name(String),
}

impl Scope {
    /// Whether everything `other` allows, this allows too.
    fn contains(&self, other: &Scope) -> bool {
        match (self, other) {
            (Scope::Bare, _) => true,
            (Scope::Dir(mine), Scope::Dir(theirs)) => theirs.starts_with(mine),
            // Names as written: the static check is the same on every
            // platform, though Windows would read `Home` as `HOME`.
            (Scope::Name(mine), Scope::Name(theirs)) => mine == theirs,
            _ => false,
        }
    }

    /// Whether this declaration of the file you run covers `import`, a
    /// declaration of the same kind in an imported file. A library's bare
    /// declaration leaves the directory to the program, so any covers it.
    fn covers_import(&self, import: &Scope) -> bool {
        *import == Scope::Bare || self.contains(import)
    }
}

/// Why a declared directory is refused.
enum BadDir {
    Empty,
    Absolute,
    /// `..` that leads above the program's directory.
    Escapes,
    /// `..` that comes back down, as in `a/../b`.
    DotDot,
    /// `@allow(env: "")` (v0.67).
    EmptyName,
    /// A name with `=` or a NUL in it, which no platform's environment
    /// can hold (v0.67).
    NotAName,
    /// `@allow(args: "...")` or `@allow(stdin: "...")` (v0.79), which
    /// take nothing.
    NoValue,
}

/// Why `name` cannot be an environment variable's name (v0.67), or `None`
/// when it can be: no platform allows an empty name or one with `=` or a
/// NUL character in it. Anything else is passed to the platform as it is.
pub(crate) fn env_name_problem(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        Some("the name is empty")
    } else if name.contains('=') {
        Some("the name has a `=` in it")
    } else if name.contains('\0') {
        Some("the name has a NUL character in it")
    } else {
        None
    }
}

/// The parts of a declared directory below the program's directory. `.`
/// and repeated or trailing `/` drop out, so `"./data/"` is `["data"]` and
/// `"."` is `[]`.
fn components(dir: &str) -> Result<Vec<String>, BadDir> {
    if dir.is_empty() {
        return Err(BadDir::Empty);
    }
    let mut parts = Vec::new();
    let mut depth: i64 = 0;
    let mut dotdot = false;
    for part in Path::new(dir).components() {
        match part {
            Component::Prefix(_) | Component::RootDir => return Err(BadDir::Absolute),
            Component::CurDir => {}
            Component::ParentDir => {
                dotdot = true;
                depth -= 1;
                if depth < 0 {
                    return Err(BadDir::Escapes);
                }
            }
            Component::Normal(name) => {
                depth += 1;
                parts.push(name.to_string_lossy().into_owned());
            }
        }
    }
    if dotdot {
        return Err(BadDir::DotDot);
    }
    Ok(parts)
}

fn scope(decl: &AllowDecl) -> Result<Scope, BadDir> {
    match &decl.dir {
        None => Ok(Scope::Bare),
        Some(_) if !decl.kind.takes_value() => Err(BadDir::NoValue),
        Some((name, _)) if !decl.kind.takes_dir() => {
            if name.is_empty() {
                Err(BadDir::EmptyName)
            } else if env_name_problem(name).is_some() {
                Err(BadDir::NotAName)
            } else {
                Ok(Scope::Name(name.clone()))
            }
        }
        Some((dir, _)) => components(dir).map(Scope::Dir),
    }
}

/// The program's directory as the caller named it, which a declared
/// directory is relative to: the directory of the file you run, or the
/// `root` of a program given as text. `None` when it has none.
fn program_dir(path: &str, imports: &Imports) -> Option<PathBuf> {
    match imports {
        Imports::FileDir | Imports::Snapshot(_) => Some(
            Path::new(path)
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default(),
        ),
        Imports::Under(root) => Some(root.clone()),
        Imports::Denied => None,
    }
}

/// Where the paths a person is shown start: the program's directory as
/// the caller named it, or nothing under a `root` (`sarfar mcp`), so that
/// they are relative to it (v0.54). An MCP client is not shown the
/// server's directories, and a relative `allow_read` directory is
/// relative to `root` too.
fn shown_base(path: &str, imports: &Imports) -> Option<PathBuf> {
    match imports {
        Imports::Under(_) => Some(PathBuf::new()),
        _ => program_dir(path, imports),
    }
}

/// `parts` below `base`, as a path to show and to pass to `--allow-read=`.
fn shown(base: &Path, parts: &[String]) -> String {
    let mut path = base.to_path_buf();
    for part in parts {
        path.push(part);
    }
    if path.as_os_str().is_empty() {
        ".".to_string()
    } else {
        path.display().to_string()
    }
}

// --------------------------------------------------------- the static check

/// A call of `read_file`, `write_file`, or `env` that needs a declaration.
struct Call {
    kind: AllowKind,
    /// The database a call names (v0.86). Its `kind` is then `db_write` when
    /// the call says that it writes, else `db_read`.
    database: Option<String>,
    /// The built-in called: `env` and, since v0.76, `env_secret` are both
    /// of the kind `env`.
    function: &'static str,
    span: Span,
}

/// The static check (`SFR-E0075`) of a program that declares capabilities,
/// on the type checker's rewritten program, where every call of a built-in
/// is a plain call by name and every body is present, default trait methods
/// included. `main_path` and `main_source` are the file you run; diagnostics
/// in imported files are pointed at them later by the source map.
///
/// Under strict mode (v0.79) the check runs whether or not the program
/// declares anything, and a call of `args` or `read_line` needs
/// `@allow(args)` or `@allow(stdin)` too; otherwise those two need none.
pub(crate) fn check(
    main_path: &str,
    main_source: &str,
    declared: &Declared,
    program: &Program,
    strict: bool,
) -> Vec<Diagnostic> {
    let calls = calls_in(program);
    let mut out = check_reveals(declared, &calls);
    out.extend(check_databases(main_path, declared, &calls));
    if declared.any() || strict {
        out.extend(check_granted(main_path, declared, &calls, strict));
    }
    // Sorted and cut before they are made into diagnostics, each of which
    // quotes its line of the source (limits, third review: 88,000 unused
    // declarations each indexed the lines of the whole source, 37 s).
    out.sort_by_key(|f| (f.1.start.line, f.1.start.column));
    out.truncate(MAX_DIAGNOSTICS);
    out.into_iter()
        .map(|(id, span, message, fix)| {
            Diagnostic::new(main_path, main_source, id, span, message, Some(fix))
        })
        .collect()
}

/// A diagnostic before it is made: its id, place, message, and fix.
type Finding = (ErrorId, Span, String, String);

/// `SFR-E0118` (v0.76). A file *discloses* when it calls `reveal`, or
/// imports, directly or through other files, a file that calls it. Every
/// file that discloses declares `@allow(reveal)`, and a file that does not
/// disclose may not declare it; a second declaration in one file is an
/// error too. The rule looks only at a file and what it imports, so a file
/// checks the same alone and imported, and the file you run declares it
/// exactly when the program can disclose. Always checked: `reveal` is new
/// in v0.76, so no older program calls it without a declaration.
fn check_reveals(declared: &Declared, calls: &[Call]) -> Vec<Finding> {
    let mut out = Vec::new();
    let emit = |out: &mut Vec<Finding>, span: Span, message: String, fix: String| {
        out.push((ErrorId::RevealNotDeclared, span, message, fix));
    };
    let reveals = &declared.reveals;
    for later in 0..reveals.len() {
        let (file, decl) = &reveals[later];
        if let Some((_, first)) = reveals[..later].iter().find(|(f, _)| f == file) {
            emit(
                &mut out,
                decl.span,
                format!(
                    "`@allow(reveal)` is declared twice: it means the same as `@allow(reveal)` on line {}",
                    local_line(first.span.start.line)
                ),
                "Remove one of the two.".to_string(),
            );
        }
    }
    let declares = |file: usize| reveals.iter().any(|(f, _)| *f == file);
    let reveal_calls: Vec<&Call> = calls
        .iter()
        .filter(|call| call.kind == AllowKind::Reveal)
        .collect();
    let calls_in_file = |file: usize| {
        reveal_calls
            .iter()
            .any(|c| file_index(c.span.start.line) == Some(file))
    };
    // Which files disclose: those that call `reveal`, then, until nothing
    // changes, those that import one that does (imports may form cycles).
    let files = declared
        .edges
        .iter()
        .flat_map(|(from, to, _)| [*from, *to])
        .chain(reveals.iter().map(|(f, _)| *f))
        .chain(
            reveal_calls
                .iter()
                .filter_map(|c| file_index(c.span.start.line)),
        )
        .max()
        .map_or(1, |most| most + 1);
    let mut discloses: Vec<bool> = (0..files).map(calls_in_file).collect();
    loop {
        let mut changed = false;
        for (from, to, _) in &declared.edges {
            if discloses[*to] && !discloses[*from] {
                discloses[*from] = true;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    // A call in a file that does not declare it.
    for call in &reveal_calls {
        let Some(file) = file_index(call.span.start.line) else {
            continue;
        };
        if !declares(file) {
            emit(
                &mut out,
                call.span,
                "this file calls `reveal` without declaring `@allow(reveal)`".to_string(),
                "Add the line `@allow(reveal)` at the top of this file. `reveal` is the one way a secret value leaves its type, so every file that calls it, or imports a file that does, says so where a reviewer reads first.".to_string(),
            );
        }
    }
    // A file that imports one that discloses, without a call of its own,
    // reported once, at the first such import.
    for file in 0..files {
        if !discloses[file] || declares(file) || calls_in_file(file) {
            continue;
        }
        let Some((_, to, span)) = declared
            .edges
            .iter()
            .filter(|(from, to, _)| *from == file && discloses[*to])
            .min_by_key(|(_, _, span)| (span.start.line, span.start.column))
        else {
            continue;
        };
        let name = declared
            .paths
            .get(*to)
            .map(|p| shown_file(p))
            .unwrap_or_default();
        emit(
            &mut out,
            *span,
            format!("this file imports `{name}`, which may show secret values with `reveal`, without declaring `@allow(reveal)`"),
            "Add the line `@allow(reveal)` at the top of this file. A file declares what it and the files it imports may disclose, so a reviewer sees it in the first lines of each file, and of the file you run.".to_string(),
        );
    }
    // A declaration that nothing needs.
    for (file, decl) in reveals {
        if discloses.get(*file).copied().unwrap_or(false) {
            continue;
        }
        if reveals.iter().find(|(f, _)| f == file).map(|(_, d)| d.span) != Some(decl.span) {
            continue;
        }
        emit(
            &mut out,
            decl.span,
            "`@allow(reveal)` is not used: nothing in this file calls `reveal`, and no file it imports does".to_string(),
            "Remove it. A reviewer reads it as \"this file may show secret values\", so it stands only where code calls `reveal` or imports code that does.".to_string(),
        );
    }
    out
}

/// The static check of `db_read` and `db_write` (v0.86), always made: a
/// file declares by its name every database its own code uses, and the file
/// you run those of the files it imports. The names are literals, so nothing
/// is left for the run to find out but whether the person granted them.
/// `db_write` allows what `db_read` does.
fn check_databases(main_path: &str, declared: &Declared, calls: &[Call]) -> Vec<Finding> {
    let mut out = Vec::new();
    let decls = &declared.databases;
    let calls: Vec<(usize, &Call, &String)> = calls
        .iter()
        .filter_map(|call| {
            Some((
                file_index(call.span.start.line)?,
                call,
                call.database.as_ref()?,
            ))
        })
        .collect();
    if decls.is_empty() && calls.is_empty() {
        return out;
    }
    let mut emit = |span: Span, message: String, fix: String| {
        out.push((ErrorId::CapabilityDeclaration, span, message, fix));
    };
    // What each file declares: the strongest declaration of each name.
    let mut strongest: std::collections::HashMap<(usize, &str), &AllowDecl> = Default::default();
    let mut sound: Vec<(usize, &AllowDecl, &String)> = Vec::new();
    for (file, decl) in decls {
        let kind = decl.kind.name();
        let name = match &decl.dir {
            Some((name, _)) if crate::db::is_name(name) => name,
            _ => {
                emit(
                    decl.dir.as_ref().map_or(decl.span, |(_, span)| *span),
                    format!("`{}` does not name a database", decl.text()),
                    format!("Write the name the program calls the database by, a letter followed by letters, digits, and `_`: `@allow({kind}: \"shop\")`. It is the name the person who runs the program grants it under."),
                );
                continue;
            }
        };
        match strongest.entry((*file, name)) {
            std::collections::hash_map::Entry::Vacant(free) => {
                free.insert(decl);
                sound.push((*file, decl, name));
            }
            std::collections::hash_map::Entry::Occupied(first) => emit(
                decl.span,
                format!(
                    "the database `{name}` is declared twice in this file, here and on line {}",
                    local_line(first.get().span.start.line)
                ),
                format!("Keep one: `@allow(db_write: \"{name}\")` when the file changes the database, which lets it read too, else `@allow(db_read: \"{name}\")`."),
            ),
        }
    }
    let covers =
        |decl: &AllowDecl, kind: AllowKind| decl.kind == kind || decl.kind == AllowKind::DbWrite;
    for (file, call, name) in &calls {
        let declares = strongest.get(&(*file, name.as_str()));
        if declares.is_some_and(|decl| covers(decl, call.kind)) {
            continue;
        }
        let wanted = format!("@allow({}: \"{name}\")", call.kind.name());
        let more = if *file == 0 {
            String::new()
        } else {
            format!(", and cover it in the file you run, `{main_path}`")
        };
        let function = call.function;
        match declares {
            Some(decl) => emit(
                call.span,
                format!("this call of `{function}` changes the database `{name}`, which this file only reads: `{}`", decl.text()),
                format!("Write `{wanted}` in place of `{}`{more}, or do not change the database here.", decl.text()),
            ),
            None => emit(
                call.span,
                format!("this file calls `{function}` on the database `{name}` without declaring `{wanted}`"),
                format!("Add `{wanted}` at the top of this file{more}. Every file declares the databases its own code uses, whatever else the program declares."),
            ),
        }
    }
    for (file, decl, name) in sound {
        if file != 0 {
            let main = strongest.get(&(0, name.as_str()));
            if !main.is_some_and(|main| covers(main, decl.kind)) {
                emit(
                    decl.span,
                    format!("`{}` is not covered by the file you run, `{main_path}`", decl.text()),
                    format!("Add `{}` to `{main_path}`{}: the file you run declares everything the program may touch.", decl.text(), match main {
                        Some(main) => format!(" in place of `{}`", main.text()),
                        None => String::new(),
                    }),
                );
            }
        }
        let used = calls
            .iter()
            .any(|(at, _, called)| *at == file && *called == name)
            || (file == 0
                && decls.iter().any(|(at, import)| {
                    *at != 0 && import.dir.as_ref().is_some_and(|(other, _)| other == name)
                }));
        if !used {
            emit(
                decl.span,
                format!("`{}` is not used: nothing in this file calls a built-in of databases on `{name}`{}", decl.text(), if file == 0 { ", and no imported file declares it" } else { "" }),
                "Remove it. A declaration asks the person who runs the program for access, so it asks only for what the code uses.".to_string(),
            );
        }
    }
    out
}

/// The file name of `path`, for a message.
fn shown_file(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned())
}

/// How many pairs of declarations the check of redundant declarations
/// compares at most (limits): 48,000 declarations took 29 s.
const MAX_PAIRS: u64 = 20_000_000;

/// The static check of `read`, `write`, and `env` (v0.52, v0.67).
fn check_granted(
    main_path: &str,
    declared: &Declared,
    calls: &[Call],
    strict: bool,
) -> Vec<Finding> {
    let mut out = Vec::new();
    let emit = |out: &mut Vec<Finding>, span: Span, message: String, fix: String| {
        out.push((ErrorId::CapabilityDeclaration, span, message, fix));
    };

    // Each declaration's scope; a malformed directory is reported and then
    // counts as covering everything, so it causes no further errors.
    let mut scopes: Vec<Option<Scope>> = Vec::new();
    for (_, decl) in &declared.decls {
        match scope(decl) {
            Ok(scope) => scopes.push(Some(scope)),
            Err(bad) => {
                let (message, fix) = bad_dir(decl, bad);
                let span = decl.dir.as_ref().map_or(decl.span, |(_, span)| *span);
                emit(&mut out, span, message, fix);
                scopes.push(None);
            }
        }
    }
    let decls = &declared.decls;
    let mut reported: HashSet<usize> = HashSet::new();

    // Two declarations of one file where one already allows the other.
    // Comparing every pair is the square of the declarations: past
    // `MAX_PAIRS` comparisons the rest are not compared (limits), which
    // only leaves out a report that a declaration is redundant.
    let mut pairs = 0u64;
    'pairs: for later in 0..decls.len() {
        for earlier in 0..later {
            pairs += 1;
            if pairs > MAX_PAIRS {
                break 'pairs;
            }
            let ((file_a, a), (file_b, b)) = (&decls[earlier], &decls[later]);
            if file_a != file_b || a.kind != b.kind {
                continue;
            }
            let (Some(scope_a), Some(scope_b)) = (&scopes[earlier], &scopes[later]) else {
                continue;
            };
            if reported.contains(&earlier) || reported.contains(&later) {
                continue;
            }
            let line = |decl: &AllowDecl| local_line(decl.span.start.line);
            if scope_a == scope_b {
                emit(
                    &mut out,
                    b.span,
                    format!(
                        "`{}` is declared twice: it means the same as `{}` on line {}",
                        b.text(),
                        a.text(),
                        line(a)
                    ),
                    "Remove one of the two.".to_string(),
                );
                reported.insert(later);
            } else if scope_a.contains(scope_b) || scope_b.contains(scope_a) {
                let (covered, by, at) = if scope_a.contains(scope_b) {
                    (later, a, b)
                } else {
                    (earlier, b, a)
                };
                emit(
                    &mut out,
                    at.span,
                    format!(
                        "`{}` is already covered by `{}` on line {}",
                        at.text(),
                        by.text(),
                        line(by)
                    ),
                    "Remove it: the other declaration already allows everything it does."
                        .to_string(),
                );
                reported.insert(covered);
            }
        }
    }

    // Every call needs a declaration of its kind in its own file.
    for call in calls.iter().filter(|call| call.kind.is_granted()) {
        let Some(file) = file_index(call.span.start.line) else {
            continue;
        };
        if call.kind.strict_only() && !strict {
            continue;
        }
        if decls
            .iter()
            .any(|(f, decl)| *f == file && decl.kind == call.kind)
        {
            continue;
        }
        let kind = call.kind.name();
        let more = if file == 0 {
            String::new()
        } else {
            format!(", and cover it in the file you run, `{main_path}`")
        };
        let what = if call.kind.strict_only() {
            format!("`@allow({kind})`")
        } else if call.kind.takes_dir() {
            format!("`@allow({kind}: \"dir/\")` for the directory it uses, or `@allow({kind})` for any directory the run grants")
        } else {
            format!("`@allow({kind}: \"NAME\")` for each variable it reads, or `@allow({kind})` for any variable the run grants")
        };
        emit(
            &mut out,
            call.span,
            format!(
                "this file calls `{}` without declaring `@allow({kind})`",
                call.function
            ),
            if strict {
                format!(
                    "Add {what}, at the top of this file{more}. Under `--strict` every file declares the access its own code uses."
                )
            } else {
                format!(
                    "Add {what}, at the top of this file{more}. Once a program declares capabilities, every file declares the access its own code uses."
                )
            },
        );
    }

    // The file you run covers every declaration of the files it imports.
    for (index, (file, decl)) in decls.iter().enumerate() {
        if *file == 0 || reported.contains(&index) {
            continue;
        }
        let Some(import) = &scopes[index] else {
            continue;
        };
        let covered = decls.iter().zip(&scopes).any(|((f, main), scope)| {
            *f == 0
                && main.kind == decl.kind
                && scope.as_ref().is_none_or(|s| s.covers_import(import))
        });
        if covered {
            continue;
        }
        let kind = decl.kind.name();
        let fix = match import {
            Scope::Bare if decl.kind.strict_only() => format!("Add `@allow({kind})` to `{main_path}`: the file you run declares everything the program may touch."),
            Scope::Bare if decl.kind.takes_dir() => format!("Add `@allow({kind})`, or `@allow({kind}: \"dir/\")` for the directory the program uses, to `{main_path}`: the file you run declares everything the program may touch."),
            Scope::Bare => format!("Add `@allow({kind})`, or `@allow({kind}: \"NAME\")` for each variable the program reads, to `{main_path}`: the file you run declares everything the program may touch."),
            Scope::Dir(_) => format!("Add `{}`, a directory that contains it, or `@allow({kind})` to `{main_path}`: the file you run declares everything the program may touch.", decl.text()),
            Scope::Name(_) => format!("Add `{}` or `@allow({kind})` to `{main_path}`: the file you run declares everything the program may touch.", decl.text()),
        };
        emit(
            &mut out,
            decl.span,
            format!(
                "`{}` is not covered by the file you run, `{main_path}`",
                decl.text()
            ),
            fix,
        );
        reported.insert(index);
    }

    // A declaration must be used: by a call in its file, or, in the file
    // you run, by a declaration of an imported file it covers.
    for (index, (file, decl)) in decls.iter().enumerate() {
        let Some(scope) = &scopes[index] else {
            continue;
        };
        if reported.contains(&index) {
            continue;
        }
        let called = calls
            .iter()
            .any(|call| call.kind == decl.kind && file_index(call.span.start.line) == Some(*file));
        let needed = *file == 0
            && decls
                .iter()
                .zip(&scopes)
                .any(|((f, import), import_scope)| {
                    *f != 0
                        && import.kind == decl.kind
                        && import_scope
                            .as_ref()
                            .is_some_and(|i| scope.covers_import(i))
                });
        if called || needed {
            continue;
        }
        let function = decl.kind.function();
        let reason = if *file == 0 {
            format!("nothing in this file calls `{function}`, and no imported file declares it")
        } else {
            format!("nothing in this file calls `{function}`")
        };
        emit(
            &mut out,
            decl.span,
            format!("`{}` is not used: {reason}", decl.text()),
            "Remove it. A declaration asks the person who runs the program for access, so it asks only for what the code uses.".to_string(),
        );
    }
    out
}

fn bad_dir(decl: &AllowDecl, bad: BadDir) -> (String, String) {
    let text = decl.text();
    let kind = decl.kind.name();
    match bad {
        BadDir::Empty => (
            format!("the directory of `{text}` is empty"),
            format!("Write `\".\"` for the program's own directory, or leave the directory out: `@allow({kind})`."),
        ),
        BadDir::Absolute => (
            format!("`{text}` names an absolute path"),
            "Write the directory relative to the directory of the file you run, such as `\"data/\"`. A declaration cannot reach outside the program's directory.".to_string(),
        ),
        BadDir::Escapes => (
            format!("`{text}` leads outside the program's directory"),
            format!("Declare a directory inside the directory of the file you run, such as `\"data/\"`, or `@allow({kind})` for any directory the run grants."),
        ),
        BadDir::DotDot => (
            format!("the directory of `{text}` has a `..` in it"),
            "Write the directory it names without `..`.".to_string(),
        ),
        BadDir::EmptyName => (
            format!("the name of `{text}` is empty"),
            format!("Write the variable's name, such as `@allow({kind}: \"HOME\")`, or leave the name out: `@allow({kind})`."),
        ),
        BadDir::NoValue => (
            format!("`{text}` names something, but `@allow({kind})` takes nothing"),
            format!("Write `@allow({kind})`: it allows `{}` as a whole.", decl.kind.function()),
        ),
        BadDir::NotAName => (
            format!("`{text}` is not the name of an environment variable: no platform allows `=` or a NUL character in one"),
            format!("Write the variable's name alone, such as `@allow({kind}: \"HOME\")`."),
        ),
    }
}

/// Every call of `read_file`, `write_file`, `env`, `env_secret`, and
/// `reveal` (v0.76) in the program's own files,
/// in program order. Calls in the prelude are left out (it has none).
fn calls_in(program: &Program) -> Vec<Call> {
    let mut walker = Walker {
        user_fns: user_functions(program),
        calls: Vec::new(),
    };
    // v0.76: the conditions of contracts too, where a call of `reveal`
    // counts like any other (a clause can do no input or output, so no
    // call of the other kinds is ever there).
    let clauses = |walker: &mut Walker, contracts: &[Contract]| {
        for contract in contracts {
            walker.expr(&contract.cond);
        }
    };
    for item in &program.items {
        match item {
            Item::Function(func) => {
                clauses(&mut walker, &func.contracts);
                walker.block(&func.body);
            }
            Item::Main(main) => walker.block(&main.body),
            Item::Test(test) => walker.block(&test.body),
            Item::Const(decl) => walker.expr(&decl.init),
            Item::Struct(decl) => {
                clauses(&mut walker, &decl.invariants);
                for field in &decl.fields {
                    if let Some(default) = &field.default {
                        walker.expr(default);
                    }
                }
            }
            Item::Impl(block) => {
                for method in &block.methods {
                    clauses(&mut walker, &method.contracts);
                    walker.block(&method.body);
                }
            }
            Item::Trait(decl) => {
                for method in &decl.methods {
                    clauses(&mut walker, &method.contracts);
                    if let Some(body) = &method.body {
                        walker.block(body);
                    }
                }
            }
            Item::Enum(_) | Item::Import(_) | Item::Allow(_) => {}
        }
    }
    let mut seen = HashSet::new();
    let mut calls = walker.calls;
    calls.retain(|call| !in_prelude(call.span.start.line) && seen.insert(call.span));
    calls.sort_by_key(|call| (call.span.start.line, call.span.start.column));
    calls
}

struct Walker {
    user_fns: HashSet<String>,
    calls: Vec<Call>,
}

impl Walker {
    fn block(&mut self, block: &Block) {
        for stmt in &block.stmts {
            self.stmt(stmt);
        }
    }

    fn stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let { init: e, .. }
            | Stmt::LetTuple { init: e, .. }
            | Stmt::Assign { value: e, .. }
            | Stmt::Echo { value: e, .. }
            | Stmt::Return { value: e, .. }
            | Stmt::Expr { expr: e, .. } => self.expr(e),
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
            Stmt::Repeat { count: e, body, .. }
            | Stmt::For { iter: e, body, .. }
            | Stmt::While { cond: e, body, .. } => {
                self.expr(e);
                self.block(body);
            }
            Stmt::Block { body, .. } => self.block(body),
            Stmt::Match {
                subject,
                arms,
                else_arm,
                ..
            } => self.arms(subject, arms, else_arm.as_ref()),
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
        }
    }

    fn arms(&mut self, subject: &Expr, arms: &[MatchArm], else_arm: Option<&Block>) {
        self.expr(subject);
        for arm in arms {
            if let Some(guard) = &arm.guard {
                self.expr(guard);
            }
            self.block(&arm.body);
        }
        if let Some(block) = else_arm {
            self.block(block);
        }
    }

    fn expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Call { callee, args, .. } => {
                if let Some(call) = database_call(callee, args, &self.user_fns) {
                    self.calls.push(call);
                } else if let Some(which) = builtin_target(callee, &self.user_fns) {
                    // v0.76: `env_secret` reads the environment as `env` does.
                    let kind = if which == Builtin::EnvSecret {
                        Some(AllowKind::Env)
                    } else if which == Builtin::ReadInput {
                        // `read_input` (v0.78) reads standard input as
                        // `read_line` does: `@allow(stdin)` under strict mode.
                        Some(AllowKind::Stdin)
                    } else {
                        AllowKind::WRITTEN
                            .into_iter()
                            .find(|k| k.builtin() == which)
                    };
                    if let Some(kind) = kind {
                        self.calls.push(Call {
                            kind,
                            database: None,
                            function: which.name(),
                            span: callee.span(),
                        });
                    }
                }
                self.expr(callee);
                for arg in args {
                    self.expr(arg);
                }
            }
            Expr::Apply { callee, args, .. } => {
                self.expr(callee);
                for arg in args {
                    self.expr(arg);
                }
            }
            Expr::Str { parts, .. } => {
                for part in parts {
                    if let StrPart::Expr(e) = part {
                        self.expr(e);
                    }
                }
            }
            Expr::Unary { expr: e, .. }
            | Expr::Try { expr: e, .. }
            | Expr::TempRef { expr: e, .. }
            | Expr::Clone { expr: e, .. }
            | Expr::Borrow { expr: e, .. }
            | Expr::Field { recv: e, .. } => self.expr(e),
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
            Expr::Array { elems, .. } | Expr::Tuple { elems, .. } | Expr::SetLit { elems, .. } => {
                for e in elems {
                    self.expr(e);
                }
            }
            Expr::Struct { fields, base, .. } => {
                for init in fields {
                    self.expr(&init.value);
                }
                if let Some(base) = base {
                    self.expr(base);
                }
            }
            Expr::MapLit { entries, .. } => {
                for (key, value) in entries {
                    self.expr(key);
                    self.expr(value);
                }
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
            } => self.arms(subject, arms, else_arm.as_ref()),
            Expr::Lambda { body, .. } => self.block(body),
            Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Name { .. }
            | Expr::FuncRef { .. }
            | Expr::ConstRef { .. }
            | Expr::Error { .. } => {}
        }
    }
}

// ----------------------------------------------------------------- the run

/// The call of a database (v0.86) that `callee(args)` is: of a built-in that
/// sends a statement, or of the prelude's `db_transaction`. The type checker
/// made sure that its name and its SQL are literals.
fn database_call(callee: &Expr, args: &[Expr], user_fns: &HashSet<String>) -> Option<Call> {
    let literal = |at: usize| match args.get(at)? {
        Expr::Str { parts, .. } => crate::ast::literal_text(parts),
        _ => None,
    };
    let which = builtin_target(callee, user_fns).filter(|which| which.is_sql());
    let transaction = matches!(callee, Expr::Name { name, span }
        if name == DB_TRANSACTION && !in_prelude(span.start.line));
    let (function, writes) = match which {
        Some(which) => (
            which.name(),
            which == Builtin::DbExecute
                || literal(1)
                    .and_then(|sql| crate::db::sql::read(&sql).ok())
                    .is_some_and(|sql| sql.verb == crate::db::sql::Verb::Changes),
        ),
        None if transaction => (DB_TRANSACTION, false),
        None => return None,
    };
    Some(Call {
        kind: if writes {
            AllowKind::DbWrite
        } else {
            AllowKind::DbRead
        },
        database: Some(literal(0)?),
        function,
        span: callee.span(),
    })
}

/// The prelude's function that runs a transaction (v0.86).
pub(crate) const DB_TRANSACTION: &str = "db_transaction";

/// What a run lacks for one declaration of the file you run.
enum Unmet<'a> {
    /// The run does not grant the database (v0.86), or, with `true`, only
    /// for reading.
    Database(&'a AllowDecl, &'a str, bool),
    /// No grant of the kind covers it: a bare declaration (`None`), or the
    /// directory, as shown, that a grant must cover.
    NotGranted(&'a AllowDecl, Option<String>),
    /// A directory, but the program has none to resolve it against.
    NoProgramDir(&'a AllowDecl),
    /// The directory it names is not there.
    Missing(&'a AllowDecl, String),
    /// A symbolic link leads it out of the program's directory.
    Escapes(&'a AllowDecl, PathBuf),
}

/// The run's file access, compared with the declarations of the file you
/// run before anything runs (v0.52). A program that declares nothing gets
/// `options` as they are. Otherwise each kind of access is narrowed to what
/// is declared: a bare declaration takes the grant as given, directories
/// take exactly those directories, and a kind that is not declared gets
/// nothing. A declaration the grant does not cover is `SFR-E0076`, one per
/// declaration, and nothing runs. Its fix names the grant in the words of
/// `options.interface`: the CLI's flag, or the argument of `sarfar mcp`'s
/// tool call (as v0.47's refusals do).
///
/// For `tests` a database that is not granted is left to the calls
/// (`SFR-E0126`): the tests of a file that never reach its database run
/// without one.
pub(crate) fn grant(
    path: &str,
    source: &str,
    declared: &Declared,
    options: &RunOptions,
    tests: bool,
) -> Result<RunOptions, Vec<Diagnostic>> {
    if !declared.any() {
        return Ok(options.clone());
    }
    let base = program_dir(path, &options.imports);
    let display_base = shown_base(path, &options.imports);
    let real_base = base.as_ref().map(|dir| {
        if dir.as_os_str().is_empty() {
            canonicalize(Path::new("."))
        } else {
            canonicalize(dir)
        }
    });
    let mut unmet = Vec::new();
    let mut narrowed = options.clone();
    narrowed.env = grant_env(declared, &options.env, &mut unmet);
    narrowed.databases.granted.clear();
    for decl in declared.main_databases() {
        let Some((name, _)) = &decl.dir else { continue };
        let granted = options.databases.named(name);
        let writes = decl.kind == AllowKind::DbWrite;
        match granted {
            // A wider grant is narrowed to what is declared.
            Some(database) if database.writes || !writes => {
                let mut database = database.clone();
                database.writes = writes;
                narrowed.databases.granted.push(database);
            }
            _ if tests && writes => narrowed.databases.wanted.push(name.clone()),
            _ if tests => {}
            _ => unmet.push(Unmet::Database(decl, name, granted.is_some())),
        }
    }
    for kind in [AllowKind::Read, AllowKind::Write] {
        let decls: Vec<&AllowDecl> = declared.main().filter(|d| d.kind == kind).collect();
        let granted = match kind {
            AllowKind::Read => &options.read,
            _ => &options.write,
        };
        let access = if decls.is_empty() {
            Access::Denied
        } else if let Some(bare) = decls.iter().find(|d| d.dir.is_none()) {
            if matches!(granted, Access::Denied) {
                unmet.push(Unmet::NotGranted(bare, None));
            }
            granted.clone()
        } else {
            let mut dirs = Vec::new();
            for decl in decls {
                let (Some(base), Some(real_base)) = (&base, &real_base) else {
                    unmet.push(Unmet::NoProgramDir(decl));
                    continue;
                };
                let parts = decl
                    .dir
                    .as_ref()
                    .and_then(|(dir, _)| components(dir).ok())
                    .unwrap_or_default();
                let display = shown(display_base.as_ref().unwrap_or(base), &parts);
                let real = match real_base {
                    Ok(real_base) => {
                        let mut joined = real_base.clone();
                        joined.extend(&parts);
                        canonicalize(&joined).ok().filter(|real| real.is_dir())
                    }
                    Err(_) => None,
                };
                let Some(real) = real else {
                    unmet.push(Unmet::Missing(decl, display));
                    continue;
                };
                if real_base.as_ref().is_ok_and(|b| !real.starts_with(b)) {
                    unmet.push(Unmet::Escapes(decl, real));
                    continue;
                }
                if covers(granted, &real) {
                    dirs.push(real);
                } else {
                    unmet.push(Unmet::NotGranted(decl, Some(display)));
                }
            }
            Access::Under(dirs)
        };
        match kind {
            AllowKind::Read => narrowed.read = access,
            _ => narrowed.write = access,
        }
    }
    if unmet.is_empty() {
        narrowed.declared = declared
            .main()
            .chain(declared.main_databases())
            .cloned()
            .collect();
        return Ok(narrowed);
    }
    let interface = options.interface;
    let all = lacking(&unmet, interface)
        .map(|all| format!(" Everything this run lacks: `{all}`."))
        .unwrap_or_default();
    Err(unmet
        .iter()
        .map(|u| {
            let (decl, message, fix) = describe_unmet(u, interface, &all);
            Diagnostic::new(
                path,
                source,
                ErrorId::CapabilityNotGranted,
                decl.span,
                message,
                Some(fix),
            )
        })
        .collect())
}

/// The environment a program that declares capabilities gets (v0.67),
/// with every `@allow(env...)` declaration of the file you run that
/// `granted` does not cover added to `unmet`. No declaration: nothing. A
/// bare one: the grant as given. Names: exactly those, each of which the
/// grant must allow.
fn grant_env<'a>(
    declared: &'a Declared,
    granted: &EnvAccess,
    unmet: &mut Vec<Unmet<'a>>,
) -> EnvAccess {
    let decls: Vec<&AllowDecl> = declared
        .main()
        .filter(|d| d.kind == AllowKind::Env)
        .collect();
    if decls.is_empty() {
        return EnvAccess::Denied;
    }
    if let Some(bare) = decls.iter().find(|d| d.dir.is_none()) {
        if matches!(granted, EnvAccess::Denied) || *granted == EnvAccess::Names(Vec::new()) {
            unmet.push(Unmet::NotGranted(bare, None));
        }
        return granted.clone();
    }
    let mut names = Vec::new();
    for decl in decls {
        let Some((name, _)) = &decl.dir else { continue };
        if granted.allows(name) {
            names.push(name.clone());
        } else {
            unmet.push(Unmet::NotGranted(decl, Some(name.clone())));
        }
    }
    EnvAccess::Names(names)
}

/// Whether `granted` lets the program at `real`, a resolved directory.
fn covers(granted: &Access, real: &Path) -> bool {
    match granted {
        Access::Denied => false,
        Access::Everywhere => true,
        Access::Under(roots) => roots.iter().any(|root| {
            canonicalize(root)
                .map(|root| real.starts_with(root))
                .unwrap_or(false)
        }),
    }
}

/// Every grant a run lacks, in one line to copy, when it lacks more than
/// one: the CLI's flags, or the tool call's arguments with the directories
/// of a kind in one list.
fn lacking(unmet: &[Unmet], interface: Interface) -> Option<String> {
    let missing: Vec<(AllowKind, Option<&str>)> = unmet
        .iter()
        .filter_map(|u| match u {
            Unmet::NotGranted(decl, dir) => Some((decl.kind, dir.as_deref())),
            // No tool call can grant one.
            Unmet::Database(decl, name, _) if interface == Interface::Cli => {
                Some((decl.kind, Some(*name)))
            }
            _ => None,
        })
        .collect();
    if missing.len() < 2 {
        return None;
    }
    Some(match interface {
        Interface::Cli => {
            let mut flags: Vec<String> = missing
                .iter()
                .filter(|(kind, _)| kind.takes_dir())
                .map(|(kind, dir)| match dir {
                    None => format!("{}[=DIR]", kind.flag()),
                    Some(dir) => format!("{}={dir}", kind.flag()),
                })
                .collect();
            // The names of `--allow-env` go in one list (v0.67).
            let env: Vec<Option<&str>> = missing
                .iter()
                .filter(|(kind, _)| *kind == AllowKind::Env)
                .map(|(_, name)| *name)
                .collect();
            if env.contains(&None) {
                flags.push(format!("{}[=NAME]", AllowKind::Env.flag()));
            } else if !env.is_empty() {
                let names: Vec<&str> = env.into_iter().flatten().collect();
                flags.push(format!("{}={}", AllowKind::Env.flag(), names.join(",")));
            }
            flags.extend(
                missing
                    .iter()
                    .filter(|(kind, _)| kind.is_database())
                    .filter_map(|(kind, name)| Some(database_flag(*kind, (*name)?))),
            );
            flags.join(" ")
        }
        Interface::Mcp => AllowKind::ALL
            .iter()
            .filter_map(|&kind| {
                let of_kind: Vec<Option<&str>> = missing
                    .iter()
                    .filter(|(k, _)| *k == kind)
                    .map(|(_, dir)| *dir)
                    .collect();
                if of_kind.is_empty() {
                    None
                } else if of_kind.contains(&None) {
                    Some(format!("\"{}\": true", kind.mcp_argument()))
                } else {
                    let dirs: Vec<String> =
                        of_kind.iter().flatten().map(|d| json_string(d)).collect();
                    Some(format!(
                        "\"{}\": [{}]",
                        kind.mcp_argument(),
                        dirs.join(", ")
                    ))
                }
            })
            .collect::<Vec<_>>()
            .join(", "),
    })
}

/// `text` as a quoted JSON string, for an argument to copy into a tool
/// call (v0.55): a Windows path's `\` is `\\` there.
pub(crate) fn json_string(text: &str) -> String {
    let mut out = String::from('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The flag that grants the database `name`, with the parts of its address
/// to fill in.
pub(crate) fn database_flag(kind: AllowKind, name: &str) -> String {
    format!("{} {name}=postgres://USER@localhost/DATABASE", kind.flag())
}

fn describe_unmet<'a>(
    unmet: &Unmet<'a>,
    interface: Interface,
    all: &str,
) -> (&'a AllowDecl, String, String) {
    match unmet {
        Unmet::Database(decl, name, reads) => (
            decl,
            format!(
                "`{}` is not granted{}, so the program did not start",
                decl.text(),
                if *reads { ", only to read" } else { "" }
            ),
            match interface {
                Interface::Cli => format!(
                    "Run it with `{}`, with the user and the database of your server; `?password_file=FILE` or `?password_env=NAME` at the end says where a password is (docs/databases.md).{all}",
                    database_flag(decl.kind, name)
                ),
                Interface::Mcp => format!("No tool of `sarfar mcp` gives a program a database: which server a name stands for is for a person to say, not for the caller. Run the program with `sarfar run {}`; `sarfar_check` checks it, and `sarfar_test` runs its tests that do not reach the database.", database_flag(decl.kind, name)),
            },
        ),
        Unmet::NotGranted(decl, dir) if decl.kind == AllowKind::Env => {
            let (flag, arg) = (AllowKind::Env.flag(), AllowKind::Env.mcp_argument());
            let fix = match (interface, dir) {
                (Interface::Cli, None) => format!(
                    "Run it with `{flag}` (every variable) or `{flag}=NAME` (that variable; separate several with commas).{all}"
                ),
                (Interface::Cli, Some(name)) => format!("Run it with `{flag}={name}`.{all}"),
                (Interface::Mcp, None) => format!(
                    "Pass `\"{arg}\": true` (every variable) or `\"{arg}\": [\"NAME\"]` (those variables) in the tool call.{all}"
                ),
                (Interface::Mcp, Some(name)) => format!(
                    "Pass `\"{arg}\": [{}]` in the tool call.{all}",
                    json_string(name)
                ),
            };
            (
                decl,
                format!(
                    "`{}` is not granted, so the program did not start",
                    decl.text()
                ),
                fix,
            )
        }
        Unmet::NotGranted(decl, dir) => {
            let kind = decl.kind;
            let fix = match (interface, dir) {
                (Interface::Cli, None) => format!(
                    "Run it with `{flag}` (any path) or `{flag}=DIR` (paths under DIR).{all}",
                    flag = kind.flag(),
                ),
                (Interface::Cli, Some(dir)) => {
                    format!("Run it with `{}={dir}`.{all}", kind.flag())
                }
                (Interface::Mcp, None) => format!(
                    "Pass `\"{arg}\": true` (any path) or `\"{arg}\": [\"DIR\"]` (paths under DIR) in the tool call.{all}",
                    arg = kind.mcp_argument(),
                ),
                (Interface::Mcp, Some(dir)) => format!(
                    "Pass `\"{}\": [{}]` in the tool call.{all}",
                    kind.mcp_argument(),
                    json_string(dir)
                ),
            };
            (
                decl,
                format!(
                    "`{}` is not granted, so the program did not start",
                    decl.text()
                ),
                fix,
            )
        }
        Unmet::NoProgramDir(decl) => (
            decl,
            format!(
                "`{}` names a directory, but this program has no directory to find it in, so it did not start",
                decl.text()
            ),
            match interface {
                Interface::Cli => format!(
                    "Give the program a directory, or declare `@allow({})` without one.",
                    decl.kind.name()
                ),
                Interface::Mcp => format!(
                    "Pass the `root` argument, the directory the program's directories are relative to, or declare `@allow({})` without one.",
                    decl.kind.name()
                ),
            },
        ),
        Unmet::Missing(decl, display) => (
            decl,
            format!(
                "`{}` names `{display}`, which is not a directory, so the program did not start",
                decl.text()
            ),
            "Create the directory, or declare one that exists.".to_string(),
        ),
        Unmet::Escapes(decl, real) => (
            decl,
            match interface {
                Interface::Cli => format!(
                    "`{}` leads outside the program's directory through a symbolic link, to `{}`, so the program did not start",
                    decl.text(),
                    real.display()
                ),
                // Not where to: the client is not shown the server's
                // directories (v0.54).
                Interface::Mcp => format!(
                    "`{}` leads outside `root` through a symbolic link, so the program did not start",
                    decl.text()
                ),
            },
            "Declare a directory that is inside the program's directory without following links.".to_string(),
        ),
    }
}

// ----------------------------------------------------------------- editors

/// The `@allow` declaration at `line`, `column` (1-based, columns in
/// Unicode scalars) of the file at `path`, and what it allows, as Markdown
/// for an editor's hover (v0.52). Only this file is read.
pub fn allow_at(path: &str, source: &str, line: u32, column: u32) -> Option<(Span, String)> {
    crate::on_compiler_stack(|| {
        let lexed = lex(path, source);
        let parsed = parse(path, source, lexed.tokens);
        let at = Pos::new(line, column);
        parsed.program.items.iter().find_map(|item| match item {
            Item::Allow(decl)
                if (decl.span.start.line, decl.span.start.column) <= (at.line, at.column)
                    && (at.line, at.column) < (decl.span.end.line, decl.span.end.column) =>
            {
                Some((decl.span, hover(decl)))
            }
            _ => None,
        })
    })
}

fn hover(decl: &AllowDecl) -> String {
    let kind = decl.kind;
    let (verb, flag, mcp) = (kind.name(), kind.flag(), kind.mcp_argument());
    let function = kind.function();
    let head = format!(
        "`{}`\n\nCode in this file may call `{function}`.",
        decl.text()
    );
    // v0.76.
    if kind == AllowKind::Reveal {
        return format!(
            "{head} `reveal(s)` takes a secret value out of its `secret[T]`, after which it can be shown, written, or returned: this file may disclose secret values. No run grants it, and it grants nothing; it is the mark a reviewer looks for. In an imported file, the file you run must declare it too."
        );
    }
    if kind.strict_only() {
        let what = if kind == AllowKind::Args {
            "the arguments the program is run with"
        } else {
            "standard input"
        };
        return format!(
            "{head} It reads {what}, which nothing needs to grant. Only `--strict` (v0.79) requires the declaration; there every file that calls `{function}` declares it, and the file you run covers its imports'."
        );
    }
    if kind.is_database() {
        let name = decl.dir.as_ref().map_or("...", |(name, _)| name);
        let what = if kind == AllowKind::DbRead {
            "Code in this file may read the database"
        } else {
            "Code in this file may read and change the database"
        };
        return format!(
            "`{}`\n\n{what} `{name}` with `db_query`, `db_query_one`, `db_query_optional`{} and `db_transaction`. The person who runs the program says which server `{name}` is and grants it (`{flag} {name}=postgres://USER@localhost/DATABASE`); without a grant the program does not start.{} In an imported file, the file you run must declare it too.",
            decl.text(),
            if kind == AllowKind::DbRead { "," } else { ", `db_execute`," },
            if kind == AllowKind::DbRead { " Every transaction is `READ ONLY`, which the database enforces." } else { "" },
        );
    }
    if !kind.takes_dir() {
        return match &decl.dir {
            Some((name, _)) => format!(
                "{head} In the file you run, it lets the program read the environment variable `{name}`, and only when the run grants it (`{flag}` or `{flag}={name}`, or `{mcp}` for `sarfar mcp`); a wider grant is narrowed to it. In an imported file, the file you run must declare it too, or `@allow(env)`."
            ),
            None => format!(
                "{head} In the file you run, it lets the program read any variable the run's grant allows (`{flag}` or `{flag}=NAME,...`, or `{mcp}` for `sarfar mcp`); without a grant the program does not start. In an imported file, any `@allow(env)` declaration of the file you run covers it."
            ),
        };
    }
    match &decl.dir {
        Some((dir, _)) => format!(
            "{head} In the file you run, it lets the program {verb} files under `{dir}`, relative to the program's directory, and only when the run grants that directory (`{flag}`, or `{mcp}` for `sarfar mcp`); a wider grant is narrowed to it. In an imported file, the file you run must declare a directory that contains it."
        ),
        None => format!(
            "{head} In the file you run, it lets the program {verb} files wherever the run's grant allows (`{flag}` or `{flag}=DIR`, or `{mcp}` for `sarfar mcp`); without a grant the program does not start. In an imported file, any `@allow({verb})` declaration of the file you run covers it."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decls(source: &str) -> Declared {
        let lexed = lex("t.sfr", source);
        let parsed = parse("t.sfr", source, lexed.tokens);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        Declared::collect(&parsed.program)
    }

    #[test]
    fn directories_are_parts_below_the_program() {
        let parts = |dir: &str| components(dir).ok();
        assert_eq!(parts("data"), Some(vec!["data".to_string()]));
        assert_eq!(parts("./data//in/"), Some(vec!["data".into(), "in".into()]));
        assert_eq!(parts("."), Some(vec![]));
        assert!(matches!(components(""), Err(BadDir::Empty)));
        assert!(matches!(components("/x"), Err(BadDir::Absolute)));
        assert!(matches!(components(".."), Err(BadDir::Escapes)));
        assert!(matches!(components("a/../.."), Err(BadDir::Escapes)));
        assert!(matches!(components("a/../b"), Err(BadDir::DotDot)));
    }

    #[test]
    fn env_names_are_checked_as_names_not_paths() {
        let name = |n: &str| Scope::Name(n.to_string());
        assert!(Scope::Bare.contains(&name("HOME")));
        assert!(name("HOME").contains(&name("HOME")));
        assert!(!name("HOME").contains(&name("Home")));
        assert!(!name("HOME").contains(&Scope::Bare));
        assert!(name("HOME").covers_import(&Scope::Bare));
        assert!(env_name_problem("HOME").is_none());
        assert!(env_name_problem("a/../b").is_none());
        assert!(env_name_problem("").is_some());
        assert!(env_name_problem("A=B").is_some());
        assert!(env_name_problem("A\0B").is_some());
    }

    #[test]
    fn scopes_contain_and_cover() {
        let dir = |parts: &[&str]| Scope::Dir(parts.iter().map(|p| p.to_string()).collect());
        assert!(Scope::Bare.contains(&dir(&["a"])));
        assert!(!dir(&["a"]).contains(&Scope::Bare));
        assert!(dir(&["a"]).contains(&dir(&["a", "b"])));
        assert!(!dir(&["a", "b"]).contains(&dir(&["a"])));
        assert!(!dir(&["a"]).contains(&dir(&["ab"])));
        assert!(dir(&[]).contains(&dir(&["x"])));
        // A library's bare declaration leaves the directory to the program.
        assert!(dir(&["a"]).covers_import(&Scope::Bare));
        assert!(!dir(&["a"]).covers_import(&dir(&["b"])));
    }

    #[test]
    fn an_undeclared_kind_gets_nothing_even_when_granted() {
        // The checker already refuses a call without a declaration; the run
        // narrows anyway, so no grant reaches past the declarations.
        let declared = decls("@allow(read)\n");
        let options = RunOptions {
            read: Access::Everywhere,
            write: Access::Everywhere,
            env: EnvAccess::All,
            ..RunOptions::default()
        };
        let narrowed = grant("t.sfr", "", &declared, &options, false).unwrap();
        assert!(matches!(narrowed.read, Access::Everywhere));
        assert!(matches!(narrowed.write, Access::Denied));
        // v0.67: nor the environment.
        assert_eq!(narrowed.env, EnvAccess::Denied);
        let names = grant("t.sfr", "", &decls("@allow(env: \"A\")\n"), &options, false).unwrap();
        assert_eq!(names.env, EnvAccess::Names(vec!["A".to_string()]));
        // Without declarations, the grant is used as given.
        let none = decls("main {\n    echo(1)\n}\n");
        let same = grant("t.sfr", "", &none, &options, false).unwrap();
        assert!(matches!(same.write, Access::Everywhere));
        assert_eq!(same.env, EnvAccess::All);
    }

    #[test]
    fn a_directory_in_a_tool_call_argument_is_a_json_string() {
        // v0.55: a Windows path is valid JSON once its `\` are escaped.
        assert_eq!(json_string(r"C:\Users\me\data"), r#""C:\\Users\\me\\data""#);
        assert_eq!(json_string("/tmp/a \"b\""), r#""/tmp/a \"b\"""#);
        assert_eq!(json_string("a\tb\u{1}"), r#""a\u0009b\u0001""#);
        assert_eq!(json_string("café"), "\"café\"");
    }
}
