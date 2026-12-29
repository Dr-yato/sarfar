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
            assert!(!crate::hard::COMMAND_EXITS.contains(&code));
            assert!(code > crate::hard::STOPPED_EXIT && code != 101 && code < 126);
        }
    }
}
