//! The sandbox: what the kernel is asked to refuse the worker once the
//! program was read and checked, before any of it runs (`docs/security.md`,
//! "The sandbox").
//!
//! The interpreter decides what a program may reach. This is a second wall,
//! for a mistake in the first: the worker gives up, for good, what the
//! grants of the run do not need. It is made of two parts of Linux that need
//! no rights, no other program, and no change to the system:
//!
//! - **Landlock** refuses to open a file outside the granted directories,
//!   and a TCP connection to a port no granted database has.
//! - **seccomp** refuses every system call the interpreter does not need
//!   (`linux::filter`): to start a process or a program, to make a socket when no
//!   database is granted, to rename, remove, or change the rights of a file.
//!
//! Elsewhere there is nothing: neither macOS nor Windows lets a process do
//! this to itself with a documented interface that needs no installation.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use sarfarc::db::Place;
use sarfarc::{Access, RunOptions, Sandbox};

/// `--sandbox=MODE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// All of it, or the program does not start.
    Required,
    /// What this system has.
    On,
    Off,
}

impl Mode {
    pub fn parse(value: &str) -> Result<Mode, String> {
        match value {
            "required" => Ok(Mode::Required),
            "on" => Ok(Mode::On),
            "off" => Ok(Mode::Off),
            _ => Err(format!(
                "`--sandbox` takes `required`, `on`, or `off`, found `{value}`"
            )),
        }
    }

    /// The sandbox of a run: see [`Sandbox::whole`].
    pub fn sandbox(self, whole: bool) -> Option<Sandbox> {
        (self != Mode::Off).then_some(Sandbox {
            required: self == Mode::Required,
            whole,
            missing,
            raise,
            #[cfg(unix)]
            connect: CONNECT,
        })
    }
}

/// Whether what a sandbox lacks is not said here, because the server that
/// started this worker said it once.
static QUIET: AtomicBool = AtomicBool::new(false);

/// The server says what the sandbox lacks, not each of its workers.
pub fn quiet() {
    QUIET.store(true, Ordering::Relaxed);
}

/// What the kernel has of a sandbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Kernel {
    /// The ABI of Landlock, 0 without it.
    landlock: u32,
    seccomp: bool,
}

/// What a run may reach, as far as the walls are concerned.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Reach {
    read: bool,
    write: bool,
    /// The ports of the granted databases that are reached over TCP.
    ports: Vec<u16>,
    /// Whether one is reached over a Unix socket.
    unix: bool,
    /// Whether SARFAR, for the program, asks a person in a directory of
    /// approvals (`docs/approvals.md`): it reads answers there, writes
    /// questions, and marks what was used.
    approvals: bool,
}

impl Reach {
    fn of(options: &RunOptions) -> Reach {
        let some = |access: &Access| match access {
            Access::Denied => false,
            Access::Everywhere => true,
            Access::Under(dirs) => !dirs.is_empty(),
        };
        let mut reach = Reach {
            read: some(&options.read),
            write: some(&options.write),
            approvals: options.approvals.store.is_some(),
            ..Reach::default()
        };
        for database in &options.databases.granted {
            match &database.place {
                Place::Tcp { port, .. } => reach.ports.push(*port),
                Place::Unix { .. } => reach.unix = true,
            }
        }
        reach
    }
}

/// What `kernel` lacks for a run that may reach `reach`. A part that this
/// run does not need is not missed: without a grant of files, for one, the
/// filter alone refuses to open any.
fn lacks(kernel: Kernel, reach: &Reach) -> Vec<String> {
    if !SUPPORTED {
        return vec!["a sandbox: SARFAR has one on 64-bit Linux only (x86-64 and ARM64)".into()];
    }
    let mut lacks = Vec::new();
    if !kernel.seccomp {
        lacks.push("seccomp, the filter of system calls (or it is refused here, as in some containers), so the kernel keeps the program from no process, socket, or change to a file's name or rights".into());
    }
    let abi = kernel.landlock;
    if abi == 0 && (reach.read || reach.write || reach.approvals || !kernel.seccomp) {
        lacks.push("Landlock, the kernel's rules on files, so only the interpreter keeps the program to its granted directories".into());
    }
    if abi < 4 && !reach.ports.is_empty() {
        lacks.push(format!("Landlock's rules on TCP ports (its ABI 4, Linux 6.7; this is {abi}), so the kernel does not keep the program's connections to the ports of its databases"));
    }
    if abi < 6 && reach.unix {
        lacks.push(format!("Landlock's rule on abstract Unix sockets (its ABI 6, Linux 6.12; this is {abi}), so the kernel does not keep the program from those"));
    }
    lacks
}

/// What this system lacks for a sandbox around a run with `options`.
pub fn missing(options: &RunOptions) -> Vec<String> {
    lacks(kernel(), &Reach::of(options))
}

/// [`Sandbox::raise`]: put up what the kernel has, and say on standard
/// error, once, what it has not. Not on a system that never has it: there
/// the documents say so.
fn raise(options: &RunOptions) -> Vec<String> {
    static SAID: AtomicBool = AtomicBool::new(false);
    let reach = Reach::of(options);
    let lacks = lacks(enclose(options, &reach), &reach);
    let required = options.sandbox.is_some_and(|sandbox| sandbox.required);
    if cfg!(target_os = "linux")
        && !required
        && !QUIET.load(Ordering::Relaxed)
        && !lacks.is_empty()
        && !SAID.swap(true, Ordering::Relaxed)
    {
        eprintln!("{}", note(&lacks));
    }
    lacks
}

/// What is said of a sandbox that is not whole.
pub fn note(lacks: &[String]) -> String {
    format!(
        "note: the sandbox is not whole: this system lacks {} (docs/security.md, \"The sandbox\"; `--sandbox=required` refuses to run like this)",
        lacks.join("; and ")
    )
}

pub use system::begin;
#[cfg(unix)]
use system::CONNECT;
use system::{enclose, kernel, SUPPORTED};

#[cfg(all(
    target_os = "linux",
    target_pointer_width = "64",
    target_endian = "little",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod linux;
#[cfg(all(
    target_os = "linux",
    target_pointer_width = "64",
    target_endian = "little",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
use linux as system;

#[cfg(not(all(
    target_os = "linux",
    target_pointer_width = "64",
    target_endian = "little",
    any(target_arch = "x86_64", target_arch = "aarch64")
)))]
use nothing as system;

#[cfg(not(all(
    target_os = "linux",
    target_pointer_width = "64",
    target_endian = "little",
    any(target_arch = "x86_64", target_arch = "aarch64")
)))]
mod nothing {
    use super::{Kernel, Reach, RunOptions};

    pub const SUPPORTED: bool = false;
    #[cfg(unix)]
    pub const CONNECT: Option<sarfarc::db::ConnectUnix> = None;

    pub fn begin() {}

    pub fn kernel() -> Kernel {
        Kernel {
            landlock: 0,
            seccomp: false,
        }
    }

    pub fn enclose(_options: &RunOptions, _reach: &Reach) -> Kernel {
        kernel()
    }
}
