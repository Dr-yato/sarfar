//! The sandbox on Linux: which rules Landlock is given, and which system
//! calls the filter lets through.

use std::io::Error;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use sarfarc::{on_waiting_thread, Access, RunOptions};

use super::{Kernel, Reach};
use crate::os::walls::{self, Handled, Instruction, Rules};

pub const SUPPORTED: bool = true;
pub const CONNECT: Option<sarfarc::db::ConnectUnix> = Some(walls::connect_unix);

// The rights to files of `linux/landlock.h`.
const EXECUTE: u64 = 1 << 0;
const WRITE_FILE: u64 = 1 << 1;
const READ_FILE: u64 = 1 << 2;
const READ_DIR: u64 = 1 << 3;
const REMOVE_FILE: u64 = 1 << 5;
const MAKE_REG: u64 = 1 << 8;
const TRUNCATE: u64 = 1 << 14;
/// Of a TCP port: to listen on it, and to connect to it.
const BIND_TCP: u64 = 1 << 0;
const CONNECT_TCP: u64 = 1 << 1;
/// Abstract Unix sockets, and signals.
const SCOPES: u64 = 0b11;

/// Every right to files the ABI knows, of those this version does: all of
/// them are refused where no rule gives them.
fn file_rights(abi: u32) -> u64 {
    // EXECUTE to MAKE_SYM, then REFER, TRUNCATE, and IOCTL_DEV.
    let known = match abi {
        0 | 1 => 13,
        2 => 14,
        3 | 4 => 15,
        _ => 16,
    };
    (EXECUTE << known) - 1
}

/// What was open in this worker when it began, but for standard input,
/// output, and error: files that whoever started `sarfar` left open, and
/// that nobody granted. One that is named on the command line (`<(...)` of a
/// shell is `/dev/fd/63`) is opened again by that name before the program
/// runs, so all of them can be closed when the sandbox goes up: once, since
/// their numbers are given out again.
static INHERITED: Mutex<Vec<i32>> = Mutex::new(Vec::new());

/// Called when a worker begins, before it opens anything.
pub fn begin() {
    if let Ok(mut inherited) = INHERITED.lock() {
        *inherited = walls::open_files();
    }
}

pub fn kernel() -> Kernel {
    let kernel = Kernel {
        landlock: walls::landlock_abi(),
        seccomp: walls::seccomp_available(),
    };
    #[cfg(test)]
    let kernel = tests::as_older(kernel);
    kernel
}

/// Put up what there is, first the rules, whose calls the filter refuses.
/// What is given back is what holds now: a part that could not be put up
/// counts as one the kernel does not have.
pub fn enclose(options: &RunOptions, reach: &Reach) -> Kernel {
    if let Ok(mut inherited) = INHERITED.lock() {
        walls::close_files(&std::mem::take(&mut *inherited));
    }
    let mut kernel = kernel();
    let whole = options.sandbox.is_some_and(|sandbox| sandbox.whole);
    if kernel.landlock > 0 && rules(options, reach, kernel.landlock, whole).is_err() {
        kernel.landlock = 0;
    }
    if kernel.seccomp {
        let threads = [std::process::id(), walls::thread_id()];
        let filter = filter(&HERE, reach, threads);
        kernel.seccomp = walls::filter_calls(&filter, whole).is_ok();
    }
    kernel
}

/// Hold this thread, and with `whole` the one that waits for it, to rules
/// that give what `options` grant.
fn rules(options: &RunOptions, reach: &Reach, abi: u32, whole: bool) -> Result<(), Error> {
    let known = file_rights(abi);
    let rules = Rules::new(
        Handled {
            files: known,
            net: BIND_TCP | CONNECT_TCP,
            scoped: SCOPES,
        },
        abi,
    )?;
    let grants = [
        (&options.read, READ_FILE),
        // What `write_file` does: open a file to write it, cut it to
        // nothing, make it when it is not there.
        (&options.write, WRITE_FILE | TRUNCATE | MAKE_REG),
    ];
    for (access, rights) in grants {
        let root = [PathBuf::from("/")];
        let places: &[PathBuf] = match access {
            Access::Denied => &[],
            Access::Everywhere => &root,
            Access::Under(dirs) => dirs,
        };
        for place in places {
            allow(&rules, place, rights & known)?;
        }
    }
    if let Some(store) = &options.approvals.store {
        // Read an answer; make the mark of a used one, and have it on the
        // disk, for which the directory is opened; and make a question under
        // another name and give it its own, which the kernel sees as one
        // file removed and one made.
        let rights = READ_FILE | READ_DIR | WRITE_FILE | MAKE_REG | REMOVE_FILE;
        allow(&rules, store.dir(), rights & known)?;
    }
    if abi >= 4 {
        for port in &reach.ports {
            rules.port(*port, CONNECT_TCP)?;
        }
    }
    if whole {
        // Landlock holds a thread, not a process, before its ABI 8.
        let (both, other) = (Arc::new(rules), "the waiting thread is not there");
        let rules = Arc::clone(&both);
        on_waiting_thread(move || rules.hold_this_thread()).ok_or(Error::other(other))??;
        return both.hold_this_thread();
    }
    rules.hold_this_thread()
}

/// Give `rights` under `place`, a directory, or to it alone when it is a
/// file. A place that is not there gives nothing: a program could read
/// nothing in it either.
fn allow(rules: &Rules, place: &Path, rights: u64) -> Result<(), Error> {
    const O_PATH: i32 = 0o10_000_000;
    let opened = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(O_PATH)
        .open(place);
    let Ok(at) = opened else {
        return Ok(());
    };
    let rights = if at.metadata()?.is_dir() {
        rights
    } else {
        rights & !(READ_DIR | MAKE_REG | REMOVE_FILE)
    };
    rules.path(&at, rights)
}

/// The numbers of the system calls the interpreter needs on one
/// architecture. Whatever is not here is refused.
struct Calls {
    /// `AUDIT_ARCH_*`, what the kernel calls this architecture.
    arch: u32,
    /// Let through whatever their arguments are.
    always: &'static [u32],
    /// The same, only when a database is granted.
    network: &'static [u32],
    /// The same, only when a person can be asked: to have a file on the
    /// disk, to rename one, and to take one back that could not be written.
    approvals: &'static [u32],
    /// `open`, where there is one.
    open: Option<u32>,
    openat: u32,
    mmap: u32,
    mprotect: u32,
    madvise: u32,
    fcntl: u32,
    ioctl: u32,
    tgkill: u32,
    tkill: u32,
    socket: u32,
    sendto: u32,
    setsockopt: u32,
    getsockopt: u32,
}

const X86_64: Calls = Calls {
    arch: 0xC000_003E,
    always: &[
        0,   // read
        1,   // write
        202, // futex
        12,  // brk
        11,  // munmap
        25,  // mremap
        3,   // close
        5,   // fstat
        4,   // stat
        6,   // lstat
        262, // newfstatat
        332, // statx
        8,   // lseek
        17,  // pread64
        19,  // readv
        20,  // writev
        89,  // readlink
        21,  // access
        269, // faccessat
        77,  // ftruncate, of an audit log on a full disk
        439, // faccessat2, which glibc's realpath asks of `a/..`
        267, // readlinkat
        79,  // getcwd
        228, // clock_gettime
        96,  // gettimeofday
        201, // time
        35,  // nanosleep
        230, // clock_nanosleep
        219, // restart_syscall
        24,  // sched_yield
        204, // sched_getaffinity
        318, // getrandom
        13,  // rt_sigaction
        14,  // rt_sigprocmask
        15,  // rt_sigreturn
        131, // sigaltstack
        39,  // getpid
        186, // gettid
        273, // set_robust_list
        334, // rseq
        60,  // exit
        231, // exit_group
    ],
    network: &[
        42,  // connect
        45,  // recvfrom
        48,  // shutdown
        51,  // getsockname
        52,  // getpeername
        7,   // poll
        271, // ppoll
    ],
    approvals: &[
        74, // fsync
        82, // rename
        87, // unlink
    ],
    open: Some(2),
    openat: 257,
    mmap: 9,
    mprotect: 10,
    madvise: 28,
    fcntl: 72,
    ioctl: 16,
    tgkill: 234,
    tkill: 200,
    socket: 41,
    sendto: 44,
    setsockopt: 54,
    getsockopt: 55,
};

const AARCH64: Calls = Calls {
    arch: 0xC000_00B7,
    always: &[
        63,  // read
        64,  // write
        98,  // futex
        214, // brk
        215, // munmap
        216, // mremap
        57,  // close
        80,  // fstat
        79,  // newfstatat
        291, // statx
        62,  // lseek
        67,  // pread64
        65,  // readv
        66,  // writev
        78,  // readlinkat
        48,  // faccessat
        46,  // ftruncate
        439, // faccessat2
        17,  // getcwd
        113, // clock_gettime
        169, // gettimeofday
        101, // nanosleep
        115, // clock_nanosleep
        128, // restart_syscall
        124, // sched_yield
        123, // sched_getaffinity
        278, // getrandom
        134, // rt_sigaction
        135, // rt_sigprocmask
        139, // rt_sigreturn
        132, // sigaltstack
        172, // getpid
        178, // gettid
        99,  // set_robust_list
        293, // rseq
        93,  // exit
        94,  // exit_group
    ],
    network: &[
        203, // connect
        207, // recvfrom
        210, // shutdown
        204, // getsockname
        205, // getpeername
        73,  // ppoll
    ],
    approvals: &[
        82, // fsync
        38, // renameat
        35, // unlinkat
    ],
    open: None,
    openat: 56,
    mmap: 222,
    mprotect: 226,
    madvise: 233,
    fcntl: 25,
    ioctl: 29,
    tgkill: 131,
    tkill: 130,
    socket: 198,
    sendto: 206,
    setsockopt: 208,
    getsockopt: 209,
};

const HERE: Calls = if cfg!(target_arch = "x86_64") {
    X86_64
} else {
    AARCH64
};

// The answers of a filter.
const LET_THROUGH: u32 = 0x7FFF_0000;
const KILL_PROCESS: u32 = 0x8000_0000;
const REFUSE: u32 = 0x0005_0000; // with an error number in the low half
const EPERM: u32 = 1;
const ENOSYS: u32 = 38;

/// The calls from here on have the same numbers on every architecture, and
/// are newer than 2018. They are refused as calls the kernel does not have,
/// so that a C library that tries one goes on with the older call it stands
/// for.
const NEWER_CALLS: u32 = 424;

fn instruction(code: u16, k: u32, yes: u8, no: u8) -> Instruction {
    Instruction { code, yes, no, k }
}

/// Load the word at `offset` of the kernel's `struct seccomp_data`.
fn load(offset: u32) -> Instruction {
    instruction(0x20, offset, 0, 0)
}

fn answer(k: u32) -> Instruction {
    instruction(0x06, k, 0, 0)
}

/// Skip `yes` instructions when the loaded word is `k`, else `no`.
fn if_is(k: u32, yes: u8, no: u8) -> Instruction {
    instruction(0x15, k, yes, no)
}

/// Skip `yes` instructions when the loaded word is at least `k`, else `no`.
fn if_from(k: u32, yes: u8, no: u8) -> Instruction {
    instruction(0x35, k, yes, no)
}

/// A condition on one argument of a call: its lower 32 bits, which is all
/// the kernel reads of these, under a mask, are one of some values.
struct Fits<'a> {
    argument: u32,
    mask: u32,
    values: &'a [u32],
}

/// What a run needs of the kernel once it is checked, as a list of what is
/// let through. A list of what is refused would have to know every call that
/// is dangerous, those of kernels to come too; and what the interpreter does
/// after this point is little: it computes, takes and gives back memory,
/// reads and writes descriptors that are open, opens the files of its
/// grants, and speaks to its databases. No thread, no process, and no
/// library is started any more. A call that is missed here fails with an
/// error and stops nobody, which is why the answer is not to kill.
///
/// `threads` are the numbers of the threads of this process, to which it may
/// send a signal: `abort` does.
fn filter(calls: &Calls, reach: &Reach, threads: [u32; 2]) -> Vec<Instruction> {
    let mut filter = vec![
        // Another architecture's calls have other numbers: `int 0x80` on
        // x86-64 makes 32-bit ones. SARFAR makes none.
        load(4),
        if_is(calls.arch, 1, 0),
        answer(KILL_PROCESS),
        // As have those of x32, which have this bit, under the same
        // architecture.
        load(0),
        if_from(0x4000_0000, 0, 1),
        answer(KILL_PROCESS),
    ];
    let mut on = |number: u32, conditions: &[Fits]| {
        let mut body = Vec::new();
        for fits in conditions {
            body.push(load(16 + 8 * fits.argument));
            body.push(instruction(0x54, fits.mask, 0, 0));
            for (at, value) in fits.values.iter().enumerate() {
                // Past the other values and the refusal.
                body.push(if_is(*value, (fits.values.len() - at) as u8, 0));
            }
            body.push(answer(REFUSE | EPERM));
        }
        body.push(answer(LET_THROUGH));
        filter.push(if_is(number, 0, body.len() as u8));
        filter.extend(body);
    };
    for number in calls.always {
        on(*number, &[]);
    }
    if reach.approvals {
        for number in calls.approvals {
            on(*number, &[]);
        }
    }
    // Memory is never made executable: nothing is loaded any more.
    const PROT_EXEC: u32 = 4;
    let not_code = Fits {
        argument: 2,
        mask: PROT_EXEC,
        values: &[0],
    };
    on(calls.mmap, std::slice::from_ref(&not_code));
    on(calls.mprotect, &[not_code]);
    // Memory is given back, or asked for in large pages. Root could also
    // have the kernel take pages of the machine out of use (MADV_HWPOISON,
    // MADV_SOFT_OFFLINE).
    let given_back = Fits {
        argument: 2,
        mask: !0,
        // MADV_DONTNEED, MADV_FREE, MADV_HUGEPAGE
        values: &[4, 8, 14],
    };
    on(calls.madvise, &[given_back]);
    // Files are opened only in a way some grant allows. Where, is
    // Landlock's; that a file opened to be read is not cut is its too only
    // since ABI 3.
    // The two bits of O_WRONLY and O_RDWR. Both together open a file neither
    // to read nor to write it, so Landlock asks for no right: with O_TRUNC
    // that cut any file to nothing before ABI 3, and it opens any device.
    const WRITES: u32 = 3;
    const O_CREAT: u32 = 0o100;
    const O_TRUNC: u32 = 0o1000;
    let written = [1, 2, 1 | O_TRUNC, 2 | O_TRUNC, 0];
    let (read, write) = (
        reach.read || reach.approvals,
        reach.write || reach.approvals,
    );
    let (mask, values): (u32, &[u32]) = match (read, write) {
        (false, false) => (0, &[]),
        (true, false) => (WRITES | O_CREAT | O_TRUNC, &[0]),
        (false, true) => (WRITES | O_TRUNC, &written[..4]),
        (true, true) => (WRITES | O_TRUNC, &written),
    };
    if !values.is_empty() {
        let opens = [(Some(calls.openat), 2), (calls.open, 1)];
        for (number, argument) in opens {
            if let Some(number) = number {
                on(
                    number,
                    &[Fits {
                        argument,
                        mask,
                        values,
                    }],
                );
            }
        }
    }
    // Look at the flags of a descriptor, and copy one (F_GETFD, F_GETFL,
    // F_DUPFD_CLOEXEC): not the calls that have the kernel send signals
    // (F_SETOWN, F_SETSIG, and F_SETFL with O_ASYNC), and none that changes a
    // file that others have open too, such as that a log is only added to.
    let flags = Fits {
        argument: 1,
        mask: !0,
        values: &[1, 3, 1030],
    };
    on(calls.fcntl, &[flags]);
    let ours = Fits {
        argument: 0,
        mask: !0,
        values: &[threads[0]],
    };
    on(calls.tgkill, &[ours]);
    let ours = Fits {
        argument: 0,
        mask: !0,
        values: &threads,
    };
    on(calls.tkill, &[ours]);
    let families: &[u32] = match (!reach.ports.is_empty(), reach.unix) {
        (false, false) => &[],
        // AF_INET, AF_INET6, AF_UNIX
        (true, false) => &[2, 10],
        (false, true) => &[1],
        (true, true) => &[2, 10, 1],
    };
    if !families.is_empty() {
        for number in calls.network {
            on(*number, &[]);
        }
        let stream = [
            Fits {
                argument: 0,
                mask: !0,
                values: families,
            },
            // SOCK_STREAM, whatever flags are beside it.
            Fits {
                argument: 1,
                mask: 0xF,
                values: &[1],
            },
            // TCP and nothing that Landlock does not take for it (MPTCP).
            Fits {
                argument: 2,
                mask: !0,
                values: &[0, 6],
            },
        ];
        on(calls.socket, &stream);
        // MSG_FASTOPEN would connect without `connect`, past Landlock.
        const MSG_FASTOPEN: u32 = 0x2000_0000;
        let connected = Fits {
            argument: 3,
            mask: MSG_FASTOPEN,
            values: &[0],
        };
        on(calls.sendto, &[connected]);
        // The time limits of a socket, and that small messages are sent at
        // once: SOL_SOCKET with SO_RCVTIMEO and SO_SNDTIMEO, IPPROTO_TCP
        // with TCP_NODELAY. Other levels are other parts of the kernel: root
        // changes the rules of the firewall through that of IP.
        let set = [
            Fits {
                argument: 1,
                mask: !0,
                values: &[1, 6],
            },
            Fits {
                argument: 2,
                mask: !0,
                values: &[1, 20, 21],
            },
        ];
        on(calls.setsockopt, &set);
        // SO_ERROR: how a connection that was waited for ended.
        let asked = [
            Fits {
                argument: 1,
                mask: !0,
                values: &[1],
            },
            Fits {
                argument: 2,
                mask: !0,
                values: &[4],
            },
        ];
        on(calls.getsockopt, &asked);
        // How `connect` is given a time limit.
        const FIONBIO: u32 = 0x5421;
        let blocking = Fits {
            argument: 1,
            mask: !0,
            values: &[FIONBIO],
        };
        on(calls.ioctl, &[blocking]);
    }
    filter.push(if_from(NEWER_CALLS, 0, 1));
    filter.push(answer(REFUSE | ENOSYS));
    filter.push(answer(REFUSE | EPERM));
    filter
}

#[cfg(test)]
mod tests;
