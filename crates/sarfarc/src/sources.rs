//! Loading a program from several files (v0.20).
//!
//! `import "path"` names a file relative to the importing file's directory.
//! Every file is loaded once, however many files import it, so chains,
//! diamonds, and cycles are all fine. All items share one namespace, except
//! those of a file only ever imported with an alias, `import "path" as name`
//! (v0.53), which [`namespaces`](crate::namespaces) keeps apart.
//!
//! File `i` is lexed from line `i * LINES_PER_FILE + 1`, so no two files
//! share a span (types and rewrites are keyed by span). [`SourceMap::fix`]
//! turns a diagnostic's line back into the file and line it came from.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use crate::ast::{ImportDecl, Item, Program};
use crate::diagnostics::{snippet_line, Diagnostic, ErrorId};
use crate::lexer::lex_at;
use crate::lines::lines;
use crate::namespaces::{self, LoadedFile, Namespaces};
use crate::parser::parse;
use crate::paths::canonicalize;
use crate::prelude::in_prelude;
use crate::run_options::Imports;
use crate::span::{Pos, Span};

/// Line numbers each file gets. Files past [`MAX_FILES`] would reach the
/// prelude's range.
const LINES_PER_FILE: u32 = 1_000_000;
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
}

impl SourceMap {
    /// The program's import aliases and modules (v0.53).
    pub fn namespaces(&self) -> &Namespaces {
        &self.namespaces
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
        if index == 0 {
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
        if let Some(fix) = &diag.suggested_fix {
            diag.suggested_fix = Some(self.namespaces.local_fix(index, fix));
        }
        diag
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

    pub fn fix_all(&self, diags: Vec<Diagnostic>) -> Vec<Diagnostic> {
        diags.into_iter().map(|d| self.fix(d)).collect()
    }
}

/// Parse `source` (the main file at `path`) and every file it imports.
/// On failure the diagnostics already point at the right files.
pub fn load(path: &str, source: &str) -> (Result<Program, Vec<Diagnostic>>, SourceMap) {
    load_with(path, source, &Imports::FileDir, &|_| None)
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
    let mut map = SourceMap {
        files: vec![(path.to_string(), source.to_string())],
        namespaces: Namespaces::default(),
    };
    // Each file loaded, by resolved path, with its load index.
    let mut seen: HashMap<PathBuf, usize> = HashMap::new();
    // Imports must stay inside one directory, so checking an untrusted
    // program cannot read (and echo) other files: the directory of the
    // file being run, or the one the caller chose. `main_dir` is where the
    // main file's own imports are resolved.
    let (root, main_dir) = match imports {
        Imports::FileDir => {
            seen.insert(key(Path::new(path)), 0);
            // A bare file name has an empty parent, which every path would
            // start with (v0.44 fix): use the working directory.
            let dir = Path::new(path)
                .parent()
                .filter(|dir| !dir.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            (Some(key(dir)), dir.to_path_buf())
        }
        Imports::Under(dir) => {
            // As if the main file were at `path` inside `dir`, so a cycle
            // back to it is recognised.
            seen.insert(key(&dir.join(path)), 0);
            (Some(key(dir)), dir.clone())
        }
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
        for item in parsed.program.items {
            match item {
                Item::Import(import) => {
                    let importer = Importer {
                        dir: &dir,
                        root: root.as_deref(),
                        file: &file,
                        text: &text,
                    };
                    match queue(&mut map, &mut seen, &importer, &import, open) {
                        Ok(target) => imports.push((import, Some(target))),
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
        Err(map.fix_all(diagnostics))
    };
    (result, map)
}

/// The file that contains an `import`.
struct Importer<'a> {
    dir: &'a Path,
    /// The directory every import must stay inside; `None` when imports
    /// are denied.
    root: Option<&'a Path>,
    file: &'a str,
    text: &'a str,
}

/// Add the file `import` names to the map, unless it is already there.
/// Either way, its load index.
fn queue(
    map: &mut SourceMap,
    seen: &mut HashMap<PathBuf, usize>,
    importer: &Importer<'_>,
    import: &ImportDecl,
    open: &dyn Fn(&Path) -> Option<String>,
) -> Result<usize, Box<Diagnostic>> {
    let fail = |message: String, fix: &str| {
        Box::new(Diagnostic::new(
            importer.file,
            importer.text,
            ErrorId::ImportError,
            import.span,
            message,
            Some(fix.to_string()),
        ))
    };
    let Some(root) = importer.root else {
        return Err(fail(
            format!(
                "cannot import `{}`: this program has no directory to import from",
                import.path
            ),
            "The source was given as text, without a directory for its imports, so none are read. Give that directory (for `sarfar mcp`, the `root` argument), or put the declarations in this source.",
        ));
    };
    let joined = importer.dir.join(&import.path);
    let on_disk = canonicalize(&joined);
    let target = on_disk
        .as_ref()
        .map_or_else(|_| resolve(&joined), Clone::clone);
    // An editor's buffer first (v0.47): it may not be on disk yet.
    let buffer = open(&target);
    if buffer.is_none() && on_disk.is_err() {
        return Err(fail(
            format!("cannot import `{}`: no such file", import.path),
            "Paths are relative to the importing file's directory. Check the name and that the file exists.",
        ));
    }
    if !target.starts_with(root) {
        return Err(fail(
            format!(
                "cannot import `{}`: it is outside the program's directory",
                import.path
            ),
            "Imports must stay inside the directory of the file you run (and its subdirectories). Move or copy the file there.",
        ));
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
    let text = match buffer {
        Some(text) => text,
        None => std::fs::read_to_string(&target).map_err(|_| {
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
    Ok(map.files.len() - 1)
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
