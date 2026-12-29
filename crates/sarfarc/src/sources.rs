//! Loading a program from several files (v0.20).
//!
//! `import "path"` names a file relative to the importing file's directory.
//! Every file is loaded once, however many files import it, so chains,
//! diamonds, and cycles are all fine. All items share one namespace, except
//! those of a file only ever imported with an alias, `import "path" as name`
//! (v0.53), or only with a list, `import "path" (name)` (v0.60), which
//! [`namespaces`] keeps apart.
//!
//! Inside a package (v0.59), a directory with a `sarfar.toml` at or above
//! the main file, `import "geo:shapes.sfr"` names a file of the dependency
//! `geo` ([`crate::package`]), and every file stays inside its own
//! package's directory: the main file's package for its files, and each
//! dependency's for its own.
//!
//! File `i` is lexed from line `i * LINES_PER_FILE + 1`, so no two files
//! share a span (types and rewrites are keyed by span). [`SourceMap::fix`]
//! turns a diagnostic's line back into the file and line it came from.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ast::{ImportDecl, Item, Program};
use crate::diagnostics::{snippet_line, Diagnostic, ErrorId, MAX_DIAGNOSTICS};
use crate::docs::Docs;
use crate::lexer::lex_at;
use crate::lines::lines;
use crate::namespaces::{self, LoadedFile, Namespaces};
use crate::package::{self, Graph};
use crate::parser::parse;
use crate::paths::canonicalize;
use crate::prelude::in_prelude;
use crate::run_options::Imports;
use crate::span::{Pos, Span};

/// Line numbers each file gets. Files past [`MAX_FILES`] would reach the
/// prelude's range.
const LINES_PER_FILE: u32 = 1_000_000;

/// The most lines a source file may have (v0.76: checked by the lexer for
/// every file, the one you run, imported files, editor buffers, and the
/// text of the `sarfar mcp` tools), so that no line of a program reaches
/// the next file's numbers or the prelude's ([`in_prelude`]).
pub const MAX_LINES: u32 = LINES_PER_FILE - 1;

// Every line of every file stays below the prelude's first line.
const _: () = assert!(
    (MAX_FILES as u64) * (LINES_PER_FILE as u64) <= crate::prelude::PRELUDE_FIRST_LINE as u64
);
const MAX_FILES: usize = 999;

/// The line number within its own file, for messages that mention a line.
/// (Spans are mapped back by [`SourceMap::fix`]; message text is not.)
pub fn local_line(line: u32) -> u32 {
    if in_prelude(line) {
        line
    } else {
        line % LINES_PER_FILE
    }
}

/// True for a line of the main file, the one being checked or run, not of
/// a file it imports or of the prelude (v0.47).
pub fn in_main_file(line: u32) -> bool {
    line < LINES_PER_FILE
}

/// Which file of the program, in load order, a line of the loaded program
/// is in: 0 for the main file (v0.52). `None` for the prelude and for code
/// the compiler generates.
pub fn file_index(line: u32) -> Option<usize> {
    if in_prelude(line) {
        None
    } else {
        Some((line / LINES_PER_FILE) as usize)
    }
}

/// Every file of one program, in load order. The first is the main file.
pub struct SourceMap {
    files: Vec<(String, String)>,
    namespaces: Namespaces,
    /// Every import that loaded (v0.76): the importing file, the file it
    /// names, and the span of the `import`, by load index.
    imports: Vec<(usize, usize, Span)>,
    /// The same imports by the path each one writes, for [`Snapshot`].
    named: Vec<(usize, String, usize)>,
    /// The package of the main file and its dependencies, if it is in one.
    package: Option<Graph>,
    /// The doc comments of every file that parsed (v0.94).
    docs: Docs,
}

/// The whole text of a program that loaded: every file, and which file
/// each `import` names. A program loaded again from it
/// ([`Imports::Snapshot`]) is the program that was loaded then, whatever
/// has become of its files since: no file is read, not even a manifest or
/// a lock. `sarfar serve` checks a program once, when it starts, and does
/// every call from the snapshot of what it checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    /// The files in load order, the main file first: the path as
    /// diagnostics name it, and the text.
    files: Vec<(String, String)>,
    /// For each `import`: the load index of the file it is in, the path it
    /// writes, and the load index of the file that is.
    imports: Vec<(usize, String, usize)>,
}

impl Snapshot {
    /// The path and the text of the main file.
    pub fn main(&self) -> (&str, &str) {
        self.files
            .first()
            .map_or(("", ""), |(path, text)| (path.as_str(), text.as_str()))
    }

    /// Every file, the main file first, with its text.
    pub fn files(&self) -> impl Iterator<Item = (&str, &str)> {
        self.files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
    }

    /// The load index of the file that `path`, imported by the file with
    /// the load index `from`, names.
    fn target(&self, from: usize, path: &str) -> Option<usize> {
        self.imports
            .iter()
            .find(|(importer, written, _)| *importer == from && written == path)
            .map(|(_, _, target)| *target)
            .filter(|target| *target < self.files.len())
    }
}

impl SourceMap {
    /// The package the main file is in, with its dependencies.
    pub fn package(&self) -> Option<&Graph> {
        self.package.as_ref()
    }

    /// Every import that loaded, as (importing file, imported file, span
    /// of the `import`), by load index (v0.76).
    pub fn import_edges(&self) -> &[(usize, usize, Span)] {
        &self.imports
    }

    /// The program's text as it was loaded.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            files: self.files.clone(),
            imports: self.named.clone(),
        }
    }

    /// The program's import aliases and modules (v0.53).
    pub fn namespaces(&self) -> &Namespaces {
        &self.namespaces
    }

    /// The program's doc comments (v0.94).
    pub fn docs(&self) -> &Docs {
        &self.docs
    }

    /// Problems with import aliases and `pub` (v0.53), pointing at their
    /// files. They belong with the type checker's diagnostics: loading
    /// still gives a program, so editors keep working.
    pub fn name_diagnostics(&self) -> &[Diagnostic] {
        &self.namespaces.diagnostics
    }

    /// Point a diagnostic at the file and line it belongs to.
    pub fn fix(&self, mut diag: Diagnostic) -> Diagnostic {
        let line = diag.span.start.line;
        if in_prelude(line) {
            return diag;
        }
        let index = (line / LINES_PER_FILE) as usize;
        // Items an import list brings in, named in the message and the types
        // as the file names them (v0.64).
        self.listed_names(index, &mut diag);
        if index == 0 {
            // Names an import list brings in, as the file writes them (v0.60).
            if let Some(fix) = &diag.suggested_fix {
                diag.suggested_fix = Some(self.namespaces.local_fix(0, fix));
            }
            return diag;
        }
        let Some((path, source)) = self.files.get(index) else {
            return diag;
        };
        let base = index as u32 * LINES_PER_FILE;
        diag.file = path.clone();
        diag.span.start.line -= base;
        if diag.span.end.line >= base {
            diag.span.end.line -= base;
        }
        diag.snippet = snippet_line(source, diag.span);
        // A fix inside a module writes its items as that file does (v0.53).
        // So does the message of `SFR-E0099`, which quotes the division
        // the fix rewrites (v0.71): one spelling for both.
        if diag.id == crate::diagnostics::ErrorId::InexactDivision.code() {
            diag.message = self.namespaces.local_fix(index, &diag.message);
        }
        if let Some(fix) = &diag.suggested_fix {
            diag.suggested_fix = Some(self.namespaces.local_fix(index, fix));
        }
        diag
    }

    /// `diag`, from the file at load index `file`, with the items that
    /// file's import lists bring in written by the names it uses (v0.64).
    fn listed_names(&self, file: usize, diag: &mut Diagnostic) {
        let ns = &self.namespaces;
        diag.message = ns.listed_names(file, &diag.message);
        for text in [
            &mut diag.expected_type,
            &mut diag.actual_type,
            &mut diag.missing_case,
        ]
        .into_iter()
        .flatten()
        {
            *text = ns.listed_names(file, text);
        }
    }

    /// The file a span of the loaded program is in, and the span with that
    /// file's own line numbers (v0.39). `None` for the prelude.
    pub fn locate(&self, span: Span) -> Option<(String, Span)> {
        if in_prelude(span.start.line) {
            return None;
        }
        let index = (span.start.line / LINES_PER_FILE) as usize;
        let (path, _) = self.files.get(index)?;
        let base = index as u32 * LINES_PER_FILE;
        let local = Span::new(
            Pos::new(span.start.line - base, span.start.column),
            Pos::new(span.end.line.saturating_sub(base), span.end.column),
        );
        Some((path.clone(), local))
    }

    /// Every file in load order (the main file first), with its text and
    /// the line its first line has in the loaded program (v0.43).
    pub fn files(&self) -> impl Iterator<Item = (&str, &str, u32)> {
        self.files
            .iter()
            .enumerate()
            .map(|(i, (path, text))| (path.as_str(), text.as_str(), i as u32 * LINES_PER_FILE + 1))
    }

    /// Every file and its text, in load order.
    pub(crate) fn texts(&self) -> Vec<(String, String)> {
        self.files()
            .map(|(file, text, _)| (file.to_string(), text.to_string()))
            .collect()
    }

    pub fn fix_all(&self, diags: Vec<Diagnostic>) -> Vec<Diagnostic> {
        diags.into_iter().map(|d| self.fix(d)).collect()
    }
}

/// Parse `source` (the main file at `path`) and every file it imports.
/// On failure the diagnostics already point at the right files.
pub fn load(path: &str, source: &str) -> (Result<Program, Vec<Diagnostic>>, SourceMap) {
    load_with(path, source, &Imports::FileDir, &|_| None)
}

thread_local! {
    /// The most bytes of source a load reads, the file given and its
    /// imports together (limits): set by the caller for each load, see
    /// [`with_source_limit`].
    static SOURCE_LIMIT: std::cell::Cell<u64> = const { std::cell::Cell::new(DEFAULT_SOURCE) };
}

/// The source a check, run, test, or format takes when nothing else is
/// said (limits): 16 MiB, the program and its imports together. A strict
/// one takes 1 MiB (`crate::DEFAULT_STRICT_SOURCE`).
pub const DEFAULT_SOURCE: u64 = 16 << 20;

fn source_limit() -> u64 {
    SOURCE_LIMIT.with(std::cell::Cell::get)
}

/// Run `work` with `limit` as the source limit of the loads it makes.
pub fn with_source_limit<R>(limit: u64, work: impl FnOnce() -> R) -> R {
    let before = SOURCE_LIMIT.with(|cell| cell.replace(limit));
    let out = work();
    SOURCE_LIMIT.with(|cell| cell.set(before));
    out
}

/// `SFR-E0046`: more source than the limit.
pub(crate) fn too_much_source(
    file: &str,
    text: &str,
    span: Span,
    total: u64,
    limit: u64,
) -> Diagnostic {
    Diagnostic::new(
        file,
        text,
        ErrorId::TooDeep,
        span,
        format!(
            "the program's source is more than {limit} bytes, its imports included ({total} bytes read or about to be)"
        ),
        Some(format!(
            "Split the program, or raise the limit: `--max-source {}` (`\"max_source\": {}` under `sarfar mcp`).",
            total.next_power_of_two(),
            total.next_power_of_two()
        )),
    )
}

/// Like [`load`], with imports read as `imports` says (v0.44), and an
/// imported file for which `open` has text (an editor's unsaved buffer,
/// v0.43) read from there, not from disk. `open` gets the file's resolved
/// path ([`resolve`]). Since v0.47 such a file need not exist on disk (a
/// new file the editor has not saved yet), but it must still be inside the
/// allowed directory. `sarfar run`, `check`, and `mcp` pass no buffers, so
/// they read the disk only.
pub fn load_with(
    path: &str,
    source: &str,
    imports: &Imports,
    open: &dyn Fn(&Path) -> Option<String>,
) -> (Result<Program, Vec<Diagnostic>>, SourceMap) {
    let how = imports;
    // The source limit (limits) is tested before anything is lexed: the
    // file given, then each import before it is read.
    let limit = source_limit();
    if source.len() as u64 > limit {
        let map = SourceMap {
            files: vec![(path.to_string(), String::new())],
            namespaces: Namespaces::default(),
            imports: Vec::new(),
            named: Vec::new(),
            package: None,
            docs: Docs::default(),
        };
        let diagnostic = too_much_source(path, "", Span::point(1, 1), source.len() as u64, limit);
        return (Err(vec![diagnostic]), map);
    }
    let mut map = SourceMap {
        files: vec![(path.to_string(), source.to_string())],
        namespaces: Namespaces::default(),
        imports: Vec::new(),
        named: Vec::new(),
        package: None,
        docs: Docs::default(),
    };
    // The package the main file is in (v0.59), and its dependencies. A
    // manifest that cannot be used stops the load: nothing in the package
    // would mean what it says.
    let graph = match find_package(path, imports) {
        None => None,
        Some(Ok(graph)) => Some(graph),
        Some(Err(diagnostics)) => return (Err(diagnostics), map),
    };
    map.package = graph.clone();
    // The package each loaded file belongs to, by index into the graph.
    let mut owners: Vec<usize> = vec![0];
    // Each file loaded, by resolved path, with its load index.
    let mut seen: HashMap<PathBuf, usize> = HashMap::new();
    // Imports must stay inside one directory, so checking an untrusted
    // program cannot read (and echo) other files: the directory of the
    // file being run, or the one the caller chose. `main_dir` is where the
    // main file's own imports are resolved.
    let (root, main_dir) = match imports {
        Imports::FileDir => {
            seen.insert(key(Path::new(path)), 0);
            let dir = main_dir_of(path);
            // Inside a package, its root (v0.59).
            let root = match &graph {
                Some(graph) => graph.root().root.clone(),
                None => key(dir),
            };
            (Some(root), dir.to_path_buf())
        }
        Imports::Under(dir) => {
            // As if the main file were at `path` inside `dir`, so a cycle
            // back to it is recognised.
            seen.insert(key(&dir.join(path)), 0);
            (Some(key(dir)), dir.clone())
        }
        // Nothing is resolved: the snapshot says which file each names.
        Imports::Snapshot(_) => (None, PathBuf::new()),
        Imports::Denied => (None, PathBuf::new()),
    };
    let mut diagnostics = Vec::new();
    let mut loaded: Vec<LoadedFile> = Vec::new();
    let mut index = 0;
    while index < map.files.len() {
        let (file, text) = map.files[index].clone();
        let first_line = index as u32 * LINES_PER_FILE + 1;
        let lexed = lex_at(&file, &text, first_line);
        if !lexed.diagnostics.is_empty() {
            diagnostics.extend(lexed.diagnostics);
            index += 1;
            continue;
        }
        let tokens = lexed.tokens.clone();
        let parsed = parse(&file, &text, lexed.tokens);
        if parsed.diagnostics.is_empty() {
            map.docs.add(
                &file,
                &parsed.program.items,
                &text,
                &lexed.comments,
                first_line,
            );
        }
        diagnostics.extend(parsed.diagnostics);
        let dir = if index == 0 {
            main_dir.clone()
        } else {
            Path::new(&file)
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default()
        };
        let mut items = Vec::new();
        let mut imports = Vec::new();
        // A dependency's files stay inside the dependency (v0.59).
        let owner = owners[index];
        let own_root = match (&graph, owner) {
            (Some(graph), 1..) => Some(graph.packages[owner].root.clone()),
            _ => root.clone(),
        };
        for item in parsed.program.items {
            match item {
                // Past the cap on diagnostics (limits: 66,194 failed
                // imports wrote 21 MB in 35 s), the rest are not read.
                Item::Import(import) if diagnostics.len() >= MAX_DIAGNOSTICS => {
                    imports.push((import, None));
                }
                Item::Import(import) => {
                    let importer = Importer {
                        dir: &dir,
                        root: own_root.as_deref(),
                        file: &file,
                        text: &text,
                        graph: graph.as_ref(),
                        owner,
                        imports: how,
                    };
                    let found = match how {
                        Imports::Snapshot(snapshot) => {
                            from_snapshot(&mut map, &mut owners, snapshot, index, &importer, &import)
                        }
                        _ => queue(&mut map, &mut seen, &mut owners, &importer, &import, open),
                    };
                    match found {
                        Ok(target) => {
                            map.imports.push((index, target, import.span));
                            map.named.push((index, import.path.clone(), target));
                            imports.push((import, Some(target)));
                        }
                        Err(diag) => {
                            diagnostics.push(*diag);
                            imports.push((import, None));
                        }
                    }
                }
                Item::Main(main) if index > 0 => diagnostics.push(Diagnostic::new(
                    &file,
                    &text,
                    ErrorId::ImportError,
                    main.span,
                    "an imported file cannot have a `main` block",
                    Some("Keep `main` in the file you run, and only declarations in the files it imports.".into()),
                )),
                item => items.push(item),
            }
        }
        loaded.push(LoadedFile {
            path: file,
            text,
            items,
            imports,
            tokens,
        });
        index += 1;
    }
    let result = if diagnostics.is_empty() {
        // Imported declarations first, then the main file's, with the
        // names of import aliases resolved (v0.53).
        let (items, mut found) = namespaces::resolve(loaded);
        found.diagnostics = map.fix_all(std::mem::take(&mut found.diagnostics));
        map.namespaces = found;
        Ok(Program { items })
    } else {
        diagnostics.truncate(MAX_DIAGNOSTICS);
        Err(map.fix_all(diagnostics))
    };
    (result, map)
}

/// The load index of the file `import`, in the file with the load index
/// `from`, names, as `snapshot` recorded it. The same texts are loaded in
/// the same order, so a file not loaded yet is the next one.
fn from_snapshot(
    map: &mut SourceMap,
    owners: &mut Vec<usize>,
    snapshot: &Snapshot,
    from: usize,
    importer: &Importer<'_>,
    import: &ImportDecl,
) -> Result<usize, Box<Diagnostic>> {
    match snapshot.target(from, &import.path) {
        Some(target) if target < map.files.len() => Ok(target),
        Some(target) if target == map.files.len() => {
            map.files.push(snapshot.files[target].clone());
            owners.push(0);
            Ok(target)
        }
        _ => Err(Box::new(Diagnostic::new(
            importer.file,
            importer.text,
            ErrorId::ImportError,
            import.span,
            format!(
                "cannot import `{}`: it is not among the files that were loaded when the program was checked",
                import.path
            ),
            Some("Check the program again from its files.".into()),
        ))),
    }
}

/// The file that contains an `import`.
struct Importer<'a> {
    dir: &'a Path,
    /// The directory every import must stay inside; `None` when imports
    /// are denied.
    root: Option<&'a Path>,
    file: &'a str,
    text: &'a str,
    /// The package the main file is in, if it is in one (v0.59).
    graph: Option<&'a Graph>,
    /// The package of the importing file, as an index into `graph`.
    owner: usize,
    /// How imports are read.
    imports: &'a Imports,
}

/// The directory of the main file at `path`, as typed. A bare file name
/// has an empty parent, which every path would start with (v0.44 fix):
/// the working directory.
fn main_dir_of(path: &str) -> &Path {
    Path::new(path)
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

/// The package of the main file at `path` (v0.59), read as `imports`
/// reads imports: for the CLI and the language server, the nearest
/// `sarfar.toml` at or above the file's directory; for `sarfar mcp` with a
/// `root`, the one in `root`, and nothing outside `root`; with imports
/// denied, none. `None` outside a package.
pub fn find_package(path: &str, imports: &Imports) -> Option<Result<Graph, Vec<Diagnostic>>> {
    match imports {
        Imports::FileDir => {
            let manifest = package::find_manifest(main_dir_of(path))?;
            let shown = manifest.display().to_string();
            Some(Graph::load(&manifest, &shown, None))
        }
        Imports::Under(root) => {
            let manifest = root.join(package::MANIFEST);
            manifest
                .is_file()
                .then(|| Graph::load(&manifest, package::MANIFEST, Some(root)))
        }
        // What the package allowed was settled when the snapshot was made.
        Imports::Snapshot(_) | Imports::Denied => None,
    }
}

/// Add the file `import` names to the map, unless it is already there.
/// Either way, its load index.
fn queue(
    map: &mut SourceMap,
    seen: &mut HashMap<PathBuf, usize>,
    owners: &mut Vec<usize>,
    importer: &Importer<'_>,
    import: &ImportDecl,
    open: &dyn Fn(&Path) -> Option<String>,
) -> Result<usize, Box<Diagnostic>> {
    let fail_as = |id: ErrorId, message: String, fix: &str| {
        Box::new(Diagnostic::new(
            importer.file,
            importer.text,
            id,
            import.span,
            message,
            Some(fix.to_string()),
        ))
    };
    let fail = |message: String, fix: &str| fail_as(ErrorId::ImportError, message, fix);
    let Some(mut root) = importer.root else {
        return Err(fail(
            format!(
                "cannot import `{}`: this program has no directory to import from",
                import.path
            ),
            "The source was given as text, without a directory for its imports, so none are read. Give that directory (for `sarfar mcp`, the `root` argument), or put the declarations in this source.",
        ));
    };
    // `name:path` names a file of a dependency (v0.59).
    let mut base = importer.dir;
    let mut relative = import.path.as_str();
    let mut owner = importer.owner;
    let mut within = match importer.graph {
        Some(graph) if !matches!(importer.imports, Imports::Under(_)) || owner > 0 => {
            Within::Package(&graph.packages[owner].name)
        }
        _ => Within::Program,
    };
    if let Some((name, rest)) = package::dependency_import(&import.path) {
        match importer.graph {
            Some(graph) => {
                let Some(dep) = graph.dependency(importer.owner, name) else {
                    let package = &graph.packages[importer.owner];
                    let declared: Vec<String> = package
                        .dependencies
                        .iter()
                        .map(|(dep, _)| format!("`{dep}`"))
                        .collect();
                    let declares = if declared.is_empty() {
                        "declares no dependencies".to_string()
                    } else {
                        format!("declares {}", declared.join(", "))
                    };
                    return Err(fail_as(
                        ErrorId::Dependency,
                        format!(
                            "cannot import `{}`: `{name}` is not a dependency of the package `{}`",
                            import.path, package.name
                        ),
                        &format!(
                            "`{}` {declares}. Add `{name} = {{ path = \"../{name}\" }}` under `[dependencies]` there, with the path to the package `{name}`, or import from a dependency it declares.",
                            package.manifest_file
                        ),
                    ));
                };
                if rest.is_empty() {
                    return Err(fail(
                        format!("cannot import `{}`: it names no file of `{name}`", import.path),
                        &format!("Write the file's path inside the dependency after the colon, such as `{name}:lib.sfr`."),
                    ));
                }
                let package = &graph.packages[dep];
                base = &package.root;
                root = &package.root;
                relative = rest;
                owner = dep;
                within = Within::Dependency(name);
            }
            None if !importer.dir.join(&import.path).exists() => {
                return Err(fail_as(
                    ErrorId::Dependency,
                    format!(
                        "cannot import `{}`: `{name}:` names a dependency, and this file is not in a package",
                        import.path
                    ),
                    &format!(
                        "Dependencies are declared in a package's `sarfar.toml`, which this file's directory and those above it do not have. Create one at the package's root with `[package]` (`name`, `version`) and `[dependencies]` `{name} = {{ path = \"../{name}\" }}`, or import the file by its path."
                    ),
                ));
            }
            // Outside a package, a path is a path, as before v0.59: a file
            // whose name holds a colon.
            None => {}
        }
    }
    let joined = base.join(relative);
    let on_disk = canonicalize(&joined);
    let target = on_disk
        .as_ref()
        .map_or_else(|_| resolve(&joined), Clone::clone);
    // An editor's buffer first (v0.47): it may not be on disk yet.
    let buffer = open(&target);
    if buffer.is_none() && on_disk.is_err() {
        let fix = match within {
            Within::Dependency(name) => format!("A path after `{name}:` is relative to the root of the dependency `{name}`, the directory of its sarfar.toml. Check the name and that the file exists."),
            _ => "Paths are relative to the importing file's directory. Check the name and that the file exists.".to_string(),
        };
        return Err(fail(
            format!("cannot import `{}`: no such file", import.path),
            &fix,
        ));
    }
    if !target.starts_with(root) {
        return Err(match within {
            Within::Program => fail(
                format!(
                    "cannot import `{}`: it is outside the program's directory",
                    import.path
                ),
                "Imports must stay inside the directory of the file you run (and its subdirectories). Move or copy the file there.",
            ),
            Within::Package(name) => fail(
                format!(
                    "cannot import `{}`: it is outside the package `{name}`",
                    import.path
                ),
                "A package's files import only files inside the package's directory, the one with its sarfar.toml. To use another package's files, declare it under `[dependencies]` and import `name:path`.",
            ),
            Within::Dependency(name) => fail(
                format!(
                    "cannot import `{}`: it is outside the dependency `{name}`",
                    import.path
                ),
                &format!("A path after `{name}:` must stay inside the directory of the dependency `{name}`."),
            ),
        });
    }
    if let Some(index) = seen.get(&target) {
        return Ok(*index);
    }
    // Claimed before reading, so a file that cannot be read is reported
    // once. The index is only used when every file loads.
    seen.insert(target.clone(), map.files.len());
    if map.files.len() >= MAX_FILES {
        return Err(fail(
            format!("a program can have at most {MAX_FILES} files"),
            "Combine some files.",
        ));
    }
    // Counted before the file is read (limits).
    let held: u64 = map.files.iter().map(|(_, text)| text.len() as u64).sum();
    let size = match &buffer {
        Some(text) => text.len() as u64,
        None => std::fs::metadata(&target).map_or(0, |m| m.len()),
    };
    let limit = source_limit();
    if held.saturating_add(size) > limit {
        return Err(Box::new(too_much_source(
            importer.file,
            importer.text,
            import.span,
            held.saturating_add(size),
            limit,
        )));
    }
    let text = match buffer {
        Some(text) => text,
        None => crate::paths::read_text(&target).map_err(|_| {
            fail(
                format!("cannot import `{}`: not a readable text file", import.path),
                "Import a `.sfr` source file.",
            )
        })?,
    };
    if lines(&text).count() >= LINES_PER_FILE as usize {
        return Err(fail(
            format!(
                "cannot import `{}`: a file may have at most {} lines",
                import.path,
                LINES_PER_FILE - 1
            ),
            "Split the file.",
        ));
    }
    map.files.push((target.display().to_string(), text));
    owners.push(owner);
    Ok(map.files.len() - 1)
}

/// Which directory an import must stay inside, for its message.
#[derive(Clone, Copy)]
enum Within<'a> {
    /// The directory of the file being run, or `root` under `sarfar mcp`.
    Program,
    /// The root of this package (v0.59).
    Package(&'a str),
    /// The root of the dependency an import names (v0.59).
    Dependency(&'a str),
}

/// The identity of a file: its resolved path when it exists.
fn key(path: &Path) -> PathBuf {
    resolve(path)
}

/// A path with `..` and symbolic links resolved, as far as it exists, and
/// the rest appended (v0.47): the path a file will have once it is saved,
/// so an editor's unsaved buffer and the import that names it agree.
/// Relative paths are taken from the working directory. This is the key
/// to compare files by: a file reached through a symbolic link (on macOS,
/// `/var` is a link to `/private/var`) is the same file. On Windows it has
/// no `\\?\` prefix (v0.55, [`crate::paths`]), so it can be shown.
pub fn resolve(path: &Path) -> PathBuf {
    if let Ok(real) = canonicalize(path) {
        return real;
    }
    let absolute = std::env::current_dir()
        .map(|dir| dir.join(path))
        .unwrap_or_else(|_| path.to_path_buf());
    let parts: Vec<Component<'_>> = absolute.components().collect();
    for split in (1..parts.len()).rev() {
        let prefix: PathBuf = parts[..split].iter().collect();
        let Ok(mut out) = canonicalize(&prefix) else {
            continue;
        };
        // What is left does not exist, so it holds no link: `..` there
        // only removes the name before it.
        for part in &parts[split..] {
            match part {
                Component::ParentDir => {
                    out.pop();
                }
                Component::Normal(name) => out.push(name),
                _ => {}
            }
        }
        return out;
    }
    absolute
}

/// The editor's open files by resolved path (v0.47), as `open` for
/// [`load_with`].
pub(crate) struct Buffers(HashMap<PathBuf, String>);

impl Buffers {
    pub(crate) fn new(open: &[(String, String)]) -> Buffers {
        Buffers(
            open.iter()
                .map(|(path, text)| (resolve(Path::new(path)), text.clone()))
                .collect(),
        )
    }

    /// The text of the open file at `path`, a resolved path.
    pub(crate) fn text(&self, path: &Path) -> Option<String> {
        self.0.get(path).cloned()
    }
}
