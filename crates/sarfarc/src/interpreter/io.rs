//! Input and output for a running program (v0.18): `args`, `read_line`,
//! `print` / `echo` streaming, and `read_file` / `write_file` behind the
//! permissions in [`RunOptions`], as `env` (v0.67) is.

use std::fs;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};

use super::value::Value;
use super::{Rt, Vm};
use crate::ast::*;
use crate::diagnostics::{Diagnostic, ErrorId};
use crate::run_options::{Access, EnvAccess, Input, Interface, RunOptions};
use crate::span::Span;

pub(super) struct Io<'a> {
    options: &'a RunOptions,
    /// What is left of `Input::Text`, not read yet.
    rest: String,
    /// Lines `read_line` has read, for a message about the next one.
    lines_read: u64,
    /// The JSON text of the result of a call of an entry (v0.78),
    /// once the compiler's code has handed it over.
    pub(super) result: Option<String>,
}

/// A line of standard input that is not UTF-8 (v0.78): which line
/// it is, from 1.
pub(super) struct NotUtf8(pub(super) u64);

impl<'a> Io<'a> {
    pub(super) fn new(options: &'a RunOptions) -> Self {
        let rest = match &options.stdin {
            Input::Text(text) => text.clone(),
            Input::Inherit => String::new(),
        };
        Io {
            options,
            rest,
            lines_read: 0,
            result: None,
        }
    }

    /// The next line, without its line ending. A line that is not UTF-8
    /// is an error, never the end of the input (v0.78; before, it
    /// ended the input without a word).
    fn read_line(&mut self) -> Result<Option<String>, NotUtf8> {
        let line = match self.options.stdin {
            Input::Text(_) => {
                if self.rest.is_empty() {
                    return Ok(None);
                }
                let line = match self.rest.find('\n') {
                    Some(at) => {
                        let line = self.rest[..at].to_string();
                        self.rest.drain(..=at);
                        line
                    }
                    None => std::mem::take(&mut self.rest),
                };
                line.trim_end_matches('\r').to_string()
            }
            Input::Inherit => {
                let mut bytes = Vec::new();
                match std::io::stdin().lock().read_until(b'\n', &mut bytes) {
                    Ok(0) | Err(_) => return Ok(None),
                    Ok(_) => match String::from_utf8(bytes) {
                        Ok(line) => trim_newline(line),
                        Err(_) => return Err(NotUtf8(self.lines_read + 1)),
                    },
                }
            }
        };
        self.lines_read += 1;
        Ok(Some(line))
    }

    /// All of standard input that is left (v0.78), or why it is
    /// not text: the offset of the first byte that is not UTF-8.
    fn read_input(&mut self) -> Result<String, String> {
        match self.options.stdin {
            Input::Text(_) => Ok(std::mem::take(&mut self.rest)),
            Input::Inherit => {
                let mut bytes = Vec::new();
                if let Err(err) = std::io::stdin().lock().read_to_end(&mut bytes) {
                    return Err(format!("cannot read standard input: {err}"));
                }
                String::from_utf8(bytes).map_err(|err| {
                    format!(
                        "standard input is not UTF-8: the byte at offset {} does not start a UTF-8 character, or ends one too early",
                        err.utf8_error().valid_up_to()
                    )
                })
            }
        }
    }
}

/// What permission a file call needs.
#[derive(Clone, Copy)]
enum Need {
    Read,
    Write,
}

impl Need {
    fn flag(self) -> &'static str {
        match self {
            Need::Read => "--allow-read",
            Need::Write => "--allow-write",
        }
    }

    /// The `sarfar mcp` tool argument that grants it (v0.47).
    fn argument(self) -> &'static str {
        match self {
            Need::Read => "allow_read",
            Need::Write => "allow_write",
        }
    }

    /// Why a file call was refused, in the words of whoever runs the
    /// program: the CLI's flag, or a tool argument of `sarfar mcp` (v0.47).
    fn refusal(self, path: &str, interface: Interface) -> String {
        match interface {
            Interface::Cli => format!(
                "permission denied: {} `{path}` needs `{}` (for example `sarfar run {}=DIR ...`)",
                self.verb(),
                self.flag(),
                self.flag()
            ),
            Interface::Mcp => format!(
                "permission denied: {} `{path}` needs the `{}` argument of the tool call (`true`, or a list of directories such as `[\"DIR\"]`)",
                self.verb(),
                self.argument()
            ),
        }
    }

    /// Why a file call outside every directory of a list grant was
    /// refused (v0.59): a grant was given, so the message names the
    /// directories it covers, not a missing flag or argument. Under
    /// `sarfar mcp` the directories are shown relative to `root`, as they
    /// were passed.
    fn outside(self, path: &str, roots: &[PathBuf], options: &RunOptions) -> String {
        let dirs: Vec<String> = roots
            .iter()
            .map(|root| {
                let shown = options
                    .files_dir
                    .as_ref()
                    .and_then(|dir| root.strip_prefix(dir).ok())
                    .filter(|_| options.interface == Interface::Mcp)
                    .map(|rest| {
                        if rest.as_os_str().is_empty() {
                            ".".to_string()
                        } else {
                            rest.display().to_string()
                        }
                    })
                    .unwrap_or_else(|| root.display().to_string());
                format!("`{shown}`")
            })
            .collect();
        let dirs = dirs.join(", ");
        match options.interface {
            Interface::Cli => format!(
                "permission denied: {} `{path}` is outside the directories granted with `{}` ({dirs}); grant its directory too, for example `{}=DIR`",
                self.verb(),
                self.flag(),
                self.flag()
            ),
            Interface::Mcp => format!(
                "permission denied: {} `{path}` is outside the directories the `{}` argument of the tool call grants ({dirs}); add its directory to that list",
                self.verb(),
                self.argument()
            ),
        }
    }

    fn verb(self) -> &'static str {
        match self {
            Need::Read => "reading",
            Need::Write => "writing",
        }
    }
}

impl Vm<'_> {
    /// Program output: streamed to the process's stdout, or collected.
    pub(super) fn write_out(&mut self, text: &str) {
        if self.io.options.stream {
            let mut out = std::io::stdout().lock();
            // A closed stdout (for example `| head`) must not stop the program.
            let _ = out.write_all(text.as_bytes());
            let _ = out.flush();
        } else {
            self.stdout.push_str(text);
        }
    }

    /// The I/O built-ins, which all return a value.
    pub(super) fn io_builtin(&mut self, which: Builtin, span: Span) -> Rt<Value> {
        match which {
            Builtin::Args => Ok(Value::Array(
                self.io
                    .options
                    .args
                    .iter()
                    .cloned()
                    .map(Value::Str)
                    .collect(),
            )),
            Builtin::ReadLine => match self.io.read_line() {
                Ok(Some(line)) => self.variant("Option.Some", vec![Value::Str(line)], span),
                Ok(None) => self.variant("Option.None", Vec::new(), span),
                Err(NotUtf8(line)) => Err(self.diag(
                    ErrorId::InvalidArgument,
                    span,
                    format!("`read_line` read line {line} of standard input, which is not UTF-8 text"),
                    Some("Read the input with `read_input()`, which returns the whole input as a `Result[string, string]` with an `Err` that says where it is not UTF-8, and handle that `Err` with `match` or `?`. `read_line` stops here rather than end the input early: the lines after this one would be lost without a word.".into()),
                )),
            },
            // All of standard input (v0.78).
            Builtin::ReadInput => {
                let read = self.io.read_input();
                self.result(read.map(Value::Str), span)
            }
            // A call of an entry (v0.78): the host's JSON text,
            // only ever read by the code the compiler writes for the call.
            Builtin::EntryInput => Ok(Value::Str(
                self.io.options.entry_arguments.clone().unwrap_or_default(),
            )),
            Builtin::EntryOutput => {
                let text = self.pop_str(span)?;
                self.io.result = Some(text);
                Ok(Value::Struct {
                    shape: std::rc::Rc::new(super::value::Shape {
                        name: String::new(),
                        fields: Vec::new(),
                        display: String::new(),
                        owner: String::new(),
                    }),
                    fields: super::value::Fields(Vec::new()),
                })
            }
            Builtin::Print => {
                let value = self.pop(span)?;
                let text = self.shown(&value, "`print`", span)?;
                self.write_out(&text);
                let len = i64::try_from(text.chars().count())
                    .map_err(|_| self.overflow(span, "print"))?;
                Ok(Value::Int(len))
            }
            Builtin::ReadFile => {
                let path = self.pop_str(span)?;
                let result = self
                    .permitted(&path, Need::Read)
                    .and_then(|real| read_regular_file(&real, &path));
                self.result(result.map(Value::Str), span)
            }
            Builtin::WriteFile => {
                let text = self.pop_str(span)?;
                let path = self.pop_str(span)?;
                let result = self
                    .permitted(&path, Need::Write)
                    .and_then(|real| write_no_follow(&real, &path, text.as_bytes()));
                self.result(result, span)
            }
            // `env_secret` (v0.76) reads as `env` does, and its value is a
            // secret from the start.
            Builtin::Env | Builtin::EnvSecret => {
                let name = self.pop_str(span)?;
                if let Some(problem) = crate::capabilities::env_name_problem(&name) {
                    return Err(self.diag(
                        ErrorId::InvalidArgument,
                        span,
                        format!("`{}` cannot read `{}`: {problem}", which.name(), name.escape_debug()),
                        Some(format!("Pass the variable's name alone, such as `{}(\"HOME\")`: no platform allows an empty name, or `=` or a NUL character in one.", which.name())),
                    ));
                }
                if !self.io.options.env.allows(&name) {
                    return Err(self.env_refused(&name, span));
                }
                // A value that is not UTF-8 is read with U+FFFD in place
                // of the bytes that are not, as a path that is not is
                // shown: SARFAR strings are UTF-8.
                match std::env::var_os(&name) {
                    Some(value) => {
                        let text = Value::Str(value.to_string_lossy().into_owned());
                        let value = if which == Builtin::EnvSecret {
                            Value::Secret(Box::new(text))
                        } else {
                            text
                        };
                        self.variant("Option.Some", vec![value], span)
                    }
                    None => self.variant("Option.None", Vec::new(), span),
                }
            }
            _ => Err(self.internal(span, "not an I/O built-in")),
        }
    }

    /// `SFR-E0094` (v0.67): `env` asked for a variable the run does not
    /// grant. Unlike a refused file call, which is a `Result.Err` the
    /// program can handle, this stops the program: an `Option` has no room
    /// for the reason, and `None` would read as "not set". The words follow
    /// a refused `read_file`: the CLI's flag or the tool argument of
    /// `sarfar mcp`, the names a list grant covers, or the declarations
    /// the run was narrowed to.
    fn env_refused(&self, name: &str, span: Span) -> Box<Diagnostic> {
        let options = self.io.options;
        let (flag, arg) = (AllowKind::Env.flag(), AllowKind::Env.mcp_argument());
        let quoted = |names: &[String]| {
            names
                .iter()
                .map(|n| format!("`{n}`"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let declared: Vec<&AllowDecl> = options
            .declared
            .iter()
            .filter(|decl| decl.kind == AllowKind::Env)
            .collect();
        let (message, fix) = match &options.env {
            // Narrowed to the names the program declares (v0.52 rules).
            EnvAccess::Names(_) if !declared.is_empty() => (
                format!(
                    "permission denied: reading the environment variable `{name}` is outside the variables this program declares ({})",
                    declared
                        .iter()
                        .map(|d| format!("`{}`", d.text()))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                format!(
                    "Declare it in the file you run, `@allow(env: \"{}\")`, or read a variable the program declares.",
                    crate::pretty::escape_source(name)
                ),
            ),
            EnvAccess::Names(names) if !names.is_empty() => {
                let mut wider = names.clone();
                wider.push(name.to_string());
                match options.interface {
                    Interface::Cli => (
                        format!(
                            "permission denied: reading the environment variable `{name}` is outside the variables granted with `{flag}` ({})",
                            quoted(names)
                        ),
                        format!("Grant it too: `{flag}={}`.", wider.join(",")),
                    ),
                    Interface::Mcp => (
                        format!(
                            "permission denied: reading the environment variable `{name}` is outside the variables the `{arg}` argument of the tool call grants ({})",
                            quoted(names)
                        ),
                        format!("Add it to that list: `\"{arg}\": [{}]`.", json_list(&wider)),
                    ),
                }
            }
            _ => match options.interface {
                Interface::Cli => (
                    format!(
                        "permission denied: reading the environment variable `{name}` needs `{flag}`"
                    ),
                    format!(
                        "Run it with `{flag}={name}` (this variable) or `{flag}` (every variable). The program cannot grant itself access."
                    ),
                ),
                Interface::Mcp => (
                    format!(
                        "permission denied: reading the environment variable `{name}` needs the `{arg}` argument of the tool call; the server's own environment is never passed on without it"
                    ),
                    format!(
                        "Pass `\"{arg}\": [{}]` (this variable) or `\"{arg}\": true` (every variable) in the tool call.",
                        json_list(&[name.to_string()])
                    ),
                ),
            },
        };
        self.diag(ErrorId::EnvNotGranted, span, message, Some(fix))
    }

    /// `Result.Ok(value)` or `Result.Err(message)`.
    fn result(&self, result: Result<Value, String>, span: Span) -> Rt<Value> {
        match result {
            Ok(value) => self.variant("Result.Ok", vec![value], span),
            Err(message) => self.variant("Result.Err", vec![Value::Str(message)], span),
        }
    }

    /// The real path `path` names, if the run's permissions allow `need` on
    /// it. `..` and symbolic links are resolved first, so neither can lead
    /// out of an allowed directory.
    fn permitted(&self, path: &str, need: Need) -> Result<PathBuf, String> {
        let access = match need {
            Need::Read => &self.io.options.read,
            Need::Write => &self.io.options.write,
        };
        // A program that declares directories of this kind (v0.52) was
        // narrowed to them: the declaration refuses, not a missing grant.
        let kind = match need {
            Need::Read => AllowKind::Read,
            Need::Write => AllowKind::Write,
        };
        let declared: Vec<String> = self
            .io
            .options
            .declared
            .iter()
            .filter(|decl| decl.kind == kind)
            .map(|decl| decl.dir.is_some().then(|| format!("`{}`", decl.text())))
            .collect::<Option<_>>()
            .unwrap_or_default();
        let denied = || {
            if declared.is_empty() {
                need.refusal(path, self.io.options.interface)
            } else {
                format!(
                    "permission denied: {} `{path}` is outside the directories this program declares ({})",
                    need.verb(),
                    declared.join(", ")
                )
            }
        };
        // A relative path starts from the run's directory for files, the
        // call's `root` under `sarfar mcp` (v0.54). Messages show the path
        // as the program wrote it.
        let target = match &self.io.options.files_dir {
            Some(dir) if Path::new(path).is_relative() => dir.join(path),
            _ => PathBuf::from(path),
        };
        let roots = match access {
            Access::Denied => return Err(denied()),
            Access::Everywhere => return Ok(target),
            Access::Under(roots) => roots,
        };
        let real = resolve(&target, need).map_err(|e| io_error(path, need, &e))?;
        let inside = roots.iter().any(|root| {
            root.canonicalize()
                .map(|root| real.starts_with(root))
                .unwrap_or(false)
        });
        if inside {
            Ok(real)
        } else if declared.is_empty() {
            // A grant was given, and does not reach the path (v0.59).
            Err(need.outside(path, roots, self.io.options))
        } else {
            Err(denied())
        }
    }
}

/// The canonical path a read or write would touch. A file being written may
/// not exist yet, so its parent directory is resolved instead. It is
/// compared with roots resolved the same way and then opened, never shown,
/// so on Windows it keeps the `\\?\` prefix `std` gives it, unlike the
/// paths of [`crate::paths`].
fn resolve(path: &Path, need: Need) -> std::io::Result<PathBuf> {
    match need {
        Need::Read => path.canonicalize(),
        Need::Write => {
            // `symlink_metadata` does not follow links. Anything that exists,
            // including a link, is resolved through it, so a dangling link
            // fails to resolve instead of letting the write follow it out.
            match fs::symlink_metadata(path) {
                Ok(_) => return path.canonicalize(),
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(err),
                Err(_) => {}
            }
            let name = path.file_name().ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a file name")
            })?;
            let parent = match path.parent() {
                Some(dir) if !dir.as_os_str().is_empty() => dir.canonicalize()?,
                _ => std::env::current_dir()?,
            };
            Ok(parent.join(name))
        }
    }
}

/// Largest file `read_file` returns, so a huge file cannot exhaust memory.
const MAX_READ_BYTES: u64 = 64 * 1024 * 1024;

/// Read the checked, resolved path. Only regular files: a directory, a
/// FIFO, or a device inside an allowed directory is an error, not a hang.
fn read_regular_file(real: &Path, shown: &str) -> Result<String, String> {
    use std::io::Read;
    let meta = fs::metadata(real).map_err(|e| io_error(shown, Need::Read, &e))?;
    if !meta.is_file() {
        return Err(format!("cannot read `{shown}`: not a regular file"));
    }
    if meta.len() > MAX_READ_BYTES {
        return Err(format!(
            "cannot read `{shown}`: larger than {} MiB",
            MAX_READ_BYTES / (1024 * 1024)
        ));
    }
    let file = fs::File::open(real).map_err(|e| io_error(shown, Need::Read, &e))?;
    let mut text = String::new();
    file.take(MAX_READ_BYTES)
        .read_to_string(&mut text)
        .map_err(|e| io_error(shown, Need::Read, &e))?;
    Ok(text)
}

/// Write the checked, resolved path. If a link appeared there after the
/// check, refuse instead of following it.
fn write_no_follow(real: &Path, shown: &str, bytes: &[u8]) -> Result<Value, String> {
    if fs::symlink_metadata(real).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(format!("cannot write `{shown}`: it is a symbolic link"));
    }
    fs::write(real, bytes).map_err(|e| io_error(shown, Need::Write, &e))?;
    i64::try_from(bytes.len())
        .map(Value::Int)
        .map_err(|_| format!("cannot write `{shown}`: too large"))
}

fn io_error(path: &str, need: Need, err: &std::io::Error) -> String {
    format!(
        "cannot {} `{path}`: {err}",
        match need {
            Need::Read => "read",
            Need::Write => "write",
        }
    )
}

fn trim_newline(mut line: String) -> String {
    if line.ends_with('\n') {
        line.pop();
        if line.ends_with('\r') {
            line.pop();
        }
    }
    line
}

/// Names as the items of a JSON list to copy into a tool call (v0.67).
fn json_list(names: &[String]) -> String {
    names
        .iter()
        .map(|name| crate::capabilities::json_string(name))
        .collect::<Vec<_>>()
        .join(", ")
}
