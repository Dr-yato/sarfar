//! What the worker process asks of the operating system, and the only
//! `unsafe` code of the CLI: a few C functions declared by hand (no crate
//! is added for them) and the allocator that counts the worker's heap.
//!
//! A worker is `sarfar` started again by `sarfar` itself to do the work
//! of one command or one `sarfar mcp` call on text an agent wrote
//! ([`crate::hard`]). Before it reads any of that text it calls
//! [`enter_worker`], which lowers its own limits:
//!
//! - **Memory, every platform.** [`Counting`], the global allocator of the
//!   binary, adds up in a worker with a memory limit the bytes the process
//!   has allocated and not freed. An allocation that would pass the limit,
//!   or that the system refuses, ends the process at once with
//!   [`MEMORY_EXIT`]. This is Rust code in the worker, not the kernel: it
//!   counts what is asked of the allocator, not the allocator's own
//!   overhead, and not the stacks, which have a fixed size. A process
//!   that is not such a worker pays one load of a flag per allocation.
//! - **Memory, 64-bit Linux.** `setrlimit(RLIMIT_AS)`: the kernel refuses
//!   address space past the limit, whatever asks for it.
//! - **CPU time, 64-bit Linux and macOS.** `setrlimit(RLIMIT_CPU)`: the
//!   kernel sends `SIGXCPU` at the limit and `SIGKILL` a second later.
//! - **Elapsed time, Unix.** `alarm`: the kernel sends `SIGALRM` two
//!   seconds after the wall-clock limit, should the process that started
//!   the worker not have stopped it by then (it stops it at the limit).
//! - **No core file** (`RLIMIT_CORE` 0), and on Linux the worker is killed
//!   when the thread that started it ends (`PR_SET_PDEATHSIG`).
//!
//! One thing it asks for the `sarfar serve` process itself, on Linux and
//! macOS: that an interrupt or a request to end is counted
//! ([`count_stop_signals`]) and does not end the process, so that the
//! server can end its calls first.
//!
//! And what [`crate::sandbox`] is made of ([`walls`]): Landlock and seccomp,
//! on 64-bit Linux.
//!
//! On Windows the worker has the allocator's limit and nothing from the
//! kernel; the process that started it enforces the times with its clock.

#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering};

/// The exit code of a worker that ran out of memory under its limit. No
/// command exits with it otherwise, and a SARFAR program cannot choose
/// the exit code of the process that runs it.
pub const MEMORY_EXIT: i32 = 112;

/// The exit code of a worker that could not lower its own limits, so it
/// did no work.
pub const SETUP_EXIT: i32 = 113;

/// Whether this process is a worker.
static WORKER: AtomicBool = AtomicBool::new(false);
/// Whether allocations are counted: in a worker with a memory limit, from
/// the moment the limit is set. Other processes pay one load for it.
static COUNTING: AtomicBool = AtomicBool::new(false);
/// Bytes allocated and not freed since counting began, as far as the
/// threads have reported them ([`UNREPORTED`]).
static LIVE: AtomicIsize = AtomicIsize::new(0);
/// The most [`LIVE`] may be.
static HEAP_LIMIT: AtomicIsize = AtomicIsize::new(isize::MAX);

/// A thread adds what it allocates and frees to a count of its own and
/// reports it to [`LIVE`] once it has moved by this much, so that an
/// allocation costs no locked instruction. An allocation of this size or
/// more is reported, and checked against the limit, before it is made;
/// the heap can pass the limit by less than this for each thread.
const REPORT_EVERY: isize = 4096;

thread_local! {
    /// What this thread allocated, less what it freed, since it last
    /// reported. No destructor and a constant start, so reading it never
    /// allocates.
    static UNREPORTED: Cell<isize> = const { Cell::new(0) };
}

/// The allocator of the `sarfar` binary: the system's, with a count.
pub struct Counting;

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Count `change` bytes more (or, negative, fewer). In a worker past its
/// limit a growth does not return.
#[inline]
fn count(change: isize) {
    if !COUNTING.load(Ordering::Relaxed) {
        return;
    }
    let unreported = UNREPORTED
        .try_with(|unreported| {
            let sum = unreported.get().wrapping_add(change);
            if change >= REPORT_EVERY || sum.abs() >= REPORT_EVERY {
                unreported.set(0);
                sum
            } else {
                unreported.set(sum);
                0
            }
        })
        // A thread that is ending: report at once.
        .unwrap_or(change);
    if unreported != 0 {
        let live = LIVE
            .fetch_add(unreported, Ordering::Relaxed)
            .wrapping_add(unreported);
        if change > 0 && live > HEAP_LIMIT.load(Ordering::Relaxed) {
            out_of_memory();
        }
    }
}

/// A size as a change of the count. No allocation is larger than
/// `isize::MAX` ([`Layout`]).
#[inline]
fn bytes(size: usize) -> isize {
    size as isize
}

/// The system gave no memory. In a worker this does not return; elsewhere
/// the caller returns the null pointer, and Rust aborts as it always did.
#[inline]
fn refused() {
    if WORKER.load(Ordering::Relaxed) {
        out_of_memory();
    }
}

// SAFETY: every method hands the request to `System` unchanged and
// returns what it returns; the counting beside it touches only atomics
// and a thread-local `Cell` of an integer.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(bytes(layout.size()));
        // SAFETY: the caller's contract is `System.alloc`'s.
        let block = unsafe { System.alloc(layout) };
        if block.is_null() {
            refused();
            count(-bytes(layout.size()));
        }
        block
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(bytes(layout.size()));
        // SAFETY: the caller's contract is `System.alloc_zeroed`'s.
        let block = unsafe { System.alloc_zeroed(layout) };
        if block.is_null() {
            refused();
            count(-bytes(layout.size()));
        }
        block
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract is `System.dealloc`'s.
        unsafe { System.dealloc(block, layout) };
        count(-bytes(layout.size()));
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let change = bytes(new_size) - bytes(layout.size());
        if change > 0 {
            count(change);
        }
        // SAFETY: the caller's contract is `System.realloc`'s.
        let moved = unsafe { System.realloc(block, layout, new_size) };
        if moved.is_null() {
            refused();
            // Not a worker: the old block is still there, at its old size.
            if change > 0 {
                count(-change);
            }
        } else if change < 0 {
            count(change);
        }
        moved
    }
}

/// End the process now with [`MEMORY_EXIT`]: no unwinding, no buffers
/// flushed, nothing allocated on the way.
fn out_of_memory() -> ! {
    exit_now(MEMORY_EXIT)
}

#[cfg(unix)]
fn exit_now(code: i32) -> ! {
    // SAFETY: `_exit` takes any status and does not return.
    unsafe { _exit(code) }
}

#[cfg(windows)]
fn exit_now(code: i32) -> ! {
    // SAFETY: the pseudo-handle of the current process is always valid,
    // and ending the current process with it does not return.
    unsafe {
        TerminateProcess(GetCurrentProcess(), code as u32);
    }
    std::process::abort()
}

#[cfg(not(any(unix, windows)))]
fn exit_now(_code: i32) -> ! {
    std::process::abort()
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> *mut std::ffi::c_void;
    fn TerminateProcess(process: *mut std::ffi::c_void, exit_code: u32) -> i32;
}

#[cfg(unix)]
extern "C" {
    fn _exit(status: std::ffi::c_int) -> !;
    fn alarm(seconds: std::ffi::c_uint) -> std::ffi::c_uint;
}

/// `struct rlimit` where `rlim_t` is 64 bits wide: every 64-bit Linux and
/// macOS.
#[cfg(all(
    target_pointer_width = "64",
    any(target_os = "linux", target_os = "android", target_os = "macos")
))]
mod rlimit {
    use std::ffi::c_int;

    #[repr(C)]
    struct RLimit {
        current: u64,
        maximum: u64,
    }

    extern "C" {
        fn getrlimit(resource: c_int, limit: *mut RLimit) -> c_int;
        fn setrlimit(resource: c_int, limit: *const RLimit) -> c_int;
    }

    /// The same numbers on Linux and macOS.
    pub const CPU: c_int = 0;
    pub const CORE: c_int = 4;
    /// Linux only: macOS takes the call and does not enforce it.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    pub const ADDRESS_SPACE: c_int = 9;

    /// Lower `resource` to `soft` and `hard`, or to the hard limit the
    /// process already has when that is lower: a process may not raise it.
    pub fn lower(resource: c_int, soft: u64, hard: u64) -> Result<(), String> {
        let mut now = RLimit {
            current: 0,
            maximum: 0,
        };
        // SAFETY: `now` is a valid `struct rlimit` to write to.
        if unsafe { getrlimit(resource, &mut now) } != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        // The soft limit is the one that is enforced, so an outer soft
        // limit (`ulimit -S`) that is lower stays as it is, too.
        let wanted = RLimit {
            current: soft.min(now.current).min(now.maximum),
            maximum: hard.min(now.maximum),
        };
        // SAFETY: `wanted` is a valid `struct rlimit` to read from.
        if unsafe { setrlimit(resource, &wanted) } != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(())
    }

    /// The enforced (soft) limit of this process, `None` for no limit.
    pub fn enforced(resource: c_int) -> Option<u64> {
        let mut now = RLimit {
            current: 0,
            maximum: 0,
        };
        // SAFETY: `now` is a valid `struct rlimit` to write to.
        let known = unsafe { getrlimit(resource, &mut now) } == 0;
        // No limit is 2^64 - 1 on Linux and 2^63 - 1 on macOS.
        (known && now.current < i64::MAX as u64).then_some(now.current)
    }
}

/// The limits this process itself runs under, which its workers inherit:
/// those of a shell's `ulimit` or a service manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Outer {
    /// Bytes of address space, where the kernel enforces it.
    pub memory: Option<u64>,
    /// Seconds of CPU time.
    pub cpu_seconds: Option<u64>,
}

/// The limits set outside `sarfar`.
pub fn outer() -> Outer {
    #[cfg(all(
        target_pointer_width = "64",
        any(target_os = "linux", target_os = "android")
    ))]
    return Outer {
        memory: rlimit::enforced(rlimit::ADDRESS_SPACE),
        cpu_seconds: rlimit::enforced(rlimit::CPU),
    };
    #[cfg(all(target_pointer_width = "64", target_os = "macos"))]
    return Outer {
        memory: None,
        cpu_seconds: rlimit::enforced(rlimit::CPU),
    };
    #[cfg(not(all(
        target_pointer_width = "64",
        any(target_os = "linux", target_os = "android", target_os = "macos")
    )))]
    Outer::default()
}

/// Make sure this process is told how its children end. A program started
/// with `SIGCHLD` ignored (some service managers and shells do it, and
/// it is inherited) has its children reaped by the kernel, and waiting
/// for one fails after it has done its work.
pub fn await_children() {
    #[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
    {
        const SIGCHLD: std::ffi::c_int = if cfg!(target_os = "macos") { 20 } else { 17 };
        // SAFETY: 0 is `SIG_DFL`; setting a signal to its default action
        // installs no handler.
        unsafe { signal(SIGCHLD, 0) };
    }
}

#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
extern "C" {
    fn signal(signal: std::ffi::c_int, handler: usize) -> usize;
}

#[cfg(any(target_os = "linux", target_os = "android"))]
extern "C" {
    fn prctl(option: std::ffi::c_int, ...) -> std::ffi::c_int;
}

/// The limits a worker lowers itself to; 0 for none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WorkerLimits {
    /// Bytes of memory.
    pub memory: u64,
    /// Seconds of CPU time.
    pub cpu_seconds: u64,
    /// Seconds of elapsed time.
    pub wall_seconds: u64,
}

/// Whether the process that started this worker, `parent`, is still its
/// parent; 0 is not checked. A supervisor killed before the worker asked
/// to be ended with it (`PR_SET_PDEATHSIG`) would leave it running.
#[cfg(unix)]
fn parent_lives(parent: u32) -> bool {
    parent == 0 || std::os::unix::process::parent_id() == parent
}

#[cfg(not(unix))]
fn parent_lives(_parent: u32) -> bool {
    true
}

/// Address space a worker has besides its heap: the stack of the
/// compiler thread (32 MiB in a release build, `sarfarc`), the main
/// thread's stack, the binary, and the room the system's allocator
/// reserves and does not use. The allocator's limit is the memory limit
/// less this. (An unoptimized build reserves 256 MiB for that stack when
/// it can have them; there the kernel's limit is met before the
/// allocator's.)
pub const HEAP_RESERVE: u64 = 64 << 20;

/// The least memory limit a worker is given: [`HEAP_RESERVE`] and as much
/// again for its heap, well above the least address space `sarfar` starts
/// in at all (`sarfarc::MIN_ADDRESS_SPACE`).
pub const MIN_MEMORY: u64 = 2 * HEAP_RESERVE;

/// Whether the kernel enforces the CPU time limit here; where it does
/// not, the wall clock of the process that started the worker stands in.
pub const KERNEL_CPU_LIMIT: bool = cfg!(all(
    target_pointer_width = "64",
    any(
        target_os = "linux",
        target_os = "android",
        target_os = "macos"
    )
));

/// Make this process a worker under `limits`. Called once, first thing,
/// before any text an agent wrote is read. An error means a limit could
/// not be set, and the worker must not go on.
pub fn enter_worker(limits: WorkerLimits, parent: u32) -> Result<(), String> {
    WORKER.store(true, Ordering::Relaxed);
    if limits.memory > 0 {
        let heap = limits.memory.saturating_sub(HEAP_RESERVE);
        HEAP_LIMIT.store(
            isize::try_from(heap).unwrap_or(isize::MAX),
            Ordering::Relaxed,
        );
        // From here on: what was allocated before (the arguments) is not
        // in the count, a few kilobytes.
        COUNTING.store(true, Ordering::Relaxed);
    }
    kernel_limits(limits)?;
    if !parent_lives(parent) {
        return Err("the process that started it has ended".to_string());
    }
    Ok(())
}

#[cfg(all(
    target_pointer_width = "64",
    any(target_os = "linux", target_os = "android", target_os = "macos")
))]
fn kernel_limits(limits: WorkerLimits) -> Result<(), String> {
    // No core file of a worker that is killed: it would hold the
    // program's values, secrets included.
    rlimit::lower(rlimit::CORE, 0, 0).map_err(|e| format!("RLIMIT_CORE: {e}"))?;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        // SIGKILL (9) when the thread that started this worker ends
        // (PR_SET_PDEATHSIG is 1), so a worker does not outlive it.
        // SAFETY: `prctl` with this option reads one integer argument.
        unsafe { prctl(1, 9 as std::ffi::c_ulong) };
        if limits.memory > 0 {
            rlimit::lower(rlimit::ADDRESS_SPACE, limits.memory, limits.memory)
                .map_err(|e| format!("RLIMIT_AS: {e}"))?;
        }
    }
    if limits.cpu_seconds > 0 {
        // SIGXCPU at the limit, SIGKILL a second later.
        rlimit::lower(
            rlimit::CPU,
            limits.cpu_seconds,
            limits.cpu_seconds.saturating_add(1),
        )
        .map_err(|e| format!("RLIMIT_CPU: {e}"))?;
    }
    wall_alarm(limits.wall_seconds);
    Ok(())
}

#[cfg(not(all(
    target_pointer_width = "64",
    any(target_os = "linux", target_os = "android", target_os = "macos")
)))]
fn kernel_limits(limits: WorkerLimits) -> Result<(), String> {
    wall_alarm(limits.wall_seconds);
    Ok(())
}

/// The kernel's own wall clock, two seconds behind the one of the process
/// that started the worker. A worker started before its work is there
/// calls it when the work comes; a second call sets the clock again.
#[cfg(unix)]
pub fn wall_alarm(wall_seconds: u64) {
    if wall_seconds > 0 {
        let seconds = wall_seconds.saturating_add(2);
        let seconds = std::ffi::c_uint::try_from(seconds).unwrap_or(std::ffi::c_uint::MAX);
        // SAFETY: `alarm` takes any number of seconds.
        unsafe { alarm(seconds) };
    }
}

#[cfg(not(unix))]
pub fn wall_alarm(_wall_seconds: u64) {}

/// How many times this process was asked to end since
/// [`count_stop_signals`].
static STOPS: AtomicUsize = AtomicUsize::new(0);

/// From here on `SIGINT` (Ctrl-C) and `SIGTERM` are counted
/// ([`stops_asked`]) and do not end this process, up to the third, which
/// ends it at once: a process that does not get round to ending itself can
/// still be stopped. Where the signals are not known, nothing changes.
pub fn count_stop_signals() {
    #[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
    {
        extern "C" fn count(signal: std::ffi::c_int) {
            // Only what a signal handler may do: an atomic, and `_exit`.
            if STOPS.fetch_add(1, Ordering::Relaxed) >= 2 {
                exit_now(128 + signal);
            }
        }
        const SIGINT: std::ffi::c_int = 2;
        const SIGTERM: std::ffi::c_int = 15;
        let handler = count as extern "C" fn(std::ffi::c_int) as usize;
        for number in [SIGINT, SIGTERM] {
            // SAFETY: `count` has the type of a handler, lives as long as
            // the process, and touches only an atomic before it returns or
            // calls `_exit`, both of which a handler may do.
            unsafe { signal(number, handler) };
        }
    }
}

/// How often this process was asked to end.
pub fn stops_asked() -> usize {
    STOPS.load(Ordering::Relaxed)
}

/// The calls of the kernel a sandbox is made of. What is allowed and why is
/// [`crate::sandbox`]'s; here are the numbers and layouts of the kernel's
/// interface (`linux/landlock.h`, `linux/seccomp.h`, `linux/filter.h`).
#[cfg(all(
    target_os = "linux",
    target_pointer_width = "64",
    target_endian = "little",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
pub mod walls {
    use std::ffi::{c_int, c_long, c_ulong};
    use std::fs::File;
    use std::io::Error;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::net::UnixStream;
    use std::path::Path;
    use std::time::Duration;

    extern "C" {
        fn syscall(number: c_long, ...) -> c_long;
        fn socket(family: c_int, kind: c_int, protocol: c_int) -> c_int;
        fn setsockopt(
            socket: c_int,
            level: c_int,
            option: c_int,
            value: *const TimeValue,
            size: u32,
        ) -> c_int;
        fn connect(socket: c_int, address: *const UnixAddress, size: u32) -> c_int;
        fn fcntl(file: c_int, command: c_int, ...) -> c_int;
    }

    // The same numbers on every architecture.
    const LANDLOCK_CREATE_RULESET: c_long = 444;
    const LANDLOCK_ADD_RULE: c_long = 445;
    const LANDLOCK_RESTRICT_SELF: c_long = 446;
    const SECCOMP: c_long = if cfg!(target_arch = "x86_64") {
        317
    } else {
        277
    };

    /// `struct landlock_ruleset_attr` as of ABI 6. An older kernel is told
    /// the size it knows.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Handled {
        /// The rights to files that are refused unless a rule gives them.
        pub files: u64,
        /// The same for TCP (ABI 4).
        pub net: u64,
        /// What is confined to the processes of the same sandbox (ABI 6).
        pub scoped: u64,
    }

    /// `struct landlock_path_beneath_attr`, which the kernel has packed.
    #[repr(C, packed)]
    struct PathRule {
        allowed: u64,
        parent: c_int,
    }

    /// `struct landlock_net_port_attr`.
    #[repr(C)]
    struct PortRule {
        allowed: u64,
        port: u64,
    }

    /// Landlock's ABI on this kernel; 0 without Landlock.
    pub fn landlock_abi() -> u32 {
        // SAFETY: with no attributes, size 0, and flag 1
        // (LANDLOCK_CREATE_RULESET_VERSION) the call only returns a number.
        let abi = unsafe {
            syscall(
                LANDLOCK_CREATE_RULESET,
                std::ptr::null::<Handled>(),
                0usize,
                1 as c_ulong,
            )
        };
        u32::try_from(abi).unwrap_or(0)
    }

    /// Rules that are being written.
    pub struct Rules(OwnedFd);

    fn done(answer: c_long) -> Result<c_long, Error> {
        if answer < 0 {
            Err(Error::last_os_error())
        } else {
            Ok(answer)
        }
    }

    impl Rules {
        pub fn new(handled: Handled, abi: u32) -> Result<Rules, Error> {
            let size = match abi {
                0..=3 => 8usize,
                4..=5 => 16,
                _ => 24,
            };
            // SAFETY: `handled` is valid for reads of `size` bytes, at most
            // its own size. The descriptor returned is new and nobody else's.
            unsafe {
                let made = done(syscall(
                    LANDLOCK_CREATE_RULESET,
                    &handled as *const Handled,
                    size,
                    0 as c_ulong,
                ))?;
                Ok(Rules(OwnedFd::from_raw_fd(made as c_int)))
            }
        }

        /// Give `allowed` for the file `at`, or everything under it.
        pub fn path(&self, at: &File, allowed: u64) -> Result<(), Error> {
            let rule = PathRule {
                allowed,
                parent: at.as_raw_fd(),
            };
            // SAFETY: `rule` is what rule type 1 (LANDLOCK_RULE_PATH_BENEATH)
            // reads, and both descriptors are open.
            done(unsafe {
                syscall(
                    LANDLOCK_ADD_RULE,
                    self.0.as_raw_fd() as c_long,
                    1 as c_long,
                    &rule as *const PathRule,
                    0 as c_ulong,
                )
            })
            .map(|_| ())
        }

        /// Give `allowed` for the TCP port `port`.
        pub fn port(&self, port: u16, allowed: u64) -> Result<(), Error> {
            let rule = PortRule {
                allowed,
                port: port.into(),
            };
            // SAFETY: `rule` is what rule type 2 (LANDLOCK_RULE_NET_PORT)
            // reads, and the descriptor is open.
            done(unsafe {
                syscall(
                    LANDLOCK_ADD_RULE,
                    self.0.as_raw_fd() as c_long,
                    2 as c_long,
                    &rule as *const PortRule,
                    0 as c_ulong,
                )
            })
            .map(|_| ())
        }

        /// Hold the calling thread, and every thread and process it starts,
        /// to these rules, for good.
        pub fn hold_this_thread(&self) -> Result<(), Error> {
            no_new_privileges()?;
            // SAFETY: the descriptor is a ruleset's, and flags are 0.
            done(unsafe {
                syscall(
                    LANDLOCK_RESTRICT_SELF,
                    self.0.as_raw_fd() as c_long,
                    0 as c_ulong,
                )
            })
            .map(|_| ())
        }
    }

    /// `PR_SET_NO_NEW_PRIVS`: no program the thread starts has more rights
    /// than it. Landlock and seccomp ask for it.
    fn no_new_privileges() -> Result<(), Error> {
        let (one, zero) = (1 as c_ulong, 0 as c_ulong);
        // SAFETY: option 38 reads these four numbers.
        done(unsafe { super::prctl(38, one, zero, zero, zero) }.into()).map(|_| ())
    }

    /// `struct sock_filter`: one instruction of a filter.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Instruction {
        pub code: u16,
        pub yes: u8,
        pub no: u8,
        pub k: u32,
    }

    /// `struct sock_fprog`.
    #[repr(C)]
    struct Program {
        len: u16,
        filter: *const Instruction,
    }

    /// Whether this process may filter its system calls: a container can
    /// refuse it, and an old kernel does not have it.
    pub fn seccomp_available() -> bool {
        const RET_KILL_PROCESS: u32 = 0x8000_0000;
        // SAFETY: operation 2 (SECCOMP_GET_ACTION_AVAIL) reads one `u32`.
        unsafe { syscall(SECCOMP, 2 as c_ulong, 0 as c_ulong, &RET_KILL_PROCESS) == 0 }
    }

    /// Hold the calling thread to `filter`, or with `every_thread` all of
    /// the process, for good.
    pub fn filter_calls(filter: &[Instruction], every_thread: bool) -> Result<(), Error> {
        no_new_privileges()?;
        let program = Program {
            len: u16::try_from(filter.len()).map_err(|_| Error::other("the filter is too long"))?,
            filter: filter.as_ptr(),
        };
        // SAFETY: operation 1 (SECCOMP_SET_MODE_FILTER) reads `program` and
        // the instructions it points to, which outlive the call. Flag 1 is
        // SECCOMP_FILTER_FLAG_TSYNC.
        let answer = done(unsafe {
            syscall(
                SECCOMP,
                1 as c_ulong,
                c_ulong::from(every_thread),
                &program as *const Program,
            )
        })?;
        // The number of a thread that has a filter of its own.
        if answer != 0 {
            return Err(Error::other("a thread could not be held to the filter"));
        }
        Ok(())
    }

    /// The descriptors that are open, but for standard input, output, and
    /// error. None where `/proc` is not there.
    pub fn open_files() -> Vec<c_int> {
        let Ok(list) = std::fs::read_dir("/proc/self/fd") else {
            return Vec::new();
        };
        let numbers: Vec<c_int> = list
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .collect();
        // The one of the list itself is closed again.
        const F_GETFD: c_int = 1;
        numbers
            .into_iter()
            .filter(|&file| file > 2)
            // SAFETY: the command only asks, and may be asked of any number.
            .filter(|&file| unsafe { fcntl(file, F_GETFD) } >= 0)
            .collect()
    }

    /// Close `files`: what [`open_files`] gave before this process had opened
    /// any of its own.
    pub fn close_files(files: &[c_int]) {
        for &file in files {
            // SAFETY: nothing in this process holds it, since it was open
            // before anything here ran, and a number that is in use is not
            // given out again.
            drop(unsafe { OwnedFd::from_raw_fd(file) });
        }
    }

    /// `struct sockaddr_un`.
    #[repr(C)]
    struct UnixAddress {
        family: u16,
        path: [u8; 108],
    }

    /// `struct timeval` of a 64-bit system.
    #[repr(C)]
    struct TimeValue {
        seconds: i64,
        microseconds: i64,
    }

    /// Connect to the Unix socket `path`, and wait at most `time` for a
    /// server that takes nobody: the standard library waits for ever, and
    /// inside the sandbox no thread can be started to do that.
    pub fn connect_unix(path: &Path, time: Duration) -> Result<UnixStream, Error> {
        const AF_UNIX: u16 = 1;
        const STREAM_CLOEXEC: c_int = 0o2_000_001;
        const SOL_SOCKET: c_int = 1;
        const SO_SNDTIMEO: c_int = 21;
        let bytes = path.as_os_str().as_encoded_bytes();
        let mut to = UnixAddress {
            family: AF_UNIX,
            path: [0; 108],
        };
        // The kernel wants a zero byte after it.
        if bytes.len() >= to.path.len() || bytes.contains(&0) {
            return Err(Error::new(
                std::io::ErrorKind::InvalidInput,
                "the path of the socket is longer than 107 bytes",
            ));
        }
        to.path[..bytes.len()].copy_from_slice(bytes);
        let wait = TimeValue {
            seconds: i64::try_from(time.as_secs()).unwrap_or(i64::MAX),
            // Zero would be no end at all.
            microseconds: i64::from(time.subsec_micros()).max(1),
        };
        // SAFETY: `socket` takes numbers, and what it returns is new and
        // nobody else's. The other two read a `TimeValue` and a
        // `UnixAddress`, each with its own size, that outlive the call.
        unsafe {
            let made = socket(AF_UNIX.into(), STREAM_CLOEXEC, 0);
            done(made.into())?;
            let made = OwnedFd::from_raw_fd(made);
            let size = std::mem::size_of::<TimeValue>() as u32;
            done(setsockopt(made.as_raw_fd(), SOL_SOCKET, SO_SNDTIMEO, &wait, size).into())?;
            let size = std::mem::size_of::<UnixAddress>() as u32;
            match done(connect(made.as_raw_fd(), &to, size).into()) {
                Ok(_) => Ok(UnixStream::from(made)),
                // EAGAIN: the time is over.
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    Err(std::io::ErrorKind::TimedOut.into())
                }
                Err(err) => Err(err),
            }
        }
    }

    /// The number of the calling thread.
    pub fn thread_id() -> u32 {
        const GETTID: c_long = if cfg!(target_arch = "x86_64") {
            186
        } else {
            178
        };
        // SAFETY: the call takes nothing and cannot fail.
        unsafe { syscall(GETTID) as u32 }
    }

    /// Any call of the kernel, for the tests of the walls.
    #[cfg(test)]
    pub fn attempt(number: u32, arguments: [u64; 6]) -> Result<i64, i32> {
        let [a, b, c, d, e, f] = arguments;
        // SAFETY: the tests pass only numbers, and pointers that are null or
        // to memory they hold.
        let answer = unsafe { syscall(number as c_long, a, b, c, d, e, f) };
        done(answer).map_err(|err| err.raw_os_error().unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_allocator_counts_what_a_thread_allocates_and_frees() {
        // Counting is for the whole test process once it is on; blocks
        // this large are reported at once, and nothing another test
        // holds for long comes near them.
        const BLOCK: usize = 64 << 20;
        COUNTING.store(true, Ordering::Relaxed);
        let before = LIVE.load(Ordering::Relaxed);
        let mut block = vec![1u8; BLOCK];
        let held = LIVE.load(Ordering::Relaxed);
        assert!(held - before > bytes(BLOCK / 2), "{before} then {held}");
        block.truncate(1);
        block.shrink_to_fit();
        let shrunk = LIVE.load(Ordering::Relaxed);
        assert!(held - shrunk > bytes(BLOCK / 2), "{held} then {shrunk}");
        block.reserve_exact(BLOCK);
        let grown = LIVE.load(Ordering::Relaxed);
        assert!(grown - shrunk > bytes(BLOCK / 2), "{shrunk} then {grown}");
        drop(block);
        let freed = LIVE.load(Ordering::Relaxed);
        assert!(grown - freed > bytes(BLOCK / 2), "{grown} then {freed}");
    }

    #[test]
    fn the_exit_codes_are_none_a_command_gives() {
        // 0 to 6 are the commands' and the supervisor's
        // (docs/diagnostics.md); 101 is a Rust panic; 126 and above are a
        // shell's.
        for code in [MEMORY_EXIT, SETUP_EXIT] {
            assert!(!crate::hard::is_command_exit(code));
            assert!(code > crate::hard::STOPPED_EXIT && code != 101 && code < 126);
        }
    }
}
