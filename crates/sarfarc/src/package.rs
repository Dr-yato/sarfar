//! Packages (v0.59): a manifest, `sarfar.toml`, at the root of a package,
//! dependencies on other packages by local path, and a lockfile,
//! `sarfar.lock`, that records what each dependency was when it was locked.
//!
//! There is no registry and no network: a dependency is a directory on the
//! same disk, named by a path relative to the manifest that declares it.
//! An import reaches into a dependency with the dependency's name and a
//! colon, `import "geo:shapes.sfr" as shapes`, and every file of a package
//! stays inside its own package's directory ([`crate::sources`]).
//!
//! `sarfar.toml` is read by [`Manifest::parse`] (`SFR-E0083` for anything
//! it does not take), the dependencies are followed by [`Graph::load`]
//! (`SFR-E0084`), and the lock is computed by [`lock_entries`], written by
//! [`render_lock`], and compared by [`check_lock`].

pub(crate) mod sha256;
mod toml;

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::diagnostics::{io_diagnostic, Diagnostic, ErrorId};
use crate::paths::canonicalize;
use crate::span::{Pos, Span};
use toml::{Entry, Value};

/// The manifest's file name, at the root of a package.
pub const MANIFEST: &str = "sarfar.toml";
/// The lockfile's name, beside the manifest.
pub const LOCK: &str = "sarfar.lock";
/// The file `sarfar run` runs in a package whose manifest names no `main`.
pub const DEFAULT_MAIN: &str = "main.sfr";
/// The version of the lock format [`render_lock`] writes.
pub const LOCK_VERSION: i64 = 1;

/// What `sarfar.toml` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    /// The file `sarfar run` runs, relative to the package's root, as
    /// written; `None` for [`DEFAULT_MAIN`].
    pub main: Option<String>,
    /// `[dependencies]`, in the order written.
    pub dependencies: Vec<DependencySpec>,
}

/// `name = { path = "..." }` under `[dependencies]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencySpec {
    pub name: String,
    /// As written, relative to the manifest's directory.
    pub path: String,
    /// Where the name is in the manifest.
    pub name_span: Span,
    /// Where the path's string is.
    pub path_span: Span,
}

/// Whether `name` can name a package: a letter, then letters, digits, `_`,
/// or `-`. The rule of `sarfar new`.
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Whether `name` can name a dependency: a [`valid_name`] of at least two
/// characters, so that `name:` at the start of an import is never a
/// Windows drive such as `C:`.
pub fn valid_dependency_name(name: &str) -> bool {
    valid_name(name) && name.len() >= 2
}

/// Whether `version` is `x.y.z`: three whole numbers, without leading
/// zeros.
pub fn valid_version(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty()
                && part.len() <= 9
                && part.bytes().all(|b| b.is_ascii_digit())
                && (part.len() == 1 || !part.starts_with('0'))
        })
}

/// The dependency and the path inside it that an import names, when it
/// names one: `"geo:shapes.sfr"` is `("geo", "shapes.sfr")`. The name must
/// be a [`valid_dependency_name`], so a Windows path (`C:\x.sfr`, `C:x`),
/// a path with a directory before the colon (`./a:b.sfr`, `lib/a:b`), and
/// a plain relative path are never dependencies.
pub fn dependency_import(path: &str) -> Option<(&str, &str)> {
    let (name, rest) = path.split_once(':')?;
    valid_dependency_name(name).then_some((name, rest))
}

impl Manifest {
    /// Read a manifest. Every problem is `SFR-E0083`, pointing at its line
    /// in `file`: a line outside the TOML subset (`docs/packages.md`) stops at the
    /// first, and every other problem is reported.
    pub fn parse(file: &str, text: &str) -> Result<Manifest, Vec<Diagnostic>> {
        let mut errors = Errors {
            file,
            text,
            found: Vec::new(),
        };
        let sections = match toml::parse(text) {
            Ok(sections) => sections,
            Err(err) => {
                errors.at(
                    Span::point(err.line, err.column),
                    format!("sarfar.toml is not valid: {}", err.message),
                    "sarfar.toml takes a small part of TOML: `[package]` and `[dependencies]` tables of `key = \"value\"` lines, and `name = { path = \"../dir\" }` for a dependency. See docs/packages.md.",
                );
                return Err(errors.found);
            }
        };
        let mut package: Option<&toml::Section> = None;
        let mut dependencies = Vec::new();
        for section in &sections {
            match section.name.as_str() {
                "" => {
                    for entry in &section.entries {
                        errors.at_key(
                            entry,
                            format!("`{}` is outside a table", entry.key),
                            "Every key belongs under `[package]` (`name`, `version`, `main`) or `[dependencies]`.",
                        );
                    }
                }
                "package" => package = Some(section),
                "dependencies" => {
                    for entry in &section.entries {
                        if let Some(dep) = dependency(entry, &mut errors) {
                            dependencies.push(dep);
                        }
                    }
                }
                other => errors.at(
                    Span::new(
                        Pos::new(section.line, 2),
                        Pos::new(section.line, 2 + other.chars().count() as u32),
                    ),
                    format!("unknown table `[{other}]`"),
                    "sarfar.toml has two tables, `[package]` and `[dependencies]`. Dependencies are local paths: there is no registry, no network, and no other kind of dependency.",
                ),
            }
        }
        let Some(package) = package else {
            errors.at(
                Span::point(1, 1),
                "sarfar.toml has no `[package]` table",
                "Start it with `[package]`, then `name = \"app\"` and `version = \"0.1.0\"` on their own lines.",
            );
            return Err(errors.found);
        };
        let header = Span::new(
            Pos::new(package.line, 1),
            Pos::new(package.line, "[package]".len() as u32 + 1),
        );
        let mut name = None;
        let mut version = None;
        let mut main = None;
        for entry in &package.entries {
            let text = match (&entry.value, entry.key.as_str()) {
                (Value::Str(text), "name" | "version" | "main") => text.clone(),
                (_, "name" | "version" | "main") => {
                    errors.at_value(
                        entry,
                        format!(
                            "`{}` must be a string, not {}",
                            entry.key,
                            entry.value.kind()
                        ),
                        "Write the value in double quotes.",
                    );
                    continue;
                }
                (_, key) => {
                    errors.at_key(
                        entry,
                        format!("unknown key `{key}` in `[package]`"),
                        "`[package]` takes `name`, `version`, and `main`.",
                    );
                    continue;
                }
            };
            match entry.key.as_str() {
                "name" if !valid_name(&text) => errors.at_value(
                    entry,
                    format!("`{text}` is not a package name"),
                    "A package name starts with a letter and has only letters, digits, `_`, and `-`.",
                ),
                "name" => name = Some(text),
                "version" if !valid_version(&text) => errors.at_value(
                    entry,
                    format!("`{text}` is not a version"),
                    "A version is three whole numbers, `major.minor.patch`, such as `0.1.0`.",
                ),
                "version" => version = Some(text),
                _ if !valid_main(&text) => errors.at_value(
                    entry,
                    format!("`{text}` is not a file inside the package"),
                    "`main` is a `.sfr` file relative to the package's root, such as `main.sfr` or `src/main.sfr`, without `..`.",
                ),
                _ => main = Some(text),
            }
        }
        for (key, found) in [("name", name.is_some()), ("version", version.is_some())] {
            if !found
                && !errors
                    .found
                    .iter()
                    .any(|d| d.span.start.line > package.line)
            {
                errors.at(
                    header,
                    format!("`[package]` has no `{key}`"),
                    if key == "name" {
                        "Add `name = \"app\"` under `[package]`."
                    } else {
                        "Add `version = \"0.1.0\"` under `[package]`."
                    },
                );
            }
        }
        match (name, version) {
            (Some(name), Some(version)) if errors.found.is_empty() => Ok(Manifest {
                name,
                version,
                main,
                dependencies,
            }),
            _ => {
                if errors.found.is_empty() {
                    errors.at(
                        header,
                        "`[package]` is incomplete",
                        "Give `name` and `version`.",
                    );
                }
                Err(errors.found)
            }
        }
    }

    /// The file `sarfar run` runs, relative to the package's root.
    pub fn main_file(&self) -> &str {
        self.main.as_deref().unwrap_or(DEFAULT_MAIN)
    }
}

/// A `main` the manifest may name: a relative `.sfr` path with no `..`.
fn valid_main(path: &str) -> bool {
    !path.contains('\\')
        && path.ends_with(".sfr")
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

/// One entry of `[dependencies]`.
fn dependency(entry: &Entry, errors: &mut Errors<'_>) -> Option<DependencySpec> {
    let name = &entry.key;
    if !valid_name(name) {
        errors.at_key(
            entry,
            format!("`{name}` is not a dependency name"),
            "A dependency is named after its package: a letter, then letters, digits, `_`, and `-`.",
        );
        return None;
    }
    if !valid_dependency_name(name) {
        errors.at_key(
            entry,
            format!("the dependency name `{name}` is one character long"),
            "A dependency's name has at least two characters, so that `x:` at the start of an import is never a Windows drive such as `C:`. Rename the package.",
        );
        return None;
    }
    let local = format!("Write `{name} = {{ path = \"../{name}\" }}`: a dependency is a local directory, relative to this file. There is no registry and no network.");
    let Value::Table(fields) = &entry.value else {
        errors.at_value(
            entry,
            format!(
                "dependency `{name}` must be an inline table with a `path`, not {}",
                entry.value.kind()
            ),
            &local,
        );
        return None;
    };
    let mut path = None;
    for field in fields {
        match (field.key.as_str(), &field.value) {
            ("path", Value::Str(text)) if text.is_empty() => errors.at_value(
                field,
                format!("the `path` of dependency `{name}` is empty"),
                &local,
            ),
            ("path", Value::Str(text)) => path = Some((text.clone(), field)),
            ("path", other) => errors.at_value(
                field,
                format!("the `path` of dependency `{name}` must be a string, not {}", other.kind()),
                &local,
            ),
            (key, _) => errors.at_key(
                field,
                format!("unknown key `{key}` in dependency `{name}`"),
                &format!("A dependency takes only `path`, a local directory relative to this file: there is no registry, no network, and no version to choose. {local}"),
            ),
        }
    }
    let Some((path, field)) = path else {
        if !errors.found.iter().any(|d| d.span.start.line == entry.line) {
            errors.at_key(entry, format!("dependency `{name}` has no `path`"), &local);
        }
        return None;
    };
    Some(DependencySpec {
        name: name.clone(),
        path,
        name_span: key_span(entry),
        path_span: value_span(field),
    })
}

fn key_span(entry: &Entry) -> Span {
    Span::new(
        Pos::new(entry.line, entry.column),
        Pos::new(entry.line, entry.column + entry.key.chars().count() as u32),
    )
}

fn value_span(entry: &Entry) -> Span {
    let width = match &entry.value {
        Value::Str(text) => text.chars().count() as u32 + 2,
        _ => 1,
    };
    Span::new(
        Pos::new(entry.line, entry.value_column),
        Pos::new(entry.line, entry.value_column + width),
    )
}

/// Manifest problems found so far.
struct Errors<'a> {
    file: &'a str,
    text: &'a str,
    found: Vec<Diagnostic>,
}

impl Errors<'_> {
    fn at(&mut self, span: Span, message: impl Into<String>, fix: &str) {
        self.found.push(Diagnostic::new(
            self.file,
            self.text,
            ErrorId::Manifest,
            span,
            message,
            Some(fix.to_string()),
        ));
    }

    fn at_key(&mut self, entry: &Entry, message: impl Into<String>, fix: &str) {
        self.at(key_span(entry), message, fix);
    }

    fn at_value(&mut self, entry: &Entry, message: impl Into<String>, fix: &str) {
        self.at(value_span(entry), message, fix);
    }
}

/// One package of a [`Graph`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub version: String,
    /// Its root directory, resolved ([`crate::paths::canonicalize`]).
    pub root: PathBuf,
    /// Its manifest, as messages show it.
    pub manifest_file: String,
    /// The file `sarfar run` runs, relative to `root`.
    pub main: String,
    /// Its dependencies, by name, as indexes into [`Graph::packages`].
    pub dependencies: Vec<(String, usize)>,
}

/// A package and every package it depends on, directly or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Graph {
    /// The package itself first, then its dependencies in the order they
    /// are found, each once.
    pub packages: Vec<Package>,
}

impl Graph {
    /// Read the manifest at `manifest`, shown as `shown`, and follow its
    /// dependencies. `within` is a directory nothing may be read outside
    /// of (the `root` of `sarfar mcp`): a dependency outside it is refused,
    /// and the paths messages show are relative to it. Problems with the
    /// manifests are `SFR-E0083`, and with the dependencies, `SFR-E0084`.
    pub fn load(
        manifest: &Path,
        shown: &str,
        within: Option<&Path>,
    ) -> Result<Graph, Vec<Diagnostic>> {
        let text = crate::paths::read_text(manifest)
            .map_err(|err| vec![io_diagnostic(shown, &err.to_string())])?;
        let parsed = Manifest::parse(shown, &text)?;
        let dir = manifest.parent().filter(|d| !d.as_os_str().is_empty());
        let root = canonicalize(dir.unwrap_or(Path::new(".")))
            .map_err(|err| vec![io_diagnostic(shown, &err.to_string())])?;
        let mut graph = Graph {
            packages: vec![Package::from(&parsed, root.clone(), shown.to_string())],
        };
        let mut sources = vec![(text, parsed)];
        let mut by_root: HashMap<PathBuf, usize> = HashMap::from([(root, 0)]);
        let mut errors = Vec::new();
        let mut next = 0;
        while next < graph.packages.len() {
            let specs = sources[next].1.dependencies.clone();
            let from_file = graph.packages[next].manifest_file.clone();
            let from_root = graph.packages[next].root.clone();
            let from_text = sources[next].0.clone();
            for spec in specs {
                let fail = |message: String, fix: String| {
                    Diagnostic::new(
                        &from_file,
                        &from_text,
                        ErrorId::Dependency,
                        spec.path_span,
                        message,
                        Some(fix),
                    )
                };
                let name = &spec.name;
                let written = &spec.path;
                let target = match canonicalize(&from_root.join(written)) {
                    Ok(dir) if dir.is_dir() => dir,
                    Ok(_) => {
                        errors.push(fail(
                            format!("the path of dependency `{name}`, `{written}`, is not a directory"),
                            "A dependency's `path` names the directory that holds its sarfar.toml, relative to this file.".into(),
                        ));
                        continue;
                    }
                    Err(_) => {
                        errors.push(fail(
                            format!("the path of dependency `{name}`, `{written}`, does not exist"),
                            format!("The path is relative to the directory of this sarfar.toml. Check it, or create the package there (`sarfar new {name}` in the directory above it)."),
                        ));
                        continue;
                    }
                };
                if let Some(within) = within {
                    if !target.starts_with(within) {
                        errors.push(fail(
                            format!("dependency `{name}`, `{written}`, is outside `root`, and `sarfar mcp` reads nothing outside `root`"),
                            "Put the dependency inside the package (for example `vendor/geo`, with `path = \"vendor/geo\"`), or check and run the package with the `sarfar` command line, which reads local paths anywhere.".into(),
                        ));
                        continue;
                    }
                }
                if target == from_root {
                    errors.push(fail(
                        format!("dependency `{name}` is this package itself"),
                        "A package's own files are imported by their paths. Remove this dependency.".into(),
                    ));
                    continue;
                }
                let index = match by_root.get(&target) {
                    Some(&index) => index,
                    None => {
                        let file = target.join(MANIFEST);
                        let shown = show(&file, within);
                        let Ok(text) = crate::paths::read_text(&file) else {
                            errors.push(fail(
                                format!("dependency `{name}`, `{written}`, is not a package: it has no sarfar.toml"),
                                format!("Add a sarfar.toml to `{written}` with `[package]`, `name = \"{name}\"`, and `version = \"0.1.0\"`, or point `path` at the package's root."),
                            ));
                            continue;
                        };
                        let parsed = match Manifest::parse(&shown, &text) {
                            Ok(parsed) => parsed,
                            Err(found) => {
                                errors.extend(found);
                                continue;
                            }
                        };
                        let index = graph.packages.len();
                        graph
                            .packages
                            .push(Package::from(&parsed, target.clone(), shown));
                        sources.push((text, parsed));
                        by_root.insert(target.clone(), index);
                        index
                    }
                };
                let found = &graph.packages[index];
                if found.name != *name {
                    let actual = &found.name;
                    errors.push(fail(
                        format!("dependency `{name}`, `{written}`, is the package `{actual}`"),
                        format!("Name a dependency after the package it is: `{actual} = {{ path = \"{written}\" }}`, imported as `{actual}:...`."),
                    ));
                    continue;
                }
                if let Some(other) = graph
                    .packages
                    .iter()
                    .position(|p| p.name == *name && p.root != found.root)
                {
                    let other = &graph.packages[other];
                    errors.push(fail(
                        format!(
                            "two different packages are named `{name}`: `{}` and `{}`",
                            other.manifest_file, found.manifest_file
                        ),
                        format!("Each package of a program needs its own name, so that `{name}:` in an import means one of them. Rename one of the packages."),
                    ));
                    continue;
                }
                graph.packages[next]
                    .dependencies
                    .push((name.clone(), index));
            }
            next += 1;
        }
        if errors.is_empty() {
            Ok(graph)
        } else {
            Err(errors)
        }
    }

    /// The package whose files are being run or checked.
    pub fn root(&self) -> &Package {
        &self.packages[0]
    }

    /// The package that package `of` calls `name`, as an index.
    pub fn dependency(&self, of: usize, name: &str) -> Option<usize> {
        self.packages[of]
            .dependencies
            .iter()
            .find(|(dep, _)| dep == name)
            .map(|(_, index)| *index)
    }
}

impl Package {
    fn from(manifest: &Manifest, root: PathBuf, manifest_file: String) -> Package {
        Package {
            name: manifest.name.clone(),
            version: manifest.version.clone(),
            root,
            manifest_file,
            main: manifest.main_file().to_string(),
            dependencies: Vec::new(),
        }
    }
}

/// A path as messages show it: relative to `within` when there is one.
fn show(path: &Path, within: Option<&Path>) -> String {
    match within.and_then(|dir| path.strip_prefix(dir).ok()) {
        Some(rest) => rest.display().to_string(),
        None => path.display().to_string(),
    }
}

/// The manifest of the package that holds `dir`: `dir`'s own, or the
/// nearest one above it, as Cargo finds `Cargo.toml`. The search goes up
/// `dir` as written, then past its start with `..`, so a relative `dir`
/// gives a relative path (`app/sarfar.toml`, `sarfar.toml`,
/// `../sarfar.toml`). `None` outside a package.
pub fn find_manifest(dir: &Path) -> Option<PathBuf> {
    let mut dir = if dir.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        dir.to_path_buf()
    };
    // Deeper than any real directory tree; it only bounds a strange one.
    for _ in 0..512 {
        let candidate = if dir == Path::new(".") {
            PathBuf::from(MANIFEST)
        } else {
            dir.join(MANIFEST)
        };
        if candidate.is_file() {
            return Some(candidate);
        }
        let up = if dir == Path::new(".") {
            PathBuf::from("..")
        } else if dir.file_name().is_some() {
            match dir.parent() {
                Some(parent) if parent.as_os_str().is_empty() => PathBuf::from("."),
                Some(parent) => parent.to_path_buf(),
                None => return None,
            }
        } else if dir.parent().is_none() {
            // The root of the file system, or of a drive.
            return None;
        } else {
            dir.join("..")
        };
        if let (Ok(here), Ok(above)) = (canonicalize(&dir), canonicalize(&up)) {
            if here == above {
                return None;
            }
        }
        dir = up;
    }
    None
}

/// The `.sfr` files of the package whose root is `dir`, sorted by path,
/// each with why it could not be read, if it could not: every `.sfr` file
/// under `dir`, except in hidden directories and in directories that hold
/// a package of their own (a `sarfar.toml`), as [`crate::test_files`] walks
/// a directory.
pub fn package_files(dir: &Path) -> Vec<(PathBuf, Option<String>)> {
    let mut found = Vec::new();
    crate::collect_sfr_files(dir, &mut found, true);
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// One line of `sarfar.lock`: a package the program depends on, directly
/// or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockEntry {
    pub name: String,
    pub version: String,
    /// Its root, relative to the locking package's root, with `/` between
    /// directories on every platform.
    pub path: String,
    /// [`package_hash`] of its root.
    pub hash: String,
}

/// The lock of `graph`: every dependency, direct or not, sorted by name.
pub fn lock_entries(graph: &Graph) -> Vec<LockEntry> {
    entries_with(graph, &|_| None)
}

/// [`lock_entries`] with the text of a file from `held` when it has it.
fn entries_with(graph: &Graph, held: &dyn Fn(&Path) -> Option<Vec<u8>>) -> Vec<LockEntry> {
    let root = &graph.root().root;
    let mut entries: Vec<LockEntry> = graph.packages[1..]
        .iter()
        .map(|package| LockEntry {
            name: package.name.clone(),
            version: package.version.clone(),
            path: relative_path(root, &package.root),
            hash: hash_with(&package.root, held),
        })
        .collect();
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    entries
}

/// `sha256:` and the SHA-256 of a package's contents: its `sarfar.toml`
/// and its `.sfr` files ([`package_files`]), sorted by their path relative
/// to `dir` with `/` between directories, each as that path, a zero byte,
/// its length as 8 bytes, big-endian, and its bytes, with `\r\n` read as
/// `\n`, so a
/// checkout with Windows line ends hashes the same. A file that cannot be
/// read counts as the text `unreadable`. It notices changes; it is not a
/// signature (see `docs/packages.md`).
pub fn package_hash(dir: &Path) -> String {
    hash_with(dir, &|_| None)
}

/// [`package_hash`] with the text of a file from `held` when it has it.
fn hash_with(dir: &Path, held: &dyn Fn(&Path) -> Option<Vec<u8>>) -> String {
    let mut files: Vec<(String, PathBuf)> = package_files(dir)
        .into_iter()
        .map(|(path, _)| (relative_path(dir, &path), path))
        .collect();
    files.push((MANIFEST.to_string(), dir.join(MANIFEST)));
    files.sort();
    let mut hash = sha256::Sha256::new();
    for (name, path) in files {
        let bytes = held(&path)
            .or_else(|| std::fs::read(&path).ok())
            .unwrap_or_else(|| b"unreadable".to_vec());
        let text = crlf_to_lf(&bytes);
        hash.update(name.as_bytes());
        hash.update(&[0]);
        hash.update(&(text.len() as u64).to_be_bytes());
        hash.update(&text);
    }
    format!("sha256:{}", hash.hex())
}

/// The SHA-256 of `bytes`, as 64 hexadecimal digits (v0.79: the source
/// files in the header of an audit log).
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let mut hash = sha256::Sha256::new();
    hash.update(bytes);
    hash.hex()
}

fn crlf_to_lf(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for (i, &byte) in bytes.iter().enumerate() {
        if byte == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
            continue;
        }
        out.push(byte);
    }
    out
}

/// `to` relative to `from`, both resolved, with `/` between its parts:
/// `../geo`, `vendor/geo`, or `.`. A path with nothing in common with
/// `from` (another drive on Windows) is given whole.
pub fn relative_path(from: &Path, to: &Path) -> String {
    let from: Vec<Component<'_>> = from.components().collect();
    let to: Vec<Component<'_>> = to.components().collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    if common == 0 {
        // Nothing in common, as for another drive on Windows: the whole
        // path, still with `/` between its parts (`D:/deps/geo`), never the
        // `\` that Windows writes for its root.
        let mut whole = String::new();
        for part in &to {
            match part {
                Component::Prefix(prefix) => whole.push_str(&prefix.as_os_str().to_string_lossy()),
                Component::RootDir => whole.push('/'),
                other => {
                    if !whole.is_empty() && !whole.ends_with('/') {
                        whole.push('/');
                    }
                    whole.push_str(&other.as_os_str().to_string_lossy());
                }
            }
        }
        return whole;
    }
    let mut parts: Vec<String> = vec!["..".to_string(); from.len() - common];
    parts.extend(
        to[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    if parts.is_empty() {
        ".".to_string()
    } else {
        parts.join("/")
    }
}

/// The text of `sarfar.lock` for `entries` ([`lock_entries`]). The format
/// is stable: one line per package, in the order given, after a header
/// that says what the file is.
pub fn render_lock(entries: &[LockEntry]) -> String {
    let mut out = String::from(
        "# sarfar.lock: the dependencies this package was last checked with (v0.59).\n\
         # Written by `sarfar lock`, and by `sarfar check`, `run`, and `test` when it is missing and they succeed.\n\
         # A hash notices a change to a dependency's files; it is not a signature.\n",
    );
    out.push_str(&format!("version = {LOCK_VERSION}\n\n[packages]\n"));
    for entry in entries {
        out.push_str(&format!(
            "{} = {{ version = {}, path = {}, hash = {} }}\n",
            entry.name,
            quote(&entry.version),
            quote(&entry.path),
            quote(&entry.hash)
        ));
    }
    out
}

/// A TOML basic string.
fn quote(text: &str) -> String {
    let mut out = String::from("\"");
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

/// Read `sarfar.lock`. `Err` says what is wrong with it, with its line.
pub fn parse_lock(text: &str) -> Result<Vec<LockEntry>, String> {
    let sections =
        toml::parse(text).map_err(|err| format!("line {}: {}", err.line, err.message))?;
    let mut version = None;
    let mut entries = Vec::new();
    for section in &sections {
        match section.name.as_str() {
            "" => {
                for entry in &section.entries {
                    match (entry.key.as_str(), &entry.value) {
                        ("version", Value::Int(n)) => version = Some(*n),
                        (key, _) => return Err(format!("line {}: unexpected `{key}`", entry.line)),
                    }
                }
            }
            "packages" => {
                for entry in &section.entries {
                    let Value::Table(fields) = &entry.value else {
                        return Err(format!(
                            "line {}: `{}` is not an inline table",
                            entry.line, entry.key
                        ));
                    };
                    let field = |key: &str| {
                        fields.iter().find_map(|f| match (&f.value, f.key == key) {
                            (Value::Str(text), true) => Some(text.clone()),
                            _ => None,
                        })
                    };
                    let (Some(version), Some(path), Some(hash)) =
                        (field("version"), field("path"), field("hash"))
                    else {
                        return Err(format!(
                            "line {}: `{}` needs `version`, `path`, and `hash`",
                            entry.line, entry.key
                        ));
                    };
                    if fields.len() != 3 {
                        return Err(format!(
                            "line {}: `{}` has unknown keys",
                            entry.line, entry.key
                        ));
                    }
                    entries.push(LockEntry {
                        name: entry.key.clone(),
                        version,
                        path,
                        hash,
                    });
                }
            }
            other => return Err(format!("line {}: unknown table `[{other}]`", section.line)),
        }
    }
    match version {
        Some(LOCK_VERSION) => Ok(entries),
        Some(other) => Err(format!(
            "it is version {other} of the format, and this sarfar reads version {LOCK_VERSION}"
        )),
        None => Err("it has no `version`".to_string()),
    }
}

/// How `sarfar.lock` compares with the dependencies as they are now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockCheck {
    /// It records exactly these dependencies.
    Current,
    /// There is no `sarfar.lock`.
    Missing,
    /// It records something else: what changed, one line each.
    Stale(Vec<String>),
}

/// Compare the lock at `file` with `entries`, as [`lock_entries`] gives
/// them now. Reads `file` and nothing else.
pub fn check_lock(file: &Path, entries: &[LockEntry]) -> LockCheck {
    let Ok(text) = crate::paths::read_text(file) else {
        return if file.exists() {
            LockCheck::Stale(vec![format!("{LOCK} cannot be read")])
        } else {
            LockCheck::Missing
        };
    };
    let locked = match parse_lock(&text) {
        Ok(locked) => locked,
        Err(why) => {
            return LockCheck::Stale(vec![format!(
                "{LOCK} is not in the expected format ({why})"
            )])
        }
    };
    let mut changes = Vec::new();
    for entry in entries {
        match locked.iter().find(|l| l.name == entry.name) {
            None => changes.push(format!("`{}` is a new dependency", entry.name)),
            Some(old) => {
                let mut what = Vec::new();
                if old.version != entry.version {
                    what.push(format!(
                        "its version is {} (locked {})",
                        entry.version, old.version
                    ));
                }
                if old.path != entry.path {
                    what.push(format!(
                        "its path is `{}` (locked `{}`)",
                        entry.path, old.path
                    ));
                }
                if old.hash != entry.hash {
                    what.push("its files changed".to_string());
                }
                if !what.is_empty() {
                    changes.push(format!("`{}`: {}", entry.name, what.join(", ")));
                }
            }
        }
    }
    for old in &locked {
        if !entries.iter().any(|e| e.name == old.name) {
            changes.push(format!("`{}` is no longer a dependency", old.name));
        }
    }
    if changes.is_empty() {
        LockCheck::Current
    } else {
        LockCheck::Stale(changes)
    }
}

/// Why a strict command refuses the package `graph` before it has loaded a
/// file: its lock is missing or does not match the dependencies on disk.
pub fn strict_lock(graph: &Graph) -> Option<Diagnostic> {
    lock_problem(graph, &[])
}

/// Why a strict command refuses the package `graph` with the files it
/// loaded (each imported file by its resolved path, with its text): its
/// lock is missing, does not match its dependencies, or does not cover a
/// file that was loaded from one (`SFR-E0123`). `None` when the
/// dependencies are the ones the lock records, or there is none to lock.
///
/// The hashes are made of the texts as they were loaded, not of the files
/// read again, so what is compared with the lock is what would run.
pub(crate) fn lock_problem(graph: &Graph, loaded: &[(&str, &str)]) -> Option<Diagnostic> {
    let root = graph.root();
    let texts: HashMap<&Path, &str> = loaded
        .iter()
        .map(|(file, text)| (Path::new(*file), *text))
        .collect();
    let held = |file: &Path| {
        let real = canonicalize(file).ok()?;
        texts
            .get(real.as_path())
            .map(|text| text.as_bytes().to_vec())
    };
    let entries = entries_with(graph, &held);
    let manifest = &root.manifest_file;
    let shown = Path::new(manifest).with_file_name(LOCK);
    let shown = shown.display();
    let refuse = |message: String, fix: String| {
        Some(Diagnostic::new(
            manifest,
            "",
            ErrorId::NotLocked,
            Span::point(1, 1),
            message,
            Some(fix),
        ))
    };
    match check_lock(&root.root.join(LOCK), &entries) {
        LockCheck::Missing if entries.is_empty() => return None,
        LockCheck::Missing => {
            return refuse(
                format!(
                    "the package `{}` has dependencies and no `{shown}`: strict mode runs only dependencies that are locked, so nothing ran",
                    root.name
                ),
                format!("Have a person review the dependencies, then run `sarfar lock` in the directory of `{manifest}`: it writes `{shown}`, which records them as they are now."),
            );
        }
        LockCheck::Stale(changes) => {
            return refuse(
                format!(
                    "the dependencies of the package `{}` are not the ones `{shown}` records: {}; strict mode runs only dependencies that are locked, so nothing ran",
                    root.name,
                    changes.join("; ")
                ),
                format!("Restore the dependency as it was locked; or have a person review the change, then run `sarfar lock` in the directory of `{manifest}`, which records the dependencies as they are now."),
            );
        }
        LockCheck::Current => {}
    }
    // The lock covers a dependency's `.sfr` files outside hidden
    // directories, links to directories, and packages inside it. An import
    // can name others: a program that loaded one ran code no lock saw.
    let covered: std::collections::HashSet<PathBuf> = graph.packages[1..]
        .iter()
        .flat_map(|package| package_files(&package.root))
        .filter_map(|(file, _)| canonicalize(&file).ok())
        .collect();
    for (file, _) in loaded {
        let file = Path::new(*file);
        // The package a file is in is the one with the nearest root.
        let owner = graph
            .packages
            .iter()
            .filter(|package| file.starts_with(&package.root))
            .max_by_key(|package| package.root.components().count());
        let Some(owner) = owner.filter(|owner| owner.root != root.root) else {
            continue;
        };
        if !covered.contains(file) {
            let inside = relative_path(&owner.root, file);
            return refuse(
                format!(
                    "the program imports `{inside}` of the dependency `{}`, which `{shown}` does not cover: a lock covers a package's `.sfr` files, except in hidden directories and in packages inside it; nothing ran",
                    owner.name
                ),
                format!("Move `{inside}` to a `.sfr` file in a directory of `{}` that is not hidden and is not a package of its own, import it from there, have a person review it, and run `sarfar lock` in the directory of `{manifest}`.", owner.name),
            );
        }
    }
    None
}

/// What a command says about `sarfar.lock` (v0.59): in human output a
/// `note:` line on stderr, in JSON the `lock` field. Left out when the
/// lock is current.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockNote {
    pub status: LockStatus,
    /// The lockfile, as the command shows paths.
    pub file: String,
    pub message: String,
}

/// Why a [`LockNote`] was given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LockStatus {
    /// It was missing, and the command wrote it (the CLI).
    Written,
    /// It is missing, and was not written (`sarfar mcp`).
    Missing,
    /// A dependency changed since it was written, and it was not updated.
    Stale,
}

impl LockNote {
    /// The note for `check`, about the lock shown as `file`: `None` when it
    /// is current. `how` says how to update it, in the words of whoever
    /// runs the command.
    pub fn about(check: &LockCheck, file: &str, how: &str) -> Option<LockNote> {
        match check {
            LockCheck::Current => None,
            LockCheck::Missing => Some(LockNote {
                status: LockStatus::Missing,
                file: file.to_string(),
                message: format!("`{file}` is missing, so the dependencies are not locked; {how}"),
            }),
            LockCheck::Stale(changes) => Some(LockNote {
                status: LockStatus::Stale,
                file: file.to_string(),
                message: format!(
                    "a dependency changed since `{file}` was written: {}; {how}",
                    changes.join("; ")
                ),
            }),
        }
    }

    /// The note for a lock the CLI wrote because it was missing.
    pub fn written(file: &str, entries: &[LockEntry]) -> LockNote {
        let count = entries.len();
        let what = if count == 1 {
            "dependency"
        } else {
            "dependencies"
        };
        LockNote {
            status: LockStatus::Written,
            file: file.to_string(),
            message: format!("wrote `{file}`, locking {count} {what}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_versions_and_main_files() {
        for good in ["geo", "a", "my-app_2"] {
            assert!(valid_name(good), "{good}");
        }
        for bad in ["", "2d", "-x", "a b", "a.b", "a/b", "é"] {
            assert!(!valid_name(bad), "{bad}");
        }
        assert!(!valid_dependency_name("a"));
        assert!(valid_dependency_name("ab"));
        for good in ["0.1.0", "1.20.300", "0.0.0"] {
            assert!(valid_version(good), "{good}");
        }
        for bad in [
            "1",
            "1.2",
            "1.2.3.4",
            "01.2.3",
            "1.2.x",
            "1.2.3-beta",
            "v1.2.3",
            "",
        ] {
            assert!(!valid_version(bad), "{bad}");
        }
        for good in ["main.sfr", "src/main.sfr", "./app.sfr"] {
            assert!(valid_main(good), "{good}");
        }
        for bad in [
            "../main.sfr",
            "/main.sfr",
            "main.txt",
            "src\\main.sfr",
            "a/../main.sfr",
        ] {
            assert!(!valid_main(bad), "{bad}");
        }
    }

    #[test]
    fn a_dependency_import_never_reads_a_drive_or_a_directory_as_a_name() {
        assert_eq!(
            dependency_import("geo:shapes.sfr"),
            Some(("geo", "shapes.sfr"))
        );
        assert_eq!(
            dependency_import("geo:lib/a.sfr"),
            Some(("geo", "lib/a.sfr"))
        );
        assert_eq!(
            dependency_import("my-geo_2:a.sfr"),
            Some(("my-geo_2", "a.sfr"))
        );
        assert_eq!(dependency_import("geo:"), Some(("geo", "")));
        for plain in [
            "shapes.sfr",
            "lib/shapes.sfr",
            "../shapes.sfr",
            // Windows drives, absolute and drive-relative.
            "C:\\work\\shapes.sfr",
            "C:/work/shapes.sfr",
            "c:shapes.sfr",
            // A directory before the colon: a file whose name holds one.
            "./geo:shapes.sfr",
            "lib/geo:shapes.sfr",
            "\\\\server\\share\\x.sfr",
            "2d:shapes.sfr",
            ":shapes.sfr",
        ] {
            assert_eq!(dependency_import(plain), None, "{plain}");
        }
    }

    #[test]
    fn relative_paths_between_resolved_directories() {
        let base = Path::new("/").join("work").join("app");
        assert_eq!(
            relative_path(&base, &Path::new("/").join("work").join("geo")),
            "../geo"
        );
        assert_eq!(
            relative_path(&base, &base.join("vendor").join("geo")),
            "vendor/geo"
        );
        assert_eq!(relative_path(&base, &base), ".");
        // Added at integration: with nothing in common, the whole path,
        // with `/` from its root on every platform.
        assert_eq!(
            relative_path(Path::new("app"), &Path::new("/").join("work").join("geo")),
            "/work/geo"
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_dependency_on_another_drive_is_written_with_slashes() {
        // Added at integration: Windows only, because only Windows parses
        // `D:\` as a drive.
        assert_eq!(
            relative_path(Path::new(r"C:\work\app"), Path::new(r"D:\deps\geo")),
            "D:/deps/geo"
        );
        assert_eq!(
            relative_path(Path::new(r"C:\work\app"), Path::new(r"C:\work\geo")),
            "../geo"
        );
    }

    #[test]
    fn the_lock_format_round_trips() {
        let entries = vec![
            LockEntry {
                name: "geo".into(),
                version: "0.1.0".into(),
                path: "../geo".into(),
                hash: "sha256:00ff".into(),
            },
            LockEntry {
                name: "units".into(),
                version: "1.2.3".into(),
                path: "../my \"units\"".into(),
                hash: "sha256:11".into(),
            },
        ];
        let text = render_lock(&entries);
        assert!(text.ends_with(
            "version = 1\n\n[packages]\ngeo = { version = \"0.1.0\", path = \"../geo\", hash = \"sha256:00ff\" }\nunits = { version = \"1.2.3\", path = \"../my \\\"units\\\"\", hash = \"sha256:11\" }\n"
        ), "{text}");
        assert_eq!(parse_lock(&text).unwrap(), entries);
        assert_eq!(parse_lock(&render_lock(&[])).unwrap(), []);
        assert!(parse_lock("version = 2\n")
            .unwrap_err()
            .contains("version 2"));
        assert!(parse_lock("[packages]\n")
            .unwrap_err()
            .contains("no `version`"));
        assert!(
            parse_lock("version = 1\n[packages]\ngeo = { version = \"1.0.0\" }\n")
                .unwrap_err()
                .contains("line 3")
        );
    }

    #[test]
    fn crlf_reads_as_lf_for_the_hash() {
        assert_eq!(crlf_to_lf(b"a\r\nb\rc\n"), b"a\nb\rc\n");
    }

    #[test]
    fn the_hash_is_the_documented_stream_with_slashes_and_lf_on_every_platform() {
        // Added at integration: a package with a file in a subdirectory and
        // one with Windows line ends hashes as `docs/packages.md` says, the
        // files sorted by their path with `/` (`sub/b.sfr`, also where the
        // platform writes `sub\b.sfr`), each as its path, a zero byte, its
        // length as 8 big-endian bytes, and its text with `\r\n` as `\n`.
        let dir = std::env::temp_dir().join(format!(
            "sarfar-package-hash-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let manifest = "[package]\nname = \"geo\"\nversion = \"0.1.0\"\n";
        std::fs::write(dir.join(MANIFEST), manifest).unwrap();
        std::fs::write(
            dir.join("a.sfr"),
            "pub one() -> int {\r\n    return 1\r\n}\r\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("sub").join("b.sfr"),
            "pub two() -> int {\n    return 2\n}\n",
        )
        .unwrap();
        let mut expected = sha256::Sha256::new();
        for (name, text) in [
            ("a.sfr", "pub one() -> int {\n    return 1\n}\n"),
            ("sarfar.toml", manifest),
            ("sub/b.sfr", "pub two() -> int {\n    return 2\n}\n"),
        ] {
            expected.update(name.as_bytes());
            expected.update(&[0]);
            expected.update(&(text.len() as u64).to_be_bytes());
            expected.update(text.as_bytes());
        }
        let hash = package_hash(&dir);
        assert_eq!(hash, format!("sha256:{}", expected.hex()));
        // The same files with `\n` line ends lock the same.
        std::fs::write(dir.join("a.sfr"), "pub one() -> int {\n    return 1\n}\n").unwrap();
        assert_eq!(package_hash(&dir), hash);
        let _ = std::fs::remove_dir_all(dir);
    }
}
