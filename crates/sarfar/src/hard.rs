//! Hard limits and the worker process.
//!
//! The interpreter's own limits (`--max-steps`, `--max-memory`,
//! `--max-output`) are a counted model: deterministic, and only as good as
//! the model. This module is the second layer (`docs/security.md`, "Two
//! layers of limits"): the work of a command on text an agent wrote is done
//! by a worker, a second `sarfar` process, and the process that started it
//! (the supervisor: `sarfar run --strict`, the `sarfar mcp` server, the
//! language server) does only bounded work itself:
//!
//! - it starts the worker with its limits as arguments, and the worker
//!   lowers its own limits before it reads anything ([`crate::os`]);
//! - it passes on, or keeps, at most a fixed number of bytes of what the
//!   worker writes, and stops the worker past that;
//! - it stops the worker when the wall clock passes its limit;
//! - it turns every end of the worker into an exit code or one
//!   diagnostic: `SFR-E0112` for a hard limit, `SFR-E0113` for any other
//!   abnormal end. It never dies with the worker and never waits for it
//!   without a deadline when a wall-clock limit is set.
//!
//! The worker is a resource boundary and a crash boundary, and, where the
//! kernel has what it takes, [`crate::sandbox`] is put up in it before the
//! program runs.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use sarfarc::audit::{AuditHardLimits, AuditRecord};
use sarfarc::chain::{hash_of, AuditKey, Chain, ChainedRecord};
use sarfarc::diagnostics::ErrorId;
use sarfarc::{Diagnostic, Span};

use crate::os::{self, WorkerLimits};

/// Whether a command gives this exit code by itself, so that a supervisor
/// passes it on as it is: 0 to 5, and 7 and 8 of a run that stopped for a
/// person's approval (v0.87).
pub fn is_command_exit(code: i32) -> bool {
    matches!(code, 0..=5 | 7 | 8)
}

/// The exit code of a command whose worker was stopped by a hard limit
/// or ended abnormally (`SFR-E0112`, `SFR-E0113`). The same number as
/// `sarfarc::report_exit_code` gives a report with one of the two.
pub const STOPPED_EXIT: i32 = 6;

/// The first argument of a worker. Not a command: only `sarfar` itself
/// starts one, and it is read in this place only, so no later argument,
/// a file name or a program argument, can be taken for it.
pub const WORKER_ARG: &str = "__worker";
/// The worker of one request line of `sarfar mcp`: the line on standard
/// input, its reply on standard output.
pub const REQUEST_JOB: &str = "__request";
/// The worker of one call of `sarfar serve`: the program, then the call, on
/// standard input, its answer on standard output.
pub const SERVE_JOB: &str = "__serve-call";
/// The worker that checks the program `sarfar serve` is to serve.
pub const SERVE_LOAD_JOB: &str = "__serve-load";
/// The worker of one check of the language server.
pub const LSP_JOB: &str = "__lsp-check";

/// Hard memory of a strict run: this, [`MEMORY_FACTOR`] times its
/// `--max-memory`, and [`SOURCE_FACTOR`] times its `--max-source`. This
/// part is what a worker has before any program: its stacks, its own
/// code, and room for the allocator.
pub const MEMORY_BASE: u64 = 256 << 20;
/// What the checker may take for each byte of source: the program is
/// held as parsed, rewritten, and lowered, with a type for every
/// expression. Measured at up to 2,550 bytes for a byte of source of the
/// costliest shape found (blocks nested 900 deep; most shapes take 100 to
/// 700); this is that with headroom, so that the 1 MiB of source a strict
/// check takes by default can always be checked within the hard memory a
/// strict check has by default.
pub const SOURCE_FACTOR: u64 = 3072;
/// What a worker may really take for each byte the interpreter counts.
/// The counted model was measured at up to 1.8 times for ordinary values
/// (`docs/security.md`); this is that with headroom.
pub const MEMORY_FACTOR: u64 = 4;
/// The least `--hard-memory`: below it a worker cannot start its compiler
/// thread.
pub const MIN_MEMORY: u64 = os::MIN_MEMORY;
/// Hard CPU seconds of a strict command: this, for loading and checking
/// (the slowest check of 1 MiB of strict source measured took 25 s), and
/// one second for each [`STEPS_PER_SECOND`] steps of its step limit.
pub const SECONDS_BASE: u64 = 60;
/// The slowest documented step is about 1 µs (`docs/security.md`).
pub const STEPS_PER_SECOND: u64 = 1_000_000;
/// `sarfar test` limits each test's steps, not their sum: the whole
/// command gets the CPU time of this many tests that use all their steps.
pub const TEST_RUNS: u64 = 10;
/// The wall-clock limit when only CPU seconds are known: twice as long.
pub const WALL_FACTOR: u64 = 2;
/// Hard output of a strict command: this many times its `--max-output`
/// (a JSON report writes a control character as six bytes, and holds the
/// output once), and [`OUTPUT_BASE`] for the diagnostics.
pub const OUTPUT_FACTOR: u64 = 8;
pub const OUTPUT_BASE: u64 = 1 << 20;

/// The hard limits of one worker. `None`: not limited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Hard {
    /// Bytes of memory (`--hard-memory`).
    pub memory: Option<u64>,
    /// Seconds of CPU time (`--hard-seconds`).
    pub seconds: Option<u64>,
    /// Seconds of elapsed time (`--hard-wall-seconds`).
    pub wall: Option<u64>,
    /// Bytes of standard output, and as many of standard error, that the
    /// supervisor passes on (`--hard-output`).
    pub output: Option<u64>,
}

/// The counted limits a strict command's hard limits are derived from.
#[derive(Debug, Clone, Copy)]
pub struct Counted {
    /// Steps of the run, or of each test; `None` for a command that runs
    /// nothing (`check`, `fmt`, `audit summarize`).
    pub steps: Option<u64>,
    /// Whether `steps` is for each test of `sarfar test`.
    pub each_test: bool,
    pub memory: u64,
    pub output: u64,
    /// The most bytes of source the command takes (`--max-source`).
    pub source: u64,
}

/// The hard memory of a worker that may count `max_memory` bytes of
/// values and takes `max_source` bytes of source: [`MEMORY_BASE`], and
/// [`MEMORY_FACTOR`] times the one and [`SOURCE_FACTOR`] times the other.
pub fn default_memory(max_memory: u64, max_source: u64) -> u64 {
    MEMORY_BASE
        .saturating_add(max_memory.saturating_mul(MEMORY_FACTOR))
        .saturating_add(max_source.saturating_mul(SOURCE_FACTOR))
}

/// `bytes` when it is a hard memory limit a worker can start under; else
/// the usage error for `--hard-memory VALUE`.
pub fn at_least_min_memory(bytes: u64, value: &str) -> Result<u64, String> {
    if bytes < MIN_MEMORY {
        return Err(format!(
            "`--hard-memory` must be at least {}M ({MIN_MEMORY} bytes), found `{value}`: a worker needs that much address space for its stacks and its own code before it reads the program",
            MIN_MEMORY >> 20
        ));
    }
    Ok(bytes)
}

impl Hard {
    /// Whether a worker is needed at all.
    pub fn any(&self) -> bool {
        self.memory.is_some()
            || self.seconds.is_some()
            || self.wall.is_some()
            || self.output.is_some()
    }

    /// `given` (the `--hard-*` flags), completed. With `strict` every
    /// limit not given is derived from the counted ones; without, a limit
    /// not given stays off. Either way the wall clock defaults to
    /// [`WALL_FACTOR`] times the CPU seconds.
    pub fn resolve(given: Hard, strict: Option<Counted>) -> Hard {
        let mut hard = given;
        if let Some(counted) = strict {
            hard.memory = hard
                .memory
                .or(Some(default_memory(counted.memory, counted.source)));
            hard.seconds = hard.seconds.or_else(|| {
                let runs = if counted.each_test { TEST_RUNS } else { 1 };
                let stepping = counted
                    .steps
                    .map_or(0, |steps| steps.div_ceil(STEPS_PER_SECOND))
                    .saturating_mul(runs);
                Some(SECONDS_BASE.saturating_add(stepping))
            });
            hard.output = hard.output.or(Some(
                OUTPUT_BASE.saturating_add(counted.output.saturating_mul(OUTPUT_FACTOR)),
            ));
        }
        hard.wall = hard
            .wall
            .or(hard.seconds.map(|s| s.saturating_mul(WALL_FACTOR)));
        hard
    }

    /// These limits as a strict check's review lists them; `None` unless
    /// every one is set, as under `--strict`.
    pub fn review(&self) -> Option<sarfarc::review::HardReviewLimits> {
        Some(sarfarc::review::HardReviewLimits {
            hard_memory: self.memory?,
            hard_seconds: self.seconds?,
            hard_wall_seconds: self.wall?,
            hard_output: self.output?,
        })
    }

    /// These limits as the header of an audit log records them; `None`
    /// when there is none, and so no worker.
    pub fn audit(&self) -> Option<AuditHardLimits> {
        self.any().then_some(AuditHardLimits {
            hard_memory: self.memory,
            hard_seconds: self.seconds,
            hard_wall_seconds: self.wall,
            hard_output: self.output,
        })
    }

    /// What the worker lowers itself to.
    pub fn worker_limits(&self) -> WorkerLimits {
        WorkerLimits {
            memory: self.memory.unwrap_or(0),
            cpu_seconds: self.seconds.unwrap_or(0),
            wall_seconds: self.wall.unwrap_or(0),
        }
    }
}

/// The limits this process lowered itself to, when it is a worker.
static WORKER: OnceLock<WorkerLimits> = OnceLock::new();

/// The limits of this process if it is a worker.
pub fn worker() -> Option<WorkerLimits> {
    WORKER.get().copied()
}

/// `sarfar __worker MEMORY CPU WALL PARENT rest...`: lower this process's
/// limits to the first three numbers (0 for none), make sure the process
/// `PARENT` that started it is still there, then hand back `rest`, the command
/// to do. An error is a usage error: the arguments are not a worker's.
pub fn enter_worker(args: &[String]) -> Result<&[String], String> {
    let internal = || {
        format!("`{WORKER_ARG}` is internal: `sarfar` starts its own workers (docs/security.md)")
    };
    if args.len() < 5 {
        return Err(internal());
    }
    let number = |text: &String| text.parse::<u64>().map_err(|_| internal());
    let limits = WorkerLimits {
        memory: number(&args[0])?,
        cpu_seconds: number(&args[1])?,
        wall_seconds: number(&args[2])?,
    };
    let parent = args[3].parse::<u32>().map_err(|_| internal())?;
    if let Err(problem) = os::enter_worker(limits, parent) {
        // Never work without the limits that were asked for.
        eprintln!("error: the worker process could not set its limits: {problem}");
        std::process::exit(os::SETUP_EXIT);
    }
    let _ = WORKER.set(limits);
    crate::sandbox::begin();
    Ok(&args[4..])
}

/// What a command does about its hard limits.
pub enum Role {
    /// No hard limit: do the work here, as before.
    Direct,
    /// This process is the worker, with exactly these limits: do the work.
    Worker,
    /// Start a worker with these limits and watch it.
    Supervise(Hard),
}

/// The role of this process for a command whose hard limits are `hard`.
/// A worker whose limits are not the ones the command's own arguments
/// give is refused: the worker argument cannot be used to run a strict
/// command under weaker limits than its flags say.
///
/// A command that asks for a sandbox (`sandboxed`) has a worker too, also
/// without a limit: what the sandbox takes from a process is gone for good.
pub fn role(hard: &Hard, sandboxed: bool) -> Result<Role, String> {
    match worker() {
        Some(applied) if applied == hard.worker_limits() => Ok(Role::Worker),
        Some(_) => Err(format!(
            "`{WORKER_ARG}` is internal: its limits are not those of the command it was given (docs/security.md)"
        )),
        None if hard.any() || sandboxed => Ok(Role::Supervise(*hard)),
        None => Ok(Role::Direct),
    }
}

/// Which of the worker's two output streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    Stdout,
    Stderr,
}

/// How a worker ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    /// It exited by itself with this code.
    Exited(i32),
    /// It passed its memory limit.
    Memory,
    /// The kernel stopped it at its CPU time limit.
    CpuTime,
    /// It was stopped at its wall-clock limit.
    WallClock,
    /// It wrote more than this many bytes to a stream, the most the
    /// supervisor passes on, and was stopped.
    Output(Stream, u64),
    /// A signal ended it that no limit of ours sends.
    Signal(i32),
    /// The supervisor could not write what the worker wrote (a closed
    /// pipe), and stopped it.
    BrokenPipe,
    /// The supervisor could not write what the worker wrote for another
    /// reason (a full disk), and stopped it.
    WriteFailed(String),
    /// It could not be started: nothing ran.
    NotStarted(String),
    /// The process that started it is ending, and stopped it.
    Cancelled,
    /// It was started, and then the supervisor could not watch it or
    /// learn how it ended: it may have done some or all of its work.
    Lost(String),
}

/// Where the worker's standard input comes from.
pub enum Input {
    /// This process's own.
    Inherit,
    /// These pieces, one after the other, then the end: written to a
    /// pipe, never put on the worker's command line or into its
    /// environment, which other processes of the machine can read. Shared,
    /// so that a request of many megabytes is held once.
    Bytes(Vec<std::sync::Arc<Vec<u8>>>),
}

impl Input {
    /// One piece.
    pub fn bytes(bytes: Vec<u8>) -> Input {
        Input::Bytes(vec![std::sync::Arc::new(bytes)])
    }
}

/// What is done with the worker's standard output.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Relay {
    /// Written to this process's standard output as it comes.
    Stream,
    /// Kept, and handed back when the worker has ended.
    Keep,
}

/// One worker to run.
pub struct Job {
    /// What follows the worker's limits on its command line.
    pub args: Vec<String>,
    pub hard: Hard,
    pub input: Input,
    pub stdout: Relay,
    /// The most bytes of standard output passed on or kept; `None` for
    /// no cap.
    pub stdout_cap: Option<u64>,
    /// The same for standard error, which is always kept, so it always
    /// has a cap: [`STDERR_KEPT`] when this is `None`.
    pub stderr_cap: Option<u64>,
    /// Whether standard error past its cap stops the worker, as standard
    /// output past its cap always does (a command, whose standard error
    /// is passed on), or is dropped (a server's worker, whose standard
    /// error is only a line for the server's log).
    pub stderr_stops: bool,
}

/// What a worker left behind.
pub struct Ended {
    pub end: End,
    /// Standard output, when it was kept, up to its cap.
    pub stdout: Vec<u8>,
    /// Standard error, up to its cap.
    pub stderr: Vec<u8>,
    /// Whether the worker had ended by itself before the supervisor had a
    /// reason to stop it.
    pub finished: bool,
}

enum Event {
    /// A stream reached its end; with what was kept of it.
    Done(Stream, Vec<u8>),
    /// A stream passed its cap, of this many bytes.
    Over(Stream, u64),
    /// This process's standard output could not be written: the end that
    /// makes.
    Broken(End),
}

/// The most of a worker's standard error the supervisor keeps when no
/// hard output limit is set: 16 MiB. Standard error is the tool's own
/// (diagnostics and notes; a program cannot write to it) and is written
/// on after standard output has ended, so it is held in memory.
pub const STDERR_KEPT: u64 = 16 << 20;

/// How long the supervisor waits for a stopped worker's pipes to close
/// before it goes on without them.
const AFTER_KILL: Duration = Duration::from_secs(5);

/// A worker that was started, and may still wait for its work.
pub struct Worker {
    child: Child,
    /// Pieces of its standard input, written by a thread of their own: a
    /// worker that does not read cannot block the supervisor. The input
    /// ends when this is dropped. `None` when it inherited its input.
    feed: Option<mpsc::Sender<std::sync::Arc<Vec<u8>>>>,
    /// When its elapsed time began.
    began: Instant,
}

/// How to watch a worker ([`Worker::watch`]): the fields of a [`Job`]
/// that are not about its start.
pub struct Watch {
    pub hard: Hard,
    pub stdout: Relay,
    pub stdout_cap: Option<u64>,
    pub stderr_cap: Option<u64>,
    pub stderr_stops: bool,
    /// Set when this process is ending: the worker is then stopped.
    pub cancel: Option<&'static AtomicBool>,
}

/// How soon a worker is stopped after its `cancel` was set.
const CANCEL_EVERY: Duration = Duration::from_millis(50);

/// Start a worker for the job `args` under `limits`. Its input is this
/// process's own, or with `fed` what [`Worker::give`] gives it. With
/// `apart` it is put into a process group of its own (Unix), so that a
/// Ctrl-C meant for this process does not end it. The error says why
/// nothing was started.
pub fn start(
    args: &[String],
    limits: WorkerLimits,
    fed: bool,
    apart: bool,
) -> Result<Worker, String> {
    os::await_children();
    let exe = std::env::current_exe()
        .map_err(|err| format!("the path of the `sarfar` binary is not known ({err})"))?;
    let mut command = Command::new(exe);
    command
        .arg(WORKER_ARG)
        .arg(limits.memory.to_string())
        .arg(limits.cpu_seconds.to_string())
        .arg(limits.wall_seconds.to_string())
        .arg(std::process::id().to_string())
        .args(args)
        .stdin(if fed {
            Stdio::piped()
        } else {
            Stdio::inherit()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    if apart {
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
    }
    #[cfg(not(unix))]
    let _ = apart;
    let began = Instant::now();
    let mut child = {
        // One at a time: `spawn` makes the pipes and then the process, and
        // where a pipe cannot be made closed-on-exec in one step (macOS), a
        // worker started in between by another thread would hold an end of
        // it open, so its reader would wait for that worker's end too.
        static STARTING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = STARTING.lock().unwrap_or_else(|broken| broken.into_inner());
        command.spawn().map_err(|err| err.to_string())?
    };
    let mut feed = None;
    if let Some(mut stdin) = child.stdin.take() {
        let (send, pieces) = mpsc::channel::<std::sync::Arc<Vec<u8>>>();
        let fed = supervisor_thread(Box::new(move || {
            for piece in pieces {
                // A worker that ended early closes the pipe: nothing to do.
                if stdin
                    .write_all(&piece)
                    .and_then(|()| stdin.flush())
                    .is_err()
                {
                    break;
                }
            }
        }));
        if let Err(problem) = fed {
            let _ = child.kill();
            let _ = child.wait();
            return Err(problem);
        }
        feed = Some(send);
    }
    Ok(Worker { child, feed, began })
}

/// Start a thread that helps to watch a worker. A thread the system
/// refuses is an error to report, never a panic of the supervisor.
fn supervisor_thread(work: Box<dyn FnOnce() + Send>) -> Result<(), String> {
    std::thread::Builder::new()
        .name("sarfar-supervisor".into())
        .spawn(work)
        .map(|_| ())
        .map_err(|err| format!("a thread to watch it could not be started: {err}"))
}

/// Run one worker to its end. Returns when the worker has ended and been
/// reaped: at the latest shortly after its wall-clock limit, when it has
/// one.
pub fn run(job: Job) -> Ended {
    let fed = matches!(job.input, Input::Bytes(_));
    let worker = match start(&job.args, job.hard.worker_limits(), fed, false) {
        Ok(worker) => worker,
        Err(problem) => return Ended::with(End::NotStarted(problem)),
    };
    if let Input::Bytes(pieces) = job.input {
        for piece in pieces {
            worker.give(piece);
        }
    }
    worker.watch(Watch {
        hard: job.hard,
        stdout: job.stdout,
        stdout_cap: job.stdout_cap,
        stderr_cap: job.stderr_cap,
        stderr_stops: job.stderr_stops,
        cancel: None,
    })
}

impl Ended {
    /// A worker that left nothing behind but how it ended.
    fn with(end: End) -> Ended {
        Ended {
            end,
            stdout: Vec::new(),
            stderr: Vec::new(),
            finished: false,
        }
    }
}

impl Worker {
    /// Write `piece` to the worker's standard input, after what it was
    /// given before.
    pub fn give(&self, piece: std::sync::Arc<Vec<u8>>) {
        if let Some(feed) = &self.feed {
            let _ = feed.send(piece);
        }
    }

    /// Whether the worker is still there; one that is not is reaped.
    pub fn lives(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Its work comes now: its elapsed time begins.
    pub fn begin(&mut self) {
        self.began = Instant::now();
    }

    /// End a worker whose work never came.
    pub fn dismiss(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// Give the worker no more input, and watch it to its end, as [`run`]
    /// does.
    pub fn watch(self, job: Watch) -> Ended {
        let Worker {
            mut child,
            feed,
            began,
        } = self;
        drop(feed);
        watch(&mut child, began, job)
    }
}

/// [`Worker::watch`].
fn watch(child: &mut Child, started: Instant, job: Watch) -> Ended {
    // A thread the system refuses: the worker is stopped and reaped first.
    let mut threads = Ok(());
    let mut thread = |work: Box<dyn FnOnce() + Send>| {
        if threads.is_ok() {
            threads = supervisor_thread(work);
        }
    };
    let (events, inbox) = mpsc::channel();
    let mut readers = 0;
    if let Some(stdout) = child.stdout.take() {
        let (events, relay, cap) = (events.clone(), job.stdout, job.stdout_cap);
        thread(Box::new(move || {
            read_stream(stdout, Stream::Stdout, relay, cap, true, &events)
        }));
        readers += 1;
    }
    if let Some(stderr) = child.stderr.take() {
        let (events, cap) = (events.clone(), Some(job.stderr_cap.unwrap_or(STDERR_KEPT)));
        let stops = job.stderr_stops;
        thread(Box::new(move || {
            read_stream(stderr, Stream::Stderr, Relay::Keep, cap, stops, &events)
        }));
        readers += 1;
    }
    drop(events);
    if let Err(problem) = threads {
        let _ = child.kill();
        let _ = child.wait();
        return Ended::with(End::Lost(problem));
    }
    // Where the kernel does not count the worker's CPU time, the
    // supervisor's clock stands in: a worker cannot use more CPU seconds
    // than have passed, so stopping it after as many seconds of elapsed
    // time keeps the limit (and is stricter than it).
    let by_clock = job.hard.seconds.filter(|_| !os::KERNEL_CPU_LIMIT);
    let seconds = match (job.hard.wall, by_clock) {
        (Some(wall), Some(cpu)) => Some(wall.min(cpu)),
        (wall, cpu) => wall.or(cpu),
    };
    let timed_out = if by_clock.is_some() && seconds == by_clock {
        End::CpuTime
    } else {
        End::WallClock
    };
    // A limit of more seconds than the clock can count to is no deadline.
    let mut deadline =
        seconds.and_then(|seconds| started.checked_add(Duration::from_secs(seconds)));
    let mut stopped: Option<End> = None;
    let mut kept = [Vec::new(), Vec::new()];
    let mut give_up: Option<Instant> = None;
    let mut finished = false;
    while readers > 0 {
        // After the worker was stopped its pipes close at once; should
        // one not, the supervisor still goes on.
        let until = give_up.or(deadline);
        // Looked at now and then: the worker is stopped soon after this
        // process was asked to end.
        let cancelled = job
            .cancel
            .is_some_and(|cancel| cancel.load(Ordering::Relaxed));
        let event = match (until, job.cancel) {
            _ if cancelled && stopped.is_none() => Ok(Event::Broken(End::Cancelled)),
            (None, None) => inbox
                .recv()
                .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
            (Some(until), None) => {
                inbox.recv_timeout(until.saturating_duration_since(Instant::now()))
            }
            (until, Some(_)) => {
                let left = until.map(|until| until.saturating_duration_since(Instant::now()));
                let wait = left.map_or(CANCEL_EVERY, |left| left.min(CANCEL_EVERY));
                match inbox.recv_timeout(wait) {
                    // Only a look, not the deadline.
                    Err(mpsc::RecvTimeoutError::Timeout) if left != Some(wait) => continue,
                    event => event,
                }
            }
        };
        let stop = match event {
            Ok(Event::Done(stream, bytes)) => {
                kept[stream as usize] = bytes;
                readers -= 1;
                None
            }
            Ok(Event::Over(stream, cap)) => Some(End::Output(stream, cap)),
            Ok(Event::Broken(end)) => Some(end),
            Err(mpsc::RecvTimeoutError::Timeout) if give_up.is_some() => break,
            // The worker ended in time and only its output is still being
            // passed on, to a reader that is slow: like any command, this
            // one waits for its reader.
            Err(mpsc::RecvTimeoutError::Timeout) if matches!(child.try_wait(), Ok(Some(_))) => {
                deadline = None;
                None
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Some(timed_out.clone()),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        if let Some(end) = stop {
            if stopped.is_none() {
                finished = matches!(child.try_wait(), Ok(Some(_)));
                let _ = child.kill();
                stopped = Some(end);
                give_up = Some(Instant::now() + AFTER_KILL);
            }
        }
    }
    let status = wait(child, deadline, &timed_out, &mut stopped);
    let [stdout, stderr] = kept;
    let end = match (stopped, status) {
        (Some(end), _) => end,
        (None, Ok(status)) => end_of(status),
        (None, Err(problem)) => End::Lost(problem),
    };
    Ended {
        end,
        stdout,
        stderr,
        finished,
    }
}

/// Wait for the worker to end, stopping it at `deadline` if it closed its
/// pipes and went on.
fn wait(
    child: &mut Child,
    deadline: Option<Instant>,
    timed_out: &End,
    stopped: &mut Option<End>,
) -> Result<std::process::ExitStatus, String> {
    if stopped.is_none() {
        if let Some(deadline) = deadline {
            loop {
                match child.try_wait() {
                    Ok(Some(status)) => return Ok(status),
                    Ok(None) if Instant::now() >= deadline => {
                        let _ = child.kill();
                        *stopped = Some(timed_out.clone());
                        break;
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(2)),
                    Err(err) => return Err(err.to_string()),
                }
            }
        }
    }
    child.wait().map_err(|err| err.to_string())
}

/// Read one of the worker's streams to its end. Up to `cap` bytes are
/// written on (`Relay::Stream`, standard output only) or kept; past the
/// cap the supervisor is told once (when `stops`), and the rest is read
/// and dropped so that the worker is never left blocked on a full pipe.
fn read_stream(
    mut from: impl Read,
    stream: Stream,
    relay: Relay,
    cap: Option<u64>,
    stops: bool,
    events: &mpsc::Sender<Event>,
) {
    let mut kept = Vec::new();
    let mut taken: u64 = 0;
    let mut open = true;
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let read = match from.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => read,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        if !open {
            continue;
        }
        let room = cap.map_or(read as u64, |cap| cap - taken).min(read as u64) as usize;
        taken += room as u64;
        let part = &chunk[..room];
        match relay {
            Relay::Keep => kept.extend_from_slice(part),
            Relay::Stream => {
                let mut out = std::io::stdout().lock();
                if let Err(err) = out.write_all(part).and_then(|()| out.flush()) {
                    open = false;
                    let _ = events.send(Event::Broken(write_end(&err)));
                    continue;
                }
            }
        }
        if room < read {
            open = false;
            if stops {
                let _ = events.send(Event::Over(stream, cap.unwrap_or(taken)));
            }
        }
    }
    let _ = events.send(Event::Done(stream, kept));
}

/// The end a failed write to this process's standard output makes.
pub fn write_end(err: &std::io::Error) -> End {
    if err.kind() == std::io::ErrorKind::BrokenPipe {
        End::BrokenPipe
    } else {
        End::WriteFailed(err.to_string())
    }
}

/// `SIGXCPU`, which the kernel sends at the CPU time limit, and
/// `SIGALRM`, the worker's own wall clock: 24 and 14 on Linux (x86, ARM,
/// RISC-V) and on macOS.
#[cfg(unix)]
const SIGXCPU: i32 = 24;
#[cfg(unix)]
const SIGALRM: i32 = 14;

#[cfg(unix)]
fn end_of(status: std::process::ExitStatus) -> End {
    use std::os::unix::process::ExitStatusExt;
    match (status.code(), status.signal()) {
        (Some(os::MEMORY_EXIT), _) => End::Memory,
        (Some(code), _) => End::Exited(code),
        (None, Some(SIGXCPU)) => End::CpuTime,
        (None, Some(SIGALRM)) => End::WallClock,
        (None, Some(signal)) => End::Signal(signal),
        (None, None) => End::Signal(0),
    }
}

#[cfg(not(unix))]
fn end_of(status: std::process::ExitStatus) -> End {
    match status.code() {
        Some(os::MEMORY_EXIT) => End::Memory,
        Some(code) => End::Exited(code),
        None => End::Signal(0),
    }
}

/// How a worker that did not end by itself is reported.
pub struct Stop {
    pub id: ErrorId,
    /// The `reason` of the audit log's `aborted` record.
    pub reason: &'static str,
    pub message: String,
    pub fix: String,
}

/// Who reads the diagnostic, for the words of its fix.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    /// The command line: the fix names a flag.
    Cli,
    /// A `sarfar mcp` client: the fix names what the call can change, and
    /// the server's flag for what only its operator can.
    Mcp,
    /// An editor: the fix names the language server's flag.
    Lsp,
    /// A client of `sarfar serve`: the fix names the server's flag, which
    /// only its operator can change.
    Serve,
}

impl End {
    /// The diagnostic of an end that is not an exit, for `what` (such as
    /// "`sarfar run`"). `None` for [`End::Exited`]: whether an exit code
    /// is a normal one is the caller's to say ([`exit_stop`]).
    pub fn stop(&self, what: &str, hard: &Hard, reader: Reader) -> Option<Stop> {
        let raise = |flag: &str, now: Option<u64>| {
            let doubled = now.unwrap_or(1).saturating_mul(2);
            match reader {
                Reader::Cli => format!("raise the limit: `{flag} {doubled}`"),
                Reader::Mcp => format!(
                    "ask the server's operator to raise the limit: `sarfar mcp {flag} {doubled}`"
                ),
                Reader::Serve => format!(
                    "ask the server's operator to raise the limit: `sarfar serve {flag} {doubled}`"
                ),
                Reader::Lsp => format!(
                    "start the language server with a higher limit: `sarfar lsp {flag} {doubled}`"
                ),
            }
        };
        // A limit set outside `sarfar` that the worker meets first.
        let outer = os::outer();
        let outer_memory = outer.memory.filter(|outer| {
            let first = |own: u64| *outer < own.saturating_sub(os::HEAP_RESERVE);
            hard.memory.map(first).unwrap_or(true)
        });
        let outer_cpu = outer
            .cpu_seconds
            .filter(|outer| hard.seconds.map(|own| *outer < own).unwrap_or(true));
        let seconds = |now: Option<u64>| match now {
            Some(1) => "1 second".to_string(),
            Some(n) => format!("{n} seconds"),
            None => "its seconds".to_string(),
        };
        Some(match self {
            End::Exited(_) => return None,
            End::Memory if outer_memory.is_some() || hard.memory.is_none() => Stop {
                id: ErrorId::HardLimit,
                reason: "memory",
                message: match outer_memory {
                    Some(outer) => format!(
                        "the worker process of {what} passed a memory limit of {outer} bytes that is set outside `sarfar` and was stopped; its work was not finished"
                    ),
                    None => format!(
                        "the worker process of {what} was refused memory by the system and was stopped; its work was not finished"
                    ),
                },
                fix: "Make the program and its source hold less at once: fewer or smaller values alive at the same time, less nesting, a shorter source. If it needs the memory, raise the limit where it is set (`ulimit -v`, a container, a service manager).".to_string(),
            },
            End::Memory => Stop {
                id: ErrorId::HardLimit,
                reason: "memory",
                message: format!(
                    "the worker process of {what} passed the hard memory limit of {} bytes and was stopped; this limit is enforced outside the interpreter's own count, and its work was not finished",
                    hard.memory.unwrap_or_default()
                ),
                fix: format!(
                    "Make the program and its source hold less at once: fewer or smaller values alive at the same time, less nesting, a shorter source. If it needs the memory, {}.",
                    raise("--hard-memory", hard.memory)
                ),
            },
            End::CpuTime if outer_cpu.is_some() => Stop {
                id: ErrorId::HardLimit,
                reason: "cpu_time",
                message: format!(
                    "the worker process of {what} used more than {} of CPU time, a limit that is set outside `sarfar`, and the operating system stopped it; its work was not finished",
                    seconds(outer_cpu)
                ),
                fix: "Check that every loop and every recursion ends, and that the source is not larger or more deeply nested than it needs to be. If the work is only long, raise the limit where it is set (`ulimit -t`, a service manager).".to_string(),
            },
            End::CpuTime => Stop {
                id: ErrorId::HardLimit,
                reason: "cpu_time",
                message: if os::KERNEL_CPU_LIMIT {
                    format!(
                        "the worker process of {what} used more than {} of CPU time, the hard limit, and the operating system stopped it; its work was not finished",
                        seconds(hard.seconds)
                    )
                } else {
                    format!(
                        "the worker process of {what} ran for more than {}, the hard time limit, and was stopped (on this platform the limit on CPU time is kept by the clock); its work was not finished",
                        seconds(hard.seconds)
                    )
                },
                fix: format!(
                    "Check that every loop and every recursion ends, and that the source is not larger or more deeply nested than it needs to be. If the work is only long, {}.",
                    raise("--hard-seconds", hard.seconds)
                ),
            },
            End::WallClock => Stop {
                id: ErrorId::HardLimit,
                reason: "wall_clock",
                message: format!(
                    "the worker process of {what} did not end within {} of elapsed time, the hard wall-clock limit, and was stopped; its work was not finished",
                    seconds(hard.wall)
                ),
                fix: match reader {
                    Reader::Cli => format!(
                        "A program that waits for input that never comes ends here, and so does one whose output is not read, or that runs on a busy machine. Give it its input, read its output, check that every loop ends, or {}.",
                        raise("--hard-wall-seconds", hard.wall)
                    ),
                    Reader::Serve => format!(
                        "The work took too long, or the machine is busy. Send less in one call, or {}.",
                        raise("--hard-wall-seconds", hard.wall)
                    ),
                    // The servers have one flag for both times: the
                    // elapsed time follows from the CPU seconds.
                    Reader::Mcp | Reader::Lsp => format!(
                        "The work took too long, or the machine is busy. Check that every loop ends, or {}.",
                        raise("--hard-seconds", hard.seconds)
                    ),
                },
            },
            End::Output(stream, cap) => Stop {
                id: ErrorId::HardLimit,
                reason: "output",
                message: format!(
                    "the worker process of {what} wrote more than {cap} bytes to standard {}, the hard output limit, and was stopped; what was passed on ends there",
                    match stream {
                        Stream::Stdout => "output",
                        Stream::Stderr => "error",
                    }
                ),
                fix: format!(
                    "Write less: print totals instead of every line, or run fewer tests at once. If all of it is needed, {}.",
                    raise("--hard-output", Some(*cap))
                ),
            },
            End::Signal(signal) => Stop {
                id: ErrorId::WorkerEnded,
                reason: "crashed",
                message: format!(
                    "the worker process of {what} ended abnormally ({}{}); its work was not finished",
                    signal_name(*signal),
                    match outer_cpu {
                        Some(limit) if *signal == 9 => format!(
                            ", or the CPU time limit of {} set outside `sarfar`",
                            seconds(Some(limit))
                        ),
                        _ => String::new(),
                    }
                ),
                fix: CRASH_FIX.to_string(),
            },
            // A command ends quietly when its reader goes away; where
            // there is something to say it for, it is this.
            End::BrokenPipe => Stop {
                id: ErrorId::WorkerEnded,
                reason: "output_closed",
                message: format!(
                    "the output of {what} could not be written on (the pipe it goes to was closed), so its worker process was stopped"
                ),
                fix: "Keep the reader of the output open until the command ends.".to_string(),
            },
            End::WriteFailed(problem) => Stop {
                id: ErrorId::WorkerEnded,
                reason: "output_closed",
                message: format!(
                    "the output of {what} could not be written ({}), so its worker process was stopped",
                    problem.chars().take(200).collect::<String>()
                ),
                fix: "Make room where the output goes, then run the command again; what is there already is not all of it.".to_string(),
            },
            End::Cancelled => Stop {
                id: ErrorId::WorkerEnded,
                reason: "server_ended",
                message: format!(
                    "the server was asked to end while {what} ran, so its worker process was stopped; its work was not finished"
                ),
                fix: "Look at what the program changes (the files it writes, its audit log) before you send the call again: it may have done some of its work.".to_string(),
            },
            End::Lost(problem) => Stop {
                id: ErrorId::WorkerEnded,
                reason: "lost",
                message: format!(
                    "the worker process of {what} was started, and how it ended is not known ({}): it may have done some or all of its work",
                    problem.chars().take(200).collect::<String>()
                ),
                fix: "Look at what the program changes (the files it writes, its audit log) before you run it again: running it twice may do the work twice.".to_string(),
            },
            End::NotStarted(problem) => Stop {
                id: ErrorId::WorkerEnded,
                reason: "not_started",
                message: format!(
                    "the worker process of {what} could not be started ({}); nothing ran",
                    problem.chars().take(200).collect::<String>()
                ),
                fix: "Check that the `sarfar` binary is still where it was started from and that the system can start another process, then run the command again.".to_string(),
            },
        })
    }
}

const CRASH_FIX: &str = "This is not a finding about the program's result: the worker died, from a bug in SARFAR (a stack overflow in the parser, the checker, or the interpreter is the usual one) or from a kill from outside. Do not use partial output. Run it again; if it ends the same way, reduce nesting and recursion depth in the program, and report it with the source.";

/// The stop for a server's worker that ended as if all was well and left
/// no whole answer.
pub fn no_answer(what: &str) -> Stop {
    Stop {
        id: ErrorId::WorkerEnded,
        reason: "crashed",
        message: format!(
            "the worker process of {what} ended without a whole reply; nothing of it is returned"
        ),
        fix: "This is a bug in SARFAR, not a finding about the program. Send the request again; if it ends the same way, report it with the source.".to_string(),
    }
}

/// The stop for a worker that exited by itself with a code none of its
/// commands gives.
pub fn exit_stop(what: &str, code: i32) -> Stop {
    if code == os::SETUP_EXIT {
        return Stop {
            id: ErrorId::WorkerEnded,
            reason: "not_started",
            message: format!(
                "the worker process of {what} could not set its limits, so it did no work: the system refused (the reason is on standard error)"
            ),
            fix: "Start `sarfar` where a process may lower its own limits (`setrlimit`), then run the command again. Nothing ran.".to_string(),
        };
    }
    let how = match code {
        101 => "exit code 101, a panic inside SARFAR".to_string(),
        code => format!("exit code {code}, which no command gives"),
    };
    Stop {
        id: ErrorId::WorkerEnded,
        reason: "crashed",
        message: format!(
            "the worker process of {what} ended abnormally ({how}); its work was not finished"
        ),
        fix: CRASH_FIX.to_string(),
    }
}

fn signal_name(signal: i32) -> String {
    let name = match signal {
        0 => return "no exit code".to_string(),
        4 => "SIGILL",
        6 => "SIGABRT, an abort: a stack overflow or a failed assertion inside SARFAR",
        9 => "SIGKILL: the system's out-of-memory killer, or a kill from outside",
        11 => "SIGSEGV",
        15 => "SIGTERM, a request to end from outside",
        _ => return format!("signal {signal}"),
    };
    format!("signal {signal}, {name}")
}

impl Stop {
    /// The diagnostic, placed at the start of `file`.
    pub fn diagnostic(&self, file: &str) -> Diagnostic {
        Diagnostic::new(
            file,
            "",
            self.id,
            Span::point(1, 1),
            self.message.clone(),
            Some(self.fix.clone()),
        )
    }
}

/// What the audit log's file was before the worker started: nothing, or
/// a file of this length, last changed at this time. From it the
/// supervisor tells whether the log there is this run's: it ends only a
/// log that this run began, and never writes into an older one, or into a
/// file the worker refused to use as its log (a source file of the
/// program, which the worker only knows once it has loaded the program).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditMark(Option<(u64, Option<std::time::SystemTime>)>);

impl AuditMark {
    /// Look at `file` before the worker starts.
    pub fn before(file: &Path) -> AuditMark {
        AuditMark(look(file))
    }
}

/// The length and the time of the last change of the regular file `file`
/// (not through a link); `None` when it is not there or is anything else.
fn look(file: &Path) -> Option<(u64, Option<std::time::SystemTime>)> {
    let found = std::fs::symlink_metadata(file).ok()?;
    found
        .file_type()
        .is_file()
        .then(|| (found.len(), found.modified().ok()))
}

/// Whether `file` is a regular file (not through a link), or not there.
fn regular_or_absent(file: &Path) -> bool {
    match std::fs::symlink_metadata(file) {
        Ok(found) => found.file_type().is_file(),
        Err(err) => err.kind() == std::io::ErrorKind::NotFound,
    }
}

/// End the audit log of a worker that was stopped with an `aborted`
/// record: the worker cannot write how it ended. Only a log this run
/// began is ended: a file that is as it was before the worker started
/// (the worker was stopped before it opened its log, or refused the
/// file) is left alone, unless nothing was there, in which case the
/// record is the whole log. A last line the worker did not finish is cut
/// off first, so every line of the log is a whole record. The record
/// holds the reason and the diagnostic's id, nothing of the program's, and
/// goes on with the log's hash chain, with the log's `key` when it has one.
/// Returns the log's seal, the hash of its last record, when the log there
/// is this run's.
/// Errors are not reported: the diagnostic of the stop is, and `sarfar
/// audit summarize` calls a log without an end incomplete.
pub fn end_audit(
    file: &Path,
    before: &AuditMark,
    stop: &Stop,
    key: Option<&AuditKey>,
) -> Option<String> {
    if !regular_or_absent(file) {
        return None;
    }
    let now = look(file);
    if now.is_none() || now != before.0 {
        append_aborted(file, stop, key).ok()
    } else {
        None
    }
}

/// The `aborted` record for `stop` that follows the record numbered `seq`
/// with the hash `prev`, or, after nothing, is a whole log of its own:
/// with its hash, and as the line it is written as.
pub fn aborted_record(
    stop: &Stop,
    key: Option<&AuditKey>,
    seq: u64,
    prev: Option<String>,
) -> Result<(ChainedRecord, String), String> {
    let record = AuditRecord::Aborted {
        seq: seq.saturating_add(1),
        reason: stop.reason.to_string(),
        diagnostic: stop.id.code().to_string(),
        chain: (seq == 0).then(|| Chain::name(key)),
    };
    let (line, hash) = Chain::after(prev, key.cloned()).line(&record)?;
    Ok((ChainedRecord { record, hash }, line))
}

fn append_aborted(file: &Path, stop: &Stop, key: Option<&AuditKey>) -> std::io::Result<String> {
    use std::io::{Seek, SeekFrom};
    let mut log = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(file)?;
    let len = log.metadata()?.len();
    // Where the last whole line ends, and where it starts: read backwards
    // in blocks, so the work is bounded by the log, whose size is capped,
    // and the memory by one block.
    const BLOCK: u64 = 64 * 1024;
    let mut newlines: Vec<u64> = Vec::new();
    let mut at = len;
    let mut block = vec![0u8; BLOCK as usize];
    while at > 0 && newlines.len() < 2 {
        let from = at.saturating_sub(BLOCK);
        let part = &mut block[..(at - from) as usize];
        log.seek(SeekFrom::Start(from))?;
        log.read_exact(part)?;
        for (i, byte) in part.iter().enumerate().rev() {
            if *byte == b'\n' {
                newlines.push(from + i as u64);
                if newlines.len() == 2 {
                    break;
                }
            }
        }
        at = from;
    }
    // The log's whole lines end at `end`; the last of them starts at `start`.
    let (end, start) = match newlines.as_slice() {
        [] => (0, 0),
        [last] => (last + 1, 0),
        [last, before, ..] => (last + 1, before + 1),
    };
    if end < len {
        log.set_len(end)?;
    }
    // `seq` of the last whole record: every record starts
    // `{"record":"...","seq":N,`.
    let mut head = vec![0u8; (end - start).min(160) as usize];
    log.seek(SeekFrom::Start(start))?;
    log.read_exact(&mut head)?;
    let head = String::from_utf8_lossy(&head);
    let last_seq = head
        .split_once("\"seq\":")
        .map(|(_, rest)| {
            rest.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
        })
        .and_then(|digits| digits.parse::<u64>().ok())
        .unwrap_or(0);
    // The hash the last whole record ends in, which the next one's
    // follows. (A last line without one is none of this version's: the
    // chain then breaks at it, as it should.)
    let mut tail = vec![0u8; (end - start).saturating_sub(1).min(128) as usize];
    log.seek(SeekFrom::Start(
        end.saturating_sub(1).saturating_sub(tail.len() as u64),
    ))?;
    log.read_exact(&mut tail)?;
    let prev = hash_of(&tail).map(str::to_string);
    let (record, line) =
        aborted_record(stop, key, last_seq, prev.clone()).map_err(std::io::Error::other)?;
    log.seek(SeekFrom::Start(end))?;
    if let Err(err) = log.write_all(line.as_bytes()) {
        // No room for it: the log ends with its last whole record.
        log.set_len(end)?;
        return prev.ok_or(err);
    }
    Ok(record.hash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_limits_are_derived_by_the_documented_factors() {
        let counted = Counted {
            steps: Some(100_000_000),
            each_test: false,
            memory: 256 << 20,
            output: 16 << 20,
            source: 1 << 20,
        };
        let hard = Hard::resolve(Hard::default(), Some(counted));
        // 256 MiB, 4 times the counted memory, 3,072 times the source.
        assert_eq!(
            hard.memory,
            Some((256 << 20) + 4 * (256 << 20) + 3072 * (1 << 20))
        );
        assert_eq!(hard.memory, Some(4352 << 20));
        assert_eq!(hard.seconds, Some(60 + 100));
        assert_eq!(hard.wall, Some(320));
        assert_eq!(hard.output, Some((1 << 20) + 8 * (16 << 20)));
        let seconds = |counted| Hard::resolve(Hard::default(), Some(counted)).seconds;
        // A test's steps are for each test: ten tests' worth.
        let tests = Counted {
            steps: Some(50_000_000),
            each_test: true,
            ..counted
        };
        assert_eq!(seconds(tests), Some(560));
        // A check runs nothing.
        let check = Counted {
            steps: None,
            ..counted
        };
        assert_eq!(seconds(check), Some(60));
        // A step limit that is not a whole number of millions rounds up.
        let odd = Counted {
            steps: Some(1),
            ..counted
        };
        assert_eq!(seconds(odd), Some(61));
        // A smaller source cap gives the checker less.
        let small = Counted {
            source: 64 << 10,
            ..counted
        };
        assert_eq!(
            Hard::resolve(Hard::default(), Some(small)).memory,
            Some((256 << 20) + 4 * (256 << 20) + 3072 * (64 << 10))
        );
    }

    #[test]
    fn a_given_limit_wins_and_without_strict_nothing_is_derived() {
        let given = Hard {
            seconds: Some(7),
            ..Hard::default()
        };
        let hard = Hard::resolve(given, None);
        assert_eq!(
            hard,
            Hard {
                memory: None,
                seconds: Some(7),
                wall: Some(14),
                output: None
            }
        );
        assert!(hard.any());
        assert!(!Hard::resolve(Hard::default(), None).any());
        let counted = Counted {
            steps: Some(u64::MAX),
            each_test: true,
            memory: u64::MAX,
            output: u64::MAX,
            source: u64::MAX,
        };
        let strict = Hard::resolve(
            Hard {
                wall: Some(3),
                ..given
            },
            Some(counted),
        );
        assert_eq!((strict.seconds, strict.wall), (Some(7), Some(3)));
        // Nothing overflows.
        assert_eq!(strict.memory, Some(u64::MAX));
        assert_eq!(strict.output, Some(u64::MAX));
        let all = Hard::resolve(Hard::default(), Some(counted));
        assert!(all.wall > all.seconds && all.seconds > Some(u64::MAX / 1_000_000));
    }

    #[test]
    fn every_end_but_an_exit_has_a_diagnostic_with_a_fix_that_names_its_flag() {
        let hard = Hard {
            memory: Some(1 << 30),
            seconds: Some(5),
            wall: Some(10),
            output: Some(4096),
        };
        let cases = [
            (
                End::Memory,
                "SFR-E0112",
                "memory",
                "--hard-memory 2147483648",
            ),
            (End::CpuTime, "SFR-E0112", "cpu_time", "--hard-seconds 10"),
            (
                End::WallClock,
                "SFR-E0112",
                "wall_clock",
                "--hard-wall-seconds 20",
            ),
            (
                End::Output(Stream::Stdout, 4096),
                "SFR-E0112",
                "output",
                "--hard-output 8192",
            ),
            (End::Signal(11), "SFR-E0113", "crashed", "Run it again"),
            (
                End::BrokenPipe,
                "SFR-E0113",
                "output_closed",
                "Keep the reader",
            ),
            (
                End::WriteFailed("full".into()),
                "SFR-E0113",
                "output_closed",
                "Make room",
            ),
            (
                End::Cancelled,
                "SFR-E0113",
                "server_ended",
                "before you send the call again",
            ),
            (
                End::Lost("gone".into()),
                "SFR-E0113",
                "lost",
                "running it twice",
            ),
            (
                End::NotStarted("no such file".into()),
                "SFR-E0113",
                "not_started",
                "run the command again",
            ),
        ];
        for (end, id, reason, fix) in cases {
            let stop = end.stop("`sarfar run`", &hard, Reader::Cli).unwrap();
            assert_eq!(stop.id.code(), id, "{end:?}");
            assert_eq!(stop.reason, reason);
            assert!(stop.fix.contains(fix), "{}", stop.fix);
            let diagnostic = stop.diagnostic("a.sfr");
            assert_eq!(diagnostic.file, "a.sfr");
            assert!(diagnostic.message.contains("`sarfar run`"));
        }
        assert!(End::Exited(0).stop("x", &hard, Reader::Cli).is_none());
        // Under `sarfar mcp` the fix names the server's flag, which only
        // its operator can change.
        let mcp = End::Memory.stop("x", &hard, Reader::Mcp).unwrap();
        assert!(mcp.fix.contains("`sarfar mcp --hard-memory 2147483648`"));
        let lsp = End::CpuTime.stop("x", &hard, Reader::Lsp).unwrap();
        assert!(lsp.fix.contains("`sarfar lsp --hard-seconds 10`"));
        let serve = End::WallClock.stop("x", &hard, Reader::Serve).unwrap();
        assert!(serve.fix.contains("`sarfar serve --hard-wall-seconds 20`"));
        assert_eq!(exit_stop("x", 101).id.code(), "SFR-E0113");
        assert_eq!(exit_stop("x", 101).reason, "crashed");
        let setup = exit_stop("x", os::SETUP_EXIT);
        assert_eq!(
            (setup.id.code(), setup.reason),
            ("SFR-E0113", "not_started")
        );
        assert!(setup.fix.contains("Nothing ran."));
    }

    fn temp_file(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "sarfar-hard-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("log.jsonl")
    }

    #[test]
    fn the_aborted_record_follows_the_last_whole_record() {
        use sarfarc::chain::{verify, ChainStatus};
        let stop = End::Memory
            .stop("x", &Hard::default(), Reader::Cli)
            .unwrap();
        // Records of a worker, chained as it writes them.
        let header = |file: &str| AuditRecord::Header {
            seq: 1,
            sarfar: "0".into(),
            chain: Some(Chain::name(None)),
            files: vec![sarfarc::audit::SourceHash {
                file: file.into(),
                bytes: Some(1),
                sha256: "0".into(),
            }],
            limits: sarfarc::audit::AuditLimits {
                max_steps: None,
                max_memory: None,
                max_output: None,
                max_records: 1,
                max_bytes: 1,
                max_source: None,
                hard: None,
            },
            strict: false,
            access: None,
            call: None,
            sandbox: None,
        };
        let secret = |seq: u64| AuditRecord::Secret {
            seq,
            file: "a.sfr".into(),
            line: 1,
            function: "main".into(),
            function_cut: None,
            builtin: "mask".into(),
        };
        let log_of = |records: &[AuditRecord]| {
            let mut chain = Chain::after(None, None);
            let mut log = String::new();
            for record in records {
                let (line, hash) = chain.line(record).unwrap();
                log.push_str(&line);
                chain.wrote(hash);
            }
            log
        };
        // What the file is after the supervisor ended it: `whole`, then
        // one `aborted` record numbered `seq`, in one chain that holds, and
        // the seal is its last hash.
        let file = temp_file("empty");
        let nothing = AuditMark::before(&file);
        assert_eq!(nothing, AuditMark(None));
        let ends = |before: &AuditMark, whole: &str, seq: u64| {
            let seal = end_audit(&file, before, &stop, None).expect("this run's log");
            let text = std::fs::read_to_string(&file).unwrap();
            let last = text.strip_prefix(whole).expect("the whole records stay");
            assert!(last.starts_with(&format!(
                "{{\"record\":\"aborted\",\"seq\":{seq},\"reason\":\"memory\",\"diagnostic\":\"SFR-E0112\""
            )));
            assert_eq!(last.lines().count(), 1);
            let found = verify(text.as_bytes(), None, Some(&seal)).unwrap();
            assert_eq!(found.status, ChainStatus::Incomplete, "{found:?}");
            assert_eq!(found.records, seq);
            assert_eq!(found.seal_matches, Some(true));
            assert_eq!(found.reason.as_deref(), Some("memory"));
        };
        // No log yet: the worker was stopped before it made one, and the
        // record is the whole log.
        ends(&nothing, "", 1);
        // Whole records, then half a line: the half is cut off.
        let whole = log_of(&[header("a.sfr"), secret(2)]);
        std::fs::write(&file, format!("{whole}{{\"record\":\"round")).unwrap();
        ends(&nothing, &whole, 3);
        // One record longer than the blocks the log is read back in.
        let long = log_of(&[header(&"f".repeat(200_000))]);
        std::fs::write(&file, &long).unwrap();
        ends(&nothing, &long, 2);
        // Only half a line, no whole record.
        std::fs::write(&file, "{\"record\":\"hea").unwrap();
        ends(&nothing, "", 1);
        // A file that is as it was before the worker started is not this
        // run's log: an older log, or a source file the worker refused.
        std::fs::write(&file, &whole).unwrap();
        let as_it_was = AuditMark::before(&file);
        assert_eq!(end_audit(&file, &as_it_was, &stop, None), None);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), whole);
        // Written to since (it is longer): this run's.
        let longer = log_of(&[header("a.sfr"), secret(2), secret(3)]);
        std::fs::write(&file, &longer).unwrap();
        ends(&as_it_was, &longer, 4);
        // A last line that is not one of this version's: the record is
        // added, and the chain says that the log is not whole.
        let foreign = "{\"record\":\"header\",\"seq\":1,\"x\":1}\n{\"record\":\"rounding\",\"seq\":41,\"y\":2}\n";
        std::fs::write(&file, foreign).unwrap();
        assert!(end_audit(&file, &nothing, &stop, None).is_some());
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.starts_with(foreign) && text.contains("\"aborted\",\"seq\":42,"));
        assert_eq!(
            verify(text.as_bytes(), None, None).unwrap().status,
            ChainStatus::NotChained
        );
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }

    // Unix only: a symbolic link needs no special right there, and a
    // directory stands for everything that is not a regular file.
    #[cfg(unix)]
    #[test]
    fn the_supervisor_touches_only_a_regular_log_file() {
        let stop = End::Memory
            .stop("x", &Hard::default(), Reader::Cli)
            .unwrap();
        let file = temp_file("kinds");
        let dir = file.parent().unwrap();
        let nothing = AuditMark(None);
        // A link: not written through.
        let target = dir.join("target.txt");
        std::fs::write(&target, "kept").unwrap();
        std::os::unix::fs::symlink(&target, &file).unwrap();
        assert_eq!(AuditMark::before(&file), nothing);
        assert_eq!(end_audit(&file, &nothing, &stop, None), None);
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "kept");
        // A directory: left alone, without an error.
        let folder = dir.join("folder");
        std::fs::create_dir(&folder).unwrap();
        assert_eq!(end_audit(&folder, &nothing, &stop, None), None);
        assert!(folder.is_dir());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
