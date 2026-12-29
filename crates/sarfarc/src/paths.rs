//! Paths as SARFAR shows and compares them (v0.55).
//!
//! On Windows, `std::fs::canonicalize` returns verbatim paths, `\\?\C:\x`
//! or `\\?\UNC\server\share\x`, which few programs accept and no one types.
//! [`canonicalize`] drops that prefix when the plain path names the same
//! file, as the `dunce` crate does, so a resolved path can be shown, and
//! compared with another resolved path, the way the user spells it.
//! Every resolved path that is shown or compared with another (an imported
//! file, the directory imports must stay in, a directory an `@allow`
//! names) comes from here, so both sides of a comparison have the same
//! form.
//!
//! The rule for printed paths: a path is shown as the platform spells it.
//! The part the user typed is kept as typed, and what SARFAR adds to it (a
//! file found under a directory by `sarfar test <dir>`, the directory an
//! `@allow` names) is joined with the platform's separator, `\` on
//! Windows. A resolved path is absolute and has no `\\?\` prefix when it
//! can do without one.
//!
//! [`strip_verbatim`] is plain string logic, the same on every host, so its
//! tests run everywhere; [`simplified`] applies it on Windows only, since a
//! Unix file name may hold `\\?\`.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// `path` resolved as `std::fs::canonicalize` resolves it (absolute, with
/// `.`, `..` and symbolic links resolved), then [`simplified`].
pub fn canonicalize(path: &Path) -> io::Result<PathBuf> {
    path.canonicalize().map(simplified)
}

/// Whether `real`, resolved, is the file `log`: the same path (without
/// regard to case on Windows and macOS, whose file systems usually ignore
/// it), or on Unix the same device and inode, which a hard link shares.
pub(crate) fn same_file(real: &Path, log: &Path) -> bool {
    if real == log {
        return true;
    }
    if cfg!(any(windows, target_os = "macos"))
        && real.to_string_lossy().to_lowercase() == log.to_string_lossy().to_lowercase()
    {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(a), Ok(b)) = (std::fs::metadata(real), std::fs::metadata(log)) {
            return a.dev() == b.dev() && a.ino() == b.ino();
        }
    }
    false
}

/// What a file that no program is given is, for the words of a refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Withheld {
    /// The key of the audit logs ([`crate::chain::AuditKey`]).
    Key,
    /// The token a client of `sarfar serve` shows.
    Token,
    /// Anything in the directory `sarfar serve` keeps its audit logs in.
    Logs,
    /// The password of a granted database ([`crate::db::Databases`]).
    Password,
    /// The key a person approves with ([`crate::approvals::Store`]).
    ApprovalKey,
    /// Anything in the directory of requests and answers.
    Approvals,
}

impl Withheld {
    /// What the file is, after its name.
    pub fn what(self) -> &'static str {
        match self {
            Withheld::Key => "holds the host's key for its audit logs",
            Withheld::Token => "holds the token of the server's clients",
            Withheld::Logs => "is in the directory of the server's audit logs",
            Withheld::Password => "holds the password of a database",
            Withheld::ApprovalKey => "holds the key that approvals are made with",
            Withheld::Approvals => "is in the directory of approvals",
        }
    }
}

/// The files this process gives to no program, resolved, and the
/// directories of which it gives nothing.
static WITHHELD: Mutex<Vec<(PathBuf, Withheld)>> = Mutex::new(Vec::new());

/// Withhold `file` from every program this process runs, checks, or reads
/// about from now on: `read_file` and `write_file` refuse it whatever the
/// grants, and no import, manifest, or lock is read from it, so no snippet
/// of it is shown either. For the key of the audit logs
/// ([`crate::chain::AuditKey`]) and the token of a server. For the whole
/// process, not for one run: a server's client chooses the options of each
/// request, and must not choose this. For [`Withheld::Logs`] and
/// [`Withheld::Approvals`], `file` is a directory, and everything in it is
/// withheld, what is made there later too.
pub fn withhold(file: &Path, what: Withheld) {
    let real = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    let mut all = WITHHELD.lock().unwrap_or_else(|broken| broken.into_inner());
    let entry = (real, what);
    if !all.contains(&entry) {
        all.push(entry);
    }
}

/// Whether [`withhold_environments`] was called.
static NO_ENVIRONMENTS: AtomicBool = AtomicBool::new(false);

/// Withhold the files in which Linux shows the environment of a process,
/// `/proc/PID/environ`: a password is in this one's, and in that of the
/// process that started it.
pub fn withhold_environments() {
    NO_ENVIRONMENTS.store(true, Ordering::Relaxed);
}

/// Texts no file is read for that holds one: the keys themselves. A key's
/// file that was renamed while the process runs (how a key is rotated),
/// or a copy of it, is another path and may be another file.
static WITHHELD_BYTES: Mutex<Vec<(std::sync::Arc<[u8]>, Withheld)>> = Mutex::new(Vec::new());

/// Withhold every file that holds `bytes` ([`withhold`]).
pub fn withhold_bytes(bytes: &std::sync::Arc<[u8]>, what: Withheld) {
    let mut all = WITHHELD_BYTES
        .lock()
        .unwrap_or_else(|broken| broken.into_inner());
    if !bytes.is_empty() && !all.iter().any(|(kept, _)| kept == bytes) {
        all.push((bytes.clone(), what));
    }
}

/// What `text` holds that is withheld ([`withhold_bytes`]), if anything.
pub fn holds_withheld(text: &[u8]) -> Option<Withheld> {
    let all = WITHHELD_BYTES
        .lock()
        .unwrap_or_else(|broken| broken.into_inner());
    all.iter()
        .find(|(kept, _)| text.windows(kept.len()).any(|part| part == &**kept))
        .map(|(_, what)| *what)
}

/// The error of a file that is withheld.
fn refused(what: Withheld) -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!("it {}", what.what()),
    )
}

/// Whether `real` is inside the directory `dir`, both resolved; without
/// regard to case where file systems usually ignore it, as for
/// [`same_file`].
fn inside(real: &Path, dir: &Path) -> bool {
    if real.starts_with(dir) {
        return true;
    }
    let lower = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    cfg!(any(windows, target_os = "macos")) && lower(real).starts_with(lower(dir))
}

/// What `file` was withheld as ([`withhold`]), under this or any other
/// name of it. `None` for a file that is not.
pub fn withheld(file: &Path) -> Option<Withheld> {
    let all = WITHHELD.lock().unwrap_or_else(|broken| broken.into_inner());
    let no_environments = NO_ENVIRONMENTS.load(Ordering::Relaxed);
    if all.is_empty() && !no_environments {
        return None;
    }
    // A file that is not there yet is in a directory that is.
    let real = file.canonicalize().unwrap_or_else(|_| {
        let parent = file.parent().map(|dir| match dir.as_os_str().is_empty() {
            true => Path::new("."),
            false => dir,
        });
        match (
            parent.and_then(|dir| dir.canonicalize().ok()),
            file.file_name(),
        ) {
            (Some(dir), Some(name)) => dir.join(name),
            _ => file.to_path_buf(),
        }
    });
    if no_environments && real.starts_with("/proc") && real.ends_with("environ") {
        return Some(Withheld::Password);
    }
    all.iter()
        .find(|(kept, what)| match what {
            Withheld::Logs | Withheld::Approvals => inside(&real, kept),
            Withheld::Key | Withheld::Token | Withheld::Password | Withheld::ApprovalKey => {
                same_file(&real, kept)
            }
        })
        .map(|(_, what)| *what)
}

/// The text of `file`, unless it is withheld.
pub fn read_text(file: &Path) -> io::Result<String> {
    if let Some(what) = withheld(file) {
        return Err(refused(what));
    }
    let text = std::fs::read_to_string(file)?;
    match holds_withheld(text.as_bytes()) {
        Some(what) => Err(refused(what)),
        None => Ok(text),
    }
}

/// `path` without a Windows verbatim prefix that it does not need, by
/// [`strip_verbatim`]. On other platforms, `path` as it is.
pub fn simplified(path: PathBuf) -> PathBuf {
    if cfg!(windows) {
        if let Some(plain) = path.to_str().and_then(strip_verbatim) {
            return PathBuf::from(plain);
        }
    }
    path
}

/// The plain form of a Windows verbatim path: `\\?\C:\x\y` is `C:\x\y`,
/// and `\\?\UNC\server\share\x` is `\\server\share\x`. This is string
/// logic and does not depend on the host.
///
/// `None` when `path` is not a verbatim path to a drive or a share, and
/// when its plain form would name something else, so the prefix must stay:
/// Windows takes a verbatim path literally but rewrites a plain one, so a
/// component that is empty, `.` or `..`, ends in a dot or a space, holds a
/// character a plain path cannot (`<>:"/|?*` or a control character), or is
/// a device name (`CON`, `NUL`, `COM1`, `LPT1`, ..., with or without an
/// extension) keeps the whole path verbatim.
///
/// Unlike `dunce`, a long path is stripped too: Rust's `std` adds the
/// prefix again itself when it opens a path longer than Windows allows
/// without one, and a long path compared with a short, stripped directory
/// must have been stripped the same way to be found inside it.
pub fn strip_verbatim(path: &str) -> Option<String> {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        let mut parts = rest.splitn(3, '\\');
        let server = parts.next()?;
        let share = parts.next()?;
        let tail = parts.next().unwrap_or("");
        return (plain_name(server) && plain_name(share) && plain_names(tail))
            .then(|| format!(r"\\{rest}"));
    }
    let rest = path.strip_prefix(r"\\?\")?;
    let drive = rest.as_bytes();
    let is_drive =
        drive.len() >= 3 && drive[0].is_ascii_alphabetic() && drive[1] == b':' && drive[2] == b'\\';
    (is_drive && plain_names(&rest[3..])).then(|| rest.to_string())
}

/// Whether every `\`-separated component of `tail` is a [`plain_name`].
/// One trailing separator is allowed, and so is an empty `tail` (a root).
fn plain_names(tail: &str) -> bool {
    let tail = tail.strip_suffix('\\').unwrap_or(tail);
    tail.is_empty() || tail.split('\\').all(plain_name)
}

/// A file name that means the same in a plain path as in a verbatim one.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with('.')
        && !name.ends_with(' ')
        && !name.chars().any(|c| {
            c.is_ascii_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '|' | '?' | '*')
        })
        && !device_name(name)
}

/// Names Windows keeps for devices in every directory, in any case.
const DEVICES: [&str; 32] = [
    "CON",
    "PRN",
    "AUX",
    "NUL",
    "CONIN$",
    "CONOUT$",
    "COM0",
    "COM1",
    "COM2",
    "COM3",
    "COM4",
    "COM5",
    "COM6",
    "COM7",
    "COM8",
    "COM9",
    "COM\u{b9}",
    "COM\u{b2}",
    "COM\u{b3}",
    "LPT0",
    "LPT1",
    "LPT2",
    "LPT3",
    "LPT4",
    "LPT5",
    "LPT6",
    "LPT7",
    "LPT8",
    "LPT9",
    "LPT\u{b9}",
    "LPT\u{b2}",
    "LPT\u{b3}",
];

/// Whether a plain path with `name` in it would name a device: `CON`,
/// `con.txt` and `NUL .sfr` all do. The part before the first dot counts,
/// without trailing spaces.
fn device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    DEVICES
        .iter()
        .any(|device| device.eq_ignore_ascii_case(stem))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_verbatim_drive_path_loses_its_prefix() {
        assert_eq!(
            strip_verbatim(r"\\?\C:\x\y.sfr").as_deref(),
            Some(r"C:\x\y.sfr")
        );
        assert_eq!(strip_verbatim(r"\\?\c:\x").as_deref(), Some(r"c:\x"));
        assert_eq!(strip_verbatim(r"\\?\D:\").as_deref(), Some(r"D:\"));
        assert_eq!(strip_verbatim(r"\\?\C:\x\").as_deref(), Some(r"C:\x\"));
        assert_eq!(
            strip_verbatim(r"\\?\C:\Users\me\café ünï\a b.sfr").as_deref(),
            Some(r"C:\Users\me\café ünï\a b.sfr")
        );
    }

    #[test]
    fn a_verbatim_share_becomes_a_unc_path() {
        assert_eq!(
            strip_verbatim(r"\\?\UNC\server\share\x\y.sfr").as_deref(),
            Some(r"\\server\share\x\y.sfr")
        );
        assert_eq!(
            strip_verbatim(r"\\?\UNC\server\share").as_deref(),
            Some(r"\\server\share")
        );
        assert_eq!(strip_verbatim(r"\\?\UNC\server"), None);
        assert_eq!(strip_verbatim(r"\\?\UNC\\share\x"), None);
        assert_eq!(strip_verbatim(r"\\?\UNC\server\share\con"), None);
    }

    #[test]
    fn other_paths_are_not_verbatim() {
        for path in [
            r"C:\x\y.sfr",
            r"\\server\share\x",
            "/tmp/x.sfr",
            "x.sfr",
            "",
            r"\\.\C:\x",
            r"\\?\Volume{0b1c}\x",
            r"\\?\GLOBALROOT\Device\x",
            r"\\?\C:",
            r"\\?\C:x",
            r"\\?\1:\x",
        ] {
            assert_eq!(strip_verbatim(path), None, "{path}");
        }
    }

    #[test]
    fn names_a_plain_path_would_change_keep_the_prefix() {
        for path in [
            r"\\?\C:\x\..\y",
            r"\\?\C:\x\.\y",
            r"\\?\C:\x\\y",
            r"\\?\C:\x.\y",
            r"\\?\C:\x \y",
            r"\\?\C:\x\a<b",
            r"\\?\C:\x\a:b",
            r"\\?\C:\x\a/b",
            r"\\?\C:\x\a|b",
            r"\\?\C:\x\a?b",
            r"\\?\C:\x\a*b",
            r#"\\?\C:\x\a"b"#,
            "\\\\?\\C:\\x\\a\tb",
            r"\\?\C:\x\CON",
            r"\\?\C:\x\con.txt",
            r"\\?\C:\x\Nul .sfr",
            r"\\?\C:\x\com1",
            r"\\?\C:\x\LPT9.log\y",
            r"\\?\C:\x\conin$",
            r"\\?\C:\x\COM²",
            r"\\?\C:\x\lpt³.txt",
        ] {
            assert_eq!(strip_verbatim(path), None, "{path}");
        }
    }

    #[test]
    fn names_that_only_look_like_devices_are_plain() {
        for name in [
            "console",
            "com10",
            "lpt",
            "auxiliary",
            "nul_",
            "a.con",
            ".con",
        ] {
            let path = format!(r"\\?\C:\x\{name}");
            assert_eq!(
                strip_verbatim(&path),
                Some(format!(r"C:\x\{name}")),
                "{name}"
            );
        }
    }

    #[test]
    fn simplified_changes_paths_only_on_windows() {
        let verbatim = PathBuf::from(r"\\?\C:\x\y.sfr");
        let expected = if cfg!(windows) {
            PathBuf::from(r"C:\x\y.sfr")
        } else {
            verbatim.clone()
        };
        assert_eq!(simplified(verbatim), expected);
        assert_eq!(simplified(PathBuf::from("a/b")), PathBuf::from("a/b"));
    }

    #[test]
    fn canonicalize_resolves_and_never_leaves_a_verbatim_prefix() {
        let here = canonicalize(Path::new(".")).unwrap();
        assert!(here.is_absolute());
        assert!(!here.to_string_lossy().starts_with(r"\\?\"), "{here:?}");
        assert_eq!(canonicalize(&here.join(".")).unwrap(), here);
        assert!(canonicalize(Path::new("no such file, surely")).is_err());
    }
}
