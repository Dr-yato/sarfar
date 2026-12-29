//! `sarfar serve FILE`: the `@entry` functions of a file over HTTP
//! (`docs/serving.md`).
//!
//! `POST /call/<entry>` is `sarfar call FILE <entry>` with the body as its
//! arguments, and is answered with the report of `sarfar call --output
//! json`. Everything else is there to find out what may be called and
//! whether the server is up.
//!
//! What the server process does itself is bounded, whatever a client
//! sends and whatever the program does:
//!
//! - The program is loaded and checked once, by a worker process
//!   ([`load`]), and kept as text ([`sarfarc::sources::Snapshot`]). Every
//!   call is made of that text; the files are not read again, so a file
//!   that changes later is not served until the server is started again.
//! - A request is read strictly and within limits ([`crate::http`]), by a
//!   thread of its own, of which there are at most a fixed number.
//! - Every call is made by a worker process of its own ([`crate::hard`]),
//!   under hard limits, and never by a process that made another call. To
//!   save the time of its start and of the check, the server keeps a few
//!   workers ready that have loaded the program and wait for their one
//!   call ([`Spares`]).
//! - At most a fixed number of calls run at once ([`Slots`]); the others
//!   wait for a time and are then told to come back.
//!
//! Who may do what is decided when the server is started, by the person
//! who starts it: the grants, the limits, the token, the hosts, and the
//! origins. Nothing in a request changes any of it.
//!
//! The same calls can be made over the Model Context Protocol ([`mcp`]):
//! at `POST /mcp`, or, with `--stdio`, over standard input and output, where
//! no port is opened.

mod config;
mod mcp;
mod openapi;
mod worker;

use std::collections::VecDeque;
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;

use sarfarc::approvals::Approvals;
use sarfarc::audit::TextHash;
use sarfarc::chain::AuditKey;
use sarfarc::date::Date;
use sarfarc::diagnostics::ErrorId;
use sarfarc::entry::{shown_name, CallReport, CallStatus};
use sarfarc::{
    io_diagnostic, render_human, report_exit_code, Diagnostic, EnvAccess, Report, RunOptions, Span,
    VERSION,
};

use crate::hard::{self, Hard};
use crate::http::{self, Came, Connection, Head, Refusal, Response};
use crate::{os, sandbox};
use config::{audit_directory, read_token, Config};
use openapi::program_hash;
use worker::{line, made_private, report_body, report_line, status_word, worker_answer};
use worker::{Ask, Grant, Loaded, SecretFile, Terms};

pub use worker::{work_call, work_load};

/// The headers have to be there within this many seconds, or fewer with a
/// smaller `--request-seconds`.
const HEAD_SECONDS: u64 = 10;
/// The most of a worker's standard error that goes into the server's log.
const WORKER_STDERR: u64 = 64 * 1024;
/// The most the worker that checks the program may answer: the text of
/// the program, its entries, and their schemas.
const LOADED_BYTES: u64 = 256 << 20;
/// How long a server that was asked to end lets the calls that run go on.
/// Less than the ten seconds after which a container is killed.
const GRACE: Duration = Duration::from_secs(8);
/// The longest `X-Request-Id` that is taken over.
const MAX_REQUEST_ID: usize = 128;

/// Set when the server was asked to end: no new call starts.
static ENDING: AtomicBool = AtomicBool::new(false);
/// Set when the calls that still run are to be stopped.
static CANCEL: AtomicBool = AtomicBool::new(false);

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A thread that panicked leaves nothing half done under these locks.
    mutex.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// The calls that may run at once. Those that wait are served in the
/// order they came.
struct Slots {
    /// How many are free, and the numbers of those that wait.
    state: Mutex<(u64, VecDeque<u64>)>,
    changed: Condvar,
    next: AtomicU64,
}

/// One of the [`Slots`], given back when it is dropped.
struct Slot<'a>(&'a Slots);

impl Slots {
    fn of(many: u64) -> Slots {
        Slots {
            state: Mutex::new((many, VecDeque::new())),
            changed: Condvar::new(),
            next: AtomicU64::new(0),
        }
    }

    fn take(&self, wait: Duration) -> Option<Slot<'_>> {
        let deadline = Instant::now() + wait;
        let mine = self.next.fetch_add(1, Ordering::Relaxed);
        let mut state = locked(&self.state);
        state.1.push_back(mine);
        loop {
            if state.0 > 0 && state.1.front() == Some(&mine) {
                state.0 -= 1;
                state.1.pop_front();
                // The next in line may find a slot free too.
                self.changed.notify_all();
                return Some(Slot(self));
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() || ENDING.load(Ordering::Relaxed) {
                state.1.retain(|waiting| *waiting != mine);
                self.changed.notify_all();
                return None;
            }
            state = self
                .changed
                .wait_timeout(state, left)
                .unwrap_or_else(|broken| broken.into_inner())
                .0;
        }
    }
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        locked(&self.0.state).0 += 1;
        self.0.changed.notify_all();
    }
}

/// Workers that were started before there is a call for them. Each has
/// loaded the program, checked it for the entry that was called last, and
/// waits for one call, after which it ends like any other worker. Another
/// entry can be called with it too: it then checks the program once more.
///
/// One thread starts them all and lives as long as the server: on Linux a
/// worker is ended with the thread that started it.
struct Spares {
    waiting: Mutex<VecDeque<hard::Worker>>,
    changed: Condvar,
    most: usize,
}

/// The server, as its threads share it.
struct Server {
    config: Config,
    token: Option<String>,
    names: Vec<String>,
    entries: Arc<Vec<u8>>,
    openapi: Arc<Vec<u8>>,
    /// The entries as `tools/list` has them, and the program's name.
    tools: String,
    title: String,
    /// The [`Terms`] of every call, as the line its worker is given.
    terms: Arc<Vec<u8>>,
    audit_dir: Option<PathBuf>,
    audit_key: Option<AuditKey>,
    slots: Slots,
    spares: Spares,
    /// The entry that was called last.
    likely: Mutex<String>,
    connections: AtomicUsize,
    /// Requests that were read and are not answered yet.
    busy: AtomicUsize,
    calls: AtomicU64,
    /// With `--stdio`: the messages that may be read and not answered yet,
    /// and whether the input has ended.
    pending: Slots,
    input_ended: AtomicBool,
}

/// Counts something while it is there.
struct Counted<'a>(&'a AtomicUsize);

impl<'a> Counted<'a> {
    fn one(count: &'a AtomicUsize) -> Counted<'a> {
        count.fetch_add(1, Ordering::SeqCst);
        Counted(count)
    }
}

impl Drop for Counted<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Whether two texts are the same, in a time that depends on neither: the
/// hashes of both are compared to their ends.
fn same_text(a: &str, b: &str) -> bool {
    let (a, b) = (TextHash::of(a).sha256, TextHash::of(b).sha256);
    let differ = a
        .bytes()
        .zip(b.bytes())
        .fold(a.len() ^ b.len(), |differ, (a, b)| {
            std::hint::black_box(differ | usize::from(a ^ b))
        });
    differ == 0
}

/// `sarfar serve FILE [options]`. Returns the exit code when the server
/// ended: 0 when it was asked to, else why it did not start.
pub fn serve(args: &[String]) -> Result<i32, String> {
    let mut config = Config::read(args)?;
    let audit = config
        .limits
        .audit_options()
        .map_err(|usage| usage.replace("--audit FILE", "--audit DIR"))?;
    let stopped = |diagnostics: Vec<Diagnostic>| {
        eprint!("{}", render_human(&diagnostics));
        Ok(report_exit_code(&Report::failure("", diagnostics)))
    };
    let unreadable = |file: &Path, what: &str, fix: &str| {
        let mut diagnostic = io_diagnostic(&file.display().to_string(), what);
        diagnostic.suggested_fix = Some(fix.to_string());
        vec![diagnostic]
    };
    let audit_key = match config.limits.audit_key() {
        Ok(key) => key,
        Err(diagnostic) => return stopped(vec![*diagnostic]),
    };
    let token = match config.token_file.as_deref().map(|file| (file, read_token(file))) {
        None => None,
        Some((_, Ok(token))) => Some(token),
        Some((file, Err(why))) => {
            return stopped(unreadable(
                file,
                &format!("{why}, so it holds no token, and the server did not start"),
                "Name a file with one random text that only you can read, such as one written by `openssl rand -hex 32 > token`: `--token-file token`.",
            ))
        }
    };
    // Before anything of the program is read; each worker reads the
    // passwords again.
    if let Err(diagnostic) = crate::ready_databases(&mut config.databases)? {
        return stopped(vec![diagnostic]);
    }
    let store = match config.approvals.store()? {
        Ok(store) => store,
        Err(diagnostic) => return stopped(vec![*diagnostic]),
    };
    let audit_dir = match config
        .limits
        .audit
        .as_deref()
        .map(|dir| (dir, audit_directory(dir)))
    {
        None => None,
        Some((_, Ok(dir))) => Some(dir),
        Some((dir, Err(why))) => return stopped(unreadable(
            dir,
            &format!("the audit logs cannot go there: {why}"),
            "Name a directory that you may write to: `--audit DIR`. It gets one log for each call.",
        )),
    };
    let secret = |file: &Path, holds: String| SecretFile {
        file: resolved(file),
        holds,
    };
    let mut terms = Terms {
        file: config.file.clone(),
        numbers: config.numbers,
        private_errors: config.private_errors,
        strict: config.limits.strict,
        max_steps: config.limits.max_steps,
        max_memory: config.limits.max_memory,
        max_output: config.limits.max_output,
        max_source: config.limits.max_source,
        read: Grant::of(&config.read),
        write: Grant::of(&config.write),
        env: match &config.env {
            EnvAccess::Denied => Grant::Denied,
            EnvAccess::All => Grant::All,
            EnvAccess::Names(names) => Grant::These(names.clone()),
        },
        databases: config.databases.clone(),
        hard: config.limits.hard.audit(),
        audit_dir: audit_dir
            .as_ref()
            .map(|dir| dir.to_string_lossy().into_owned()),
        audit_records: audit.as_ref().map_or(0, |audit| audit.max_records),
        audit_bytes: audit.as_ref().map_or(0, |audit| audit.max_bytes),
        audit_key: audit_key
            .as_ref()
            .map(|key| secret(key.file(), key.expose_hex())),
        token: config
            .token_file
            .as_deref()
            .zip(token.clone())
            .map(|(file, token)| secret(file, token)),
        approvals: store.as_ref().map(|store| {
            (
                store.dir().to_string_lossy().into_owned(),
                secret(store.key().file(), store.key().expose_hex()),
            )
        }),
        sandbox: config.limits.sandbox(),
        snapshot: None,
    };
    // What the sandbox of a call lacks here is said once, by the server.
    let lacks = config
        .limits
        .sandbox()
        .sandbox(true)
        .map_or(Vec::new(), |sandbox| {
            (sandbox.missing)(&RunOptions {
                read: config.read.clone(),
                write: config.write.clone(),
                databases: config.databases.clone(),
                approvals: Approvals::from(store.clone()),
                ..RunOptions::default()
            })
        });
    if config.limits.sandbox() == sandbox::Mode::Required {
        if let Err(diagnostic) = sarfarc::sandbox_held(&config.file, lacks.clone()) {
            return stopped(vec![*diagnostic]);
        }
    }
    let loaded = match load(&config, &terms) {
        Ok(loaded) => loaded,
        Err(diagnostics) => return stopped(diagnostics),
    };
    let Some(snapshot) = loaded.snapshot else {
        return stopped(loaded.diagnostics);
    };
    let hash = program_hash(&snapshot);
    let files = snapshot.files().count();
    let title = Path::new(snapshot.main().0)
        .file_name()
        .map_or_else(String::new, |name| printable(&name.to_string_lossy()));
    terms.snapshot = Some(snapshot);
    // With `--stdio` there is no port, and so nobody else to be reached by.
    let listener = match (!config.stdio).then(|| TcpListener::bind(config.address)) {
        None => None,
        Some(Ok(listener)) => Some(listener),
        Some(Err(err)) => {
            log(&format!(
                "error: cannot listen on {}: {err}",
                config.address
            ));
            log("note: another program may use the port: name another one, `--listen 127.0.0.1:0` for any that is free");
            return Ok(3);
        }
    };
    let address = listener
        .as_ref()
        .and_then(|listener| listener.local_addr().ok())
        .unwrap_or(config.address);
    let count = |n: usize, one: &str, many: &str| {
        if n == 1 {
            format!("1 {one}")
        } else {
            format!("{n} {many}")
        }
    };
    log(&format!(
        "sarfar serve {VERSION}: {} of `{}`, {}, program sha256 {hash}",
        count(loaded.names.len(), "entry", "entries"),
        config.file,
        count(files, "file", "files"),
    ));
    let here = address.ip().to_canonical().is_loopback();
    if !here && !config.stdio {
        log("sarfar serve: plain HTTP: whoever sees the network sees the calls, and the token: put a reverse proxy that speaks TLS in front (docs/serving.md)");
    }
    if token.is_none() && !config.stdio {
        log(if here {
            "sarfar serve: no token: every program on this machine can call it"
        } else {
            "sarfar serve: no token: everyone who can reach this address can call it"
        });
    }
    if cfg!(target_os = "linux") && !lacks.is_empty() {
        log(&sandbox::note(&lacks));
    }
    os::count_stop_signals();
    let server: &'static Server = Box::leak(Box::new(Server {
        token,
        entries: Arc::new(loaded.entries.into_bytes()),
        openapi: Arc::new(loaded.openapi.into_bytes()),
        tools: loaded.tools,
        title,
        terms: Arc::new(line(&terms)),
        audit_dir,
        audit_key,
        slots: Slots::of(config.max_calls),
        pending: Slots::of(mcp::MAX_PENDING),
        input_ended: AtomicBool::new(false),
        spares: Spares {
            waiting: Mutex::new(VecDeque::new()),
            changed: Condvar::new(),
            most: config.ready_workers.min(1024) as usize,
        },
        likely: Mutex::new(loaded.names.first().cloned().unwrap_or_default()),
        names: loaded.names,
        connections: AtomicUsize::new(0),
        busy: AtomicUsize::new(0),
        calls: AtomicU64::new(0),
        config,
    }));
    let thread = |name: &str, work: Box<dyn FnOnce() + Send>| {
        std::thread::Builder::new()
            .name(name.into())
            .spawn(work)
            .is_ok()
    };
    let takes: Box<dyn FnOnce() + Send> = match listener {
        Some(listener) => Box::new(move || server.accept(&listener)),
        None => {
            log("sarfar serve: reading messages of the Model Context Protocol from standard input");
            Box::new(|| server.read_messages())
        }
    };
    let started = thread("sarfar-spares", Box::new(|| server.keep_spares()))
        && thread("sarfar-accept", takes);
    if !started {
        log("error: the system refused the threads of the server");
        return Ok(3);
    }
    // The last line before the first request, for whoever started the
    // server: the address, with the port the system chose for port 0.
    if !server.config.stdio {
        log(&format!("sarfar serve: listening on http://{address}"));
    }
    server.until_asked_to_end();
    Ok(0)
}

/// `file` as text, resolved, so that a worker finds the same file.
fn resolved(file: &Path) -> String {
    sarfarc::sources::resolve(file)
        .to_string_lossy()
        .into_owned()
}

/// Check the program in a worker of its own. The error is what to say
/// when it did not get to an answer.
fn load(config: &Config, terms: &Terms) -> Result<Loaded, Vec<Diagnostic>> {
    let limits = Hard {
        output: Some(LOADED_BYTES),
        ..config.limits.hard
    };
    let ended = hard::run(hard::Job {
        args: vec![hard::SERVE_LOAD_JOB.to_string()],
        hard: limits,
        input: hard::Input::bytes(line(terms)),
        stdout: hard::Relay::Keep,
        stdout_cap: limits.output,
        stderr_cap: Some(WORKER_STDERR),
        stderr_stops: false,
    });
    let _ = std::io::stderr().lock().write_all(&ended.stderr);
    let what = "the check of the program";
    let stop = match &ended.end {
        hard::End::Exited(0) => match serde_json::from_slice::<Loaded>(&ended.stdout) {
            Ok(loaded) => return Ok(loaded),
            Err(_) => hard::no_answer(what),
        },
        hard::End::Exited(code) => hard::exit_stop(what, *code),
        end => end
            .stop(what, &limits, hard::Reader::Serve)
            .unwrap_or_else(|| hard::exit_stop(what, -1)),
    };
    Err(vec![stop.diagnostic(&config.file)])
}

/// Write one line to the server's log, standard error. A log that cannot
/// be written does not stop the server; one that nobody reads (a pipe that
/// is full) makes it wait, like every program that writes there.
fn log(text: &str) {
    let _ = std::io::stderr()
        .lock()
        .write_all(format!("{text}\n").as_bytes());
}

/// [`log`] for a server that is ending: a log nobody reads must not keep
/// it from that, so it is waited for only for a moment.
fn log_at_the_end(text: String) {
    let (done, wait) = std::sync::mpsc::channel();
    let writes = std::thread::Builder::new().spawn(move || {
        log(&text);
        let _ = done.send(());
    });
    if writes.is_ok() {
        let _ = wait.recv_timeout(Duration::from_millis(500));
    }
}

/// `text` for the log: a character a terminal would act on, or a reader
/// would not see, as an escape, so that no program and no client can write
/// a line of its own there.
fn printable(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_control()
            || matches!(
                c,
                '\u{ad}'
                    | '\u{61c}'
                    | '\u{180e}'
                    | '\u{200b}'..='\u{200f}'
                    | '\u{2028}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}'
                    | '\u{feff}'
                    | '\u{fff9}'..='\u{fffb}'
                    | '\u{e0001}'
                    | '\u{e0020}'..='\u{e007f}'
            )
        {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

/// The time now, in UTC: the date, the seconds of the day, and the
/// milliseconds.
fn now() -> (Date, u64, u32) {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let epoch = Date::from_ymd(1970, 1, 1).expect("a date");
    let days = i64::try_from(since.as_secs() / 86_400).unwrap_or(0);
    let date = epoch.add_days(days).unwrap_or(epoch);
    (date, since.as_secs() % 86_400, since.subsec_millis())
}

/// `20261224T231502.123Z`: in the order of time when sorted as text, and
/// part of a file's name on every platform.
fn timestamp() -> String {
    let (date, seconds, millis) = now();
    let (year, month, day) = date.ymd();
    format!(
        "{year:04}{month:02}{day:02}T{:02}{:02}{:02}.{millis:03}Z",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// The value of a `Date` header (RFC 9110, IMF-fixdate).
pub fn http_date() -> String {
    let (date, seconds, _) = now();
    let (year, month, day) = date.ymd();
    let weekday =
        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][(date.weekday() - 1) as usize % 7];
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ][(month - 1) as usize % 12];
    format!(
        "{weekday}, {day:02} {month} {year:04} {:02}:{:02}:{:02} GMT",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// How a request was answered, for the log.
struct Outcome {
    response: Response,
    /// The method and the route, never the path as the client wrote it.
    route: String,
    /// The call's status, or the reason there was none.
    word: String,
    /// The call's id, the client's name for its request, and the seal of
    /// the call's log.
    call: Option<String>,
    request: Option<String>,
    seal: Option<String>,
    /// Whether the log says nothing of it (a health check that went well).
    quiet: bool,
    /// For a tool's call: what the model is told before the report.
    note: String,
}

impl Outcome {
    /// An answer about which there is nothing to say yet.
    fn empty() -> Outcome {
        Outcome {
            response: Response::json(200, Vec::new()),
            route: String::new(),
            word: String::new(),
            call: None,
            request: None,
            seal: None,
            quiet: false,
            note: String::new(),
        }
    }

    /// Write the line of the log for a request that came `through` HTTP
    /// (empty, the route has its method) or standard input, with its status
    /// there.
    fn log(&self, through: &str, http: &str, started: Instant, written: bool) {
        let mut text = format!(
            "{} {through}{}{} {http} {} {}ms",
            timestamp(),
            if through.is_empty() { "" } else { " " },
            self.route,
            self.word,
            started.elapsed().as_millis()
        );
        for (name, value) in [
            ("call", &self.call),
            ("request", &self.request),
            ("audit_seal", &self.seal),
        ] {
            if let Some(value) = value {
                text.push_str(&format!(" {name}={value}"));
            }
        }
        if !written {
            text.push_str(" answer_not_read");
        }
        log(&text);
    }
}

/// The routes, as the server knows them once it has read a request.
enum Route<'a> {
    Health,
    Entries,
    OpenApi,
    Mcp,
    Call(&'a str),
}

impl Server {
    /// Take connections, each into a thread of its own, as many as there
    /// may be.
    fn accept(&'static self, listener: &TcpListener) {
        loop {
            let stream = match listener.accept() {
                Ok((stream, _)) => stream,
                // Out of file descriptors, or a client that was gone
                // before it was taken: not the end of the server.
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
            };
            let one = Counted::one(&self.connections);
            if self.connections.load(Ordering::SeqCst) as u64 > self.config.max_connections {
                self.turn_away(stream);
                continue;
            }
            let handle = stream.try_clone();
            let started = std::thread::Builder::new()
                .name("sarfar-connection".into())
                .spawn(move || {
                    let _one = one;
                    self.connection(stream);
                });
            if let (Err(_), Ok(stream)) = (started, handle) {
                self.turn_away(stream);
            }
        }
    }

    /// Answer a connection there is no room for.
    fn turn_away(&self, stream: TcpStream) {
        let refusal = Refusal::new(
            503,
            "too_many_connections",
            "the server has as many connections as it takes at once",
            "Send the request again in a moment. The server's operator can allow more: `sarfar serve --max-connections N`.",
        )
        .with("Retry-After", "1");
        log(&format!("{} - - 503 {}", timestamp(), refusal.reason));
        Connection::new(stream).answer_at_once(&not_called(&refusal));
    }

    /// One connection: one request, one answer.
    fn connection(&self, stream: TcpStream) {
        let started = Instant::now();
        let mut connection = Connection::new(stream);
        let seconds = self.config.request_seconds;
        let head_by = started + Duration::from_secs(seconds.min(HEAD_SECONDS));
        let deadline = started + Duration::from_secs(seconds);
        let head = match connection.read_head(head_by) {
            Ok(Came::Nothing) => return,
            Ok(Came::Head(head)) => Ok(head),
            Err(refusal) => Err(refusal),
        };
        let busy = Counted::one(&self.busy);
        let mut outcome = match &head {
            Err(refusal) => refused("- -", refusal),
            Ok(head) => self
                .request(&mut connection, head, deadline)
                .unwrap_or_else(|(route, refusal)| refused(&route, &refusal)),
        };
        if let Ok(head) = &head {
            outcome.response.head_only = head.method == "HEAD";
            if let Some(origin) = self.allowed_origin(head) {
                let own = &mut outcome.response.headers;
                own.push(("Access-Control-Allow-Origin", origin.to_string()));
                own.push((
                    "Access-Control-Expose-Headers",
                    "Sarfar-Call, X-Request-Id, Retry-After".to_string(),
                ));
            }
            if !self.config.origins.is_empty() {
                outcome
                    .response
                    .headers
                    .push(("Vary", "Origin".to_string()));
            }
        }
        if let Some(call) = &outcome.call {
            outcome.response.headers.push(("Sarfar-Call", call.clone()));
        }
        if let Some(request) = &outcome.request {
            outcome
                .response
                .headers
                .push(("X-Request-Id", request.clone()));
        }
        let http = outcome.response.http;
        // The time of the answer is the client's to read it in.
        let answer_by = Instant::now() + Duration::from_secs(seconds);
        connection.answer(&outcome.response, answer_by, |written| {
            drop(busy);
            if outcome.quiet && written {
                return;
            }
            outcome.log("", &http.to_string(), started, written);
        });
    }

    /// The `Origin` of a request when it is one the person allowed.
    fn allowed_origin<'a>(&self, head: &'a Head) -> Option<&'a str> {
        let origin = head.one("origin").ok()??;
        self.config
            .origins
            .iter()
            .any(|own| *own == origin.to_ascii_lowercase())
            .then_some(origin)
    }

    /// Answer the request with this head. The error is the route it was
    /// for and why it did not become an answer.
    fn request(
        &self,
        connection: &mut Connection,
        head: &Head,
        deadline: Instant,
    ) -> Result<Outcome, (String, Refusal)> {
        let method = match head.method.as_str() {
            known @ ("GET" | "HEAD" | "POST" | "OPTIONS" | "PUT" | "PATCH" | "DELETE") => known,
            _ => "OTHER",
        };
        let route = match head.path.as_str() {
            "/health" => Some(Route::Health),
            "/entries" => Some(Route::Entries),
            "/openapi.json" => Some(Route::OpenApi),
            "/mcp" => Some(Route::Mcp),
            path => path.strip_prefix("/call/").map(Route::Call),
        };
        let shown = match &route {
            Some(Route::Health) => "/health".to_string(),
            Some(Route::Entries) => "/entries".to_string(),
            Some(Route::OpenApi) => "/openapi.json".to_string(),
            Some(Route::Mcp) => "/mcp".to_string(),
            Some(Route::Call(name)) if self.names.iter().any(|n| n == name) => {
                format!("/call/{name}")
            }
            Some(Route::Call(_)) => "/call/-".to_string(),
            None => "-".to_string(),
        };
        let shown = format!("{method} {shown}");
        self.answer(connection, head, method, route, &shown, deadline)
            .map_err(|refusal| (shown, refusal))
    }

    fn answer(
        &self,
        connection: &mut Connection,
        head: &Head,
        method: &str,
        route: Option<Route>,
        shown: &str,
        deadline: Instant,
    ) -> Result<Outcome, Refusal> {
        // A head that says two things about its body is refused whatever
        // it asks for.
        head.body_length()?;
        // Then, before anything else: whether the request is meant for
        // this server, and sent by who may.
        if !http::host_is_ours(&head.host, &self.config.hosts) {
            return Err(Refusal::new(
                421,
                "wrong_host",
                "the `Host` of the request is a name this server does not go by",
                "Use the server's address, or `localhost`. The server's operator can add a name: `sarfar serve --allow-host NAME`.",
            ));
        }
        self.check_browser(head)?;
        let done = |response: Response, word: &str, quiet: bool| {
            Ok(Outcome {
                response,
                route: shown.to_string(),
                word: word.to_string(),
                quiet,
                ..Outcome::empty()
            })
        };
        if method == "OPTIONS"
            && self.allowed_origin(head).is_some()
            && head.one("access-control-request-method")?.is_some()
        {
            // A browser asks before it sends JSON to another origin. It
            // cannot show the token yet.
            let mut response = Response::json(204, Vec::new());
            response.headers = vec![
                ("Access-Control-Allow-Methods", "GET, POST".to_string()),
                (
                    "Access-Control-Allow-Headers",
                    match route {
                        Some(Route::Mcp) => "Authorization, Content-Type, X-Request-Id, MCP-Protocol-Version, Mcp-Method, Mcp-Name",
                        _ => "Authorization, Content-Type, X-Request-Id",
                    }
                    .to_string(),
                ),
                ("Access-Control-Max-Age", "600".to_string()),
            ];
            return done(response, "preflight", true);
        }
        // Everything but whether the server is up needs the token, also
        // to learn what there is.
        if !matches!(route, Some(Route::Health)) {
            self.check_token(head)?;
        }
        let get = |body: &Arc<Vec<u8>>| match method {
            "GET" | "HEAD" => {
                let mut response = Response::json(200, Vec::new());
                response.body = Arc::clone(body);
                Ok(response)
            }
            _ => Err(wrong_method("GET, HEAD")),
        };
        match route {
            None => Err(Refusal::new(
                404,
                "no_such_route",
                "there is nothing at this path",
                "Call a function with `POST /call/NAME`. `GET /entries` lists the functions, and `GET /openapi.json` describes them. A path takes no query.",
            )),
            Some(Route::Health) => {
                let response = get(&Arc::new(b"{\"ok\":true}\n".to_vec()))?;
                if ENDING.load(Ordering::Relaxed) {
                    return Err(ending());
                }
                done(response, "ok", true)
            }
            Some(Route::Entries) => done(get(&self.entries)?, "ok", false),
            Some(Route::OpenApi) => done(get(&self.openapi)?, "ok", false),
            Some(Route::Mcp) => {
                if method != "POST" {
                    // No stream to listen to, and no session to end.
                    return Err(Refusal::new(
                        405,
                        "wrong_method",
                        "this path takes POST",
                        "Send one message of the Model Context Protocol with `POST /mcp`. The answer is one JSON object: this server has no stream and no sessions.",
                    )
                    .with("Allow", "POST"));
                }
                let request = request_id(head)?;
                let named = mcp::Named::of(head)?;
                let body = self.body(connection, head, deadline)?;
                Ok(self.post_mcp(body, &named, request))
            }
            Some(Route::Call(name)) => {
                let request = request_id(head)?;
                if !self.names.iter().any(|entry| entry == name) {
                    // One answer for a function that is not there and one
                    // that is not marked, so that nobody learns the names
                    // of the others.
                    let mut report = self.no_entry(name);
                    if self.config.private_errors {
                        made_private(&mut report, None);
                    }
                    return Ok(not_made(404, &report, shown, request));
                }
                if method != "POST" {
                    return Err(wrong_method("POST"));
                }
                let body = self.body(connection, head, deadline)?;
                // Said here and not by a worker: it is no call, so it takes
                // no place and no number, and has no log.
                let body = match String::from_utf8(body) {
                    Ok(body) => body,
                    Err(err) => {
                        let report = not_text(name, err.utf8_error().valid_up_to());
                        return Ok(not_made(400, &report, shown, request));
                    }
                };
                let mut outcome = self.make(name, body.into_bytes(), request, false)?;
                outcome.route = shown.to_string();
                Ok(outcome)
            }
        }
    }

    /// Make a call of `entry`, which there is, as soon as there is a place
    /// for it. The error is why nothing of it ran. `tool`: it came over the
    /// Model Context Protocol.
    fn make(
        &self,
        entry: &str,
        body: Vec<u8>,
        request: Option<String>,
        tool: bool,
    ) -> Result<Outcome, Refusal> {
        if ENDING.load(Ordering::Relaxed) {
            return Err(ending());
        }
        let wait = Duration::from_secs(self.config.queue_seconds);
        let Some(_slot) = self.slots.take(wait) else {
            if ENDING.load(Ordering::Relaxed) {
                return Err(ending());
            }
            return Err(Refusal::new(
                503,
                "too_many_calls",
                "the server runs as many calls as it takes at once, and none of them ended in time",
                "Send the call again in a moment: nothing of it ran. The server's operator can allow more: `sarfar serve --max-calls N`.",
            )
            .with("Retry-After", "1"));
        };
        Ok(self.call(entry, body, request, tool))
    }

    /// Refuse what a page in a browser sends to this server from another
    /// site: the page's reader did not ask for it, and the server cannot
    /// tell. A browser says where a request comes from (`Origin`, or at
    /// least `Sec-Fetch-Site`); no other client does.
    fn check_browser(&self, head: &Head) -> Result<(), Refusal> {
        if self.allowed_origin(head).is_some() {
            return Ok(());
        }
        let elsewhere = match head.one("sec-fetch-site")? {
            Some(site) => !matches!(site, "none" | "same-origin"),
            None => false,
        };
        if head.one("origin")?.is_none() && !elsewhere {
            return Ok(());
        }
        Err(Refusal::new(
            403,
            "cross_site",
            "the request was sent by a web page, and this server takes none from its site",
            "Call the server from a program, not from a page. The server's operator can allow the pages of one site: `sarfar serve --allow-origin https://app.example.com`.",
        ))
    }

    fn check_token(&self, head: &Head) -> Result<(), Refusal> {
        let Some(token) = &self.token else {
            return Ok(());
        };
        let shown = head.one("authorization")?;
        // The scheme's name is without case (RFC 9110).
        let shown = shown.and_then(|value| {
            let (scheme, rest) = value.split_once(' ')?;
            scheme
                .eq_ignore_ascii_case("bearer")
                .then(|| rest.trim_matches(' '))
        });
        if shown.is_some_and(|shown| same_text(shown, token)) {
            return Ok(());
        }
        let (what, reason) = match shown {
            Some(_) => (
                "the token of the request is not the server's",
                "wrong_token",
            ),
            None => ("the request shows no token", "no_token"),
        };
        Err(Refusal::new(
            401,
            reason,
            what,
            "Send the header `Authorization: Bearer TOKEN` with the token the server's operator gave you.",
        )
        .with("WWW-Authenticate", "Bearer"))
    }

    /// Read the body of a call.
    fn body(
        &self,
        connection: &mut Connection,
        head: &Head,
        deadline: Instant,
    ) -> Result<Vec<u8>, Refusal> {
        let json = head.one("content-type")?.is_some_and(is_json);
        if !json {
            return Err(Refusal::new(
                415,
                "not_json",
                "the arguments of a call are JSON, and the request does not say that it sends any",
                "Send the header `Content-Type: application/json`, and the arguments as one JSON object in UTF-8.",
            ));
        }
        if !matches!(head.one("content-encoding")?, None | Some("identity")) {
            return Err(Refusal::new(
                415,
                "content_encoding",
                "this server takes no compressed body",
                "Send the body as it is, without `Content-Encoding`.",
            ));
        }
        let Some(length) = head.body_length()? else {
            return Err(Refusal::new(
                411,
                "length_required",
                "the request does not say how long its body is",
                "Send the header `Content-Length`. A function without parameters takes the body `{}`.",
            ));
        };
        let limit = self.config.max_body;
        if length > limit {
            return Err(Refusal::new(
                413,
                "body_too_large",
                format!("the body of the request is longer than the {limit} bytes this server takes; it was not read"),
                format!("Pass less data in one call. The server's operator can raise the limit: `sarfar serve --max-body {}`.", limit.saturating_mul(2)),
            ));
        }
        match head.one("expect")? {
            None => {}
            Some(expect) if expect.eq_ignore_ascii_case("100-continue") => {
                connection.go_on(deadline)
            }
            Some(_) => {
                return Err(Refusal::new(
                    417,
                    "expectation",
                    "the request expects what this server does not know",
                    "Leave out the header `Expect`.",
                ))
            }
        }
        connection.read_body(length, deadline)
    }

    /// The report of a call of a name that is no entry.
    fn no_entry(&self, name: &str) -> CallReport {
        let diagnostic = Diagnostic::new(
            &self.config.file,
            "",
            ErrorId::NotAnEntry,
            Span::point(1, 1),
            format!("this server has no entry `{}`", shown_name(name)),
            Some(
                "`GET /entries` lists the functions that can be called, with their parameters."
                    .to_string(),
            ),
        );
        CallReport {
            status: CallStatus::Refused,
            ..CallReport::cannot_be_read(name, vec![diagnostic])
        }
    }

    /// Make one call in a worker of its own.
    fn call(&self, entry: &str, body: Vec<u8>, request: Option<String>, tool: bool) -> Outcome {
        // The number goes up with every call, so a log that is missing
        // leaves a gap in the names of the others.
        let number = self.calls.fetch_add(1, Ordering::Relaxed) + 1;
        let call = format!("{}-{}-{number:06}", timestamp(), std::process::id());
        let audit = self
            .audit_dir
            .as_ref()
            .map(|dir| dir.join(format!("{call}.jsonl")));
        let before = audit.as_deref().map(hard::AuditMark::before);
        let limits = self.config.limits.hard;
        let what = format!("the call of `{entry}`");
        entry.clone_into(&mut locked(&self.likely));
        let ended = self.worker().map(|mut worker| {
            worker.begin();
            worker.give(Arc::new(line(&Ask {
                entry: entry.to_string(),
                id: call.clone(),
                audit: audit
                    .as_ref()
                    .map(|file| file.to_string_lossy().into_owned()),
                request: request.clone(),
                wall_seconds: limits.wall.unwrap_or_default(),
                tool,
            })));
            worker.give(Arc::new(body));
            worker.watch(hard::Watch {
                hard: limits,
                stdout: hard::Relay::Keep,
                stdout_cap: limits.output,
                stderr_cap: Some(WORKER_STDERR),
                stderr_stops: false,
                cancel: Some(&CANCEL),
            })
        });
        let (end, stdout, stderr) = match ended {
            Ok(ended) => (ended.end, ended.stdout, ended.stderr),
            Err(problem) => (hard::End::NotStarted(problem), Vec::new(), Vec::new()),
        };
        for text in String::from_utf8_lossy(&stderr).lines() {
            log(&format!("{call}: {}", printable(text)));
        }
        let outcome = |http, body: Vec<u8>, word, seal| Outcome {
            response: Response::json(http, body),
            word,
            call: Some(call.clone()),
            request: request.clone(),
            seal,
            ..Outcome::empty()
        };
        let mut stop = match &end {
            hard::End::Exited(0) => match worker_answer(stdout, tool) {
                Some(answer) => {
                    let http = answer.http;
                    let mut outcome = outcome(http, answer.body, answer.status, answer.seal);
                    outcome.note = answer.note;
                    if http == 503 {
                        let own = &mut outcome.response.headers;
                        own.push(("Retry-After", "5".to_string()));
                    }
                    return outcome;
                }
                None => hard::no_answer(&what),
            },
            hard::End::Exited(code) => hard::exit_stop(&what, *code),
            end => end
                .stop(&what, &limits, hard::Reader::Serve)
                .unwrap_or_else(|| hard::exit_stop(&what, -1)),
        };
        if stop.reason == "crashed" {
            // Not "run it again", as for a command: whoever reads this may
            // do it, and the call may have paid already.
            stop.fix = "This is not a finding about the arguments: the worker died, from a bug in SARFAR or from a kill from outside. It may have done some or all of its work: look at what the program changes (the files and the databases it writes, its audit log) before you send the call again.".to_string();
        }
        let seal = match (&audit, &before) {
            (Some(audit), Some(before)) => {
                hard::end_audit(audit, before, &stop, self.audit_key.as_ref())
            }
            _ => None,
        };
        let mut report = CallReport::worker_ended(entry, vec![stop.diagnostic(&self.config.file)]);
        report.audit_seal = seal.clone();
        if self.config.private_errors {
            for text in made_private(&mut report, tool.then_some(call.as_str())).lines() {
                log(&format!("{call}: {}", printable(text)));
            }
        }
        let nothing_ran = stop.reason == "not_started";
        let mut outcome = outcome(
            if nothing_ran { 503 } else { 500 },
            if tool {
                report_line(&report)
            } else {
                report_body(&report)
            }
            .into_bytes(),
            format!("stopped:{}", stop.reason),
            seal,
        );
        if tool {
            outcome.note = if nothing_ran {
                mcp::NOTHING_RAN
            } else {
                mcp::MAY_HAVE_RUN
            }
            .to_string();
        }
        if nothing_ran {
            let own = &mut outcome.response.headers;
            own.push(("Retry-After", "5".to_string()));
        }
        outcome
    }

    /// A worker for a call: one that waits, or a new one.
    fn worker(&self) -> Result<hard::Worker, String> {
        loop {
            let spare = locked(&self.spares.waiting).pop_front();
            self.spares.changed.notify_all();
            let Some(mut worker) = spare else {
                return self.start_worker();
            };
            // One that was killed from outside while it waited is passed
            // over: nothing was lost with it.
            if worker.lives() {
                return Ok(worker);
            }
        }
    }

    /// Start a worker that makes itself ready for the entry that was
    /// called last.
    fn start_worker(&self) -> Result<hard::Worker, String> {
        let limits = hard::Hard {
            // Its elapsed time is that of its call.
            wall: None,
            ..self.config.limits.hard
        };
        let worker = hard::start(
            &[hard::SERVE_JOB.to_string()],
            limits.worker_limits(),
            true,
            true,
        )?;
        worker.give(Arc::clone(&self.terms));
        worker.give(Arc::new(line(&*locked(&self.likely))));
        Ok(worker)
    }

    /// The thread that keeps workers ready. It never returns while the
    /// server runs.
    fn keep_spares(&self) {
        loop {
            let mut waiting = locked(&self.spares.waiting);
            while waiting.len() >= self.spares.most {
                waiting = self
                    .spares
                    .changed
                    .wait(waiting)
                    .unwrap_or_else(|broken| broken.into_inner());
            }
            drop(waiting);
            if ENDING.load(Ordering::Relaxed) {
                // Stay: the workers this thread started would end with it.
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
            match self.start_worker() {
                Ok(worker) => locked(&self.spares.waiting).push_back(worker),
                // A call starts its own then, and says what is wrong.
                Err(_) => std::thread::sleep(Duration::from_secs(1)),
            }
        }
    }

    /// Wait until the process is asked to end (Ctrl-C, `SIGTERM`, or with
    /// `--stdio` the end of the input), then
    /// let the calls that run end, up to [`GRACE`] or until it is asked
    /// again, and stop what is left.
    fn until_asked_to_end(&self) {
        let look = Duration::from_millis(50);
        let busy = || self.busy.load(Ordering::SeqCst);
        let input_ended = || self.input_ended.load(Ordering::SeqCst);
        while os::stops_asked() == 0 && !input_ended() {
            std::thread::sleep(look);
        }
        let mut grace = GRACE;
        if os::stops_asked() == 0 {
            // The program that started this one sends no more messages. What
            // it sent is still answered, what waits for its turn too.
            let until = Instant::now() + GRACE;
            while busy() > 0 && Instant::now() < until && os::stops_asked() == 0 {
                std::thread::sleep(look);
            }
            grace = Duration::ZERO;
        }
        ENDING.store(true, Ordering::SeqCst);
        // Under the lock: a request that is about to wait has seen that the
        // server is ending, or waits already and is woken.
        drop(locked(&self.slots.state));
        self.slots.changed.notify_all();
        log_at_the_end(format!(
            "sarfar serve: asked to end; {} in progress",
            match busy() {
                1 => "1 request".to_string(),
                n => format!("{n} requests"),
            }
        ));
        let until = Instant::now() + grace;
        while busy() > 0 && Instant::now() < until && os::stops_asked() < 2 {
            std::thread::sleep(look);
        }
        // What still runs is stopped, its log ended, and its client told.
        CANCEL.store(true, Ordering::SeqCst);
        let until = Instant::now() + Duration::from_secs(1);
        while busy() > 0 && Instant::now() < until {
            std::thread::sleep(look);
        }
        while let Some(worker) = locked(&self.spares.waiting).pop_front() {
            worker.dismiss();
        }
        log_at_the_end("sarfar serve: ended".to_string());
    }
}

/// Why there is no call while the server ends.
fn ending() -> Refusal {
    Refusal::new(
        503,
        "server_ending",
        "the server was asked to end and takes no more calls",
        "Send the request again when the server is back.",
    )
    .with("Retry-After", "5")
}

/// The answer to a request that did not become a call.
fn not_called(refusal: &Refusal) -> Response {
    #[derive(Serialize)]
    struct NotCalled<'a> {
        ok: bool,
        status: &'static str,
        reason: &'a str,
        message: &'a str,
        suggested_fix: &'a str,
    }
    let body = serde_json::to_string_pretty(&NotCalled {
        ok: false,
        status: "not_called",
        reason: refusal.reason,
        message: &refusal.message,
        suggested_fix: &refusal.fix,
    });
    let mut response = Response::json(refusal.http, body.unwrap_or_default() + "\n");
    response.headers = refusal.headers.clone();
    response
}

fn refused(route: &str, refusal: &Refusal) -> Outcome {
    Outcome {
        response: not_called(refusal),
        route: route.to_string(),
        word: refusal.reason.to_string(),
        ..Outcome::empty()
    }
}

/// The answer to a request that names a call which is not made, with its
/// `report`.
fn not_made(http: u16, report: &CallReport, route: &str, request: Option<String>) -> Outcome {
    Outcome {
        response: Response::json(http, report_body(report)),
        route: route.to_string(),
        word: status_word(report.status),
        request,
        ..Outcome::empty()
    }
}

/// The report of a call of `entry` whose body is not UTF-8 from the byte
/// `at` on.
fn not_text(entry: &str, at: usize) -> CallReport {
    let mut diagnostic = io_diagnostic(
        "<request body>",
        &format!("the body is not UTF-8 (the byte at offset {at})"),
    );
    diagnostic.suggested_fix = Some("Send the arguments as UTF-8 JSON text.".to_string());
    CallReport::cannot_be_read(entry, vec![diagnostic])
}

fn wrong_method(allow: &'static str) -> Refusal {
    Refusal::new(
        405,
        "wrong_method",
        format!("this path takes {allow}"),
        "Call a function with `POST /call/NAME`; everything else is a `GET`.",
    )
    .with("Allow", allow)
}

/// Whether a `Content-Type` is `application/json`, in UTF-8 if it names a
/// character set.
fn is_json(value: &str) -> bool {
    let mut parts = value.split(';').map(str::trim);
    parts
        .next()
        .is_some_and(|kind| kind.eq_ignore_ascii_case("application/json"))
        && parts.all(|parameter| {
            let (name, value) = parameter.split_once('=').unwrap_or((parameter, ""));
            !name.trim().eq_ignore_ascii_case("charset")
                || value.trim().trim_matches('"').eq_ignore_ascii_case("utf-8")
        })
}

/// The client's name for its request, when it is short and plain; else it
/// is passed over, and appears nowhere.
fn request_id(head: &Head) -> Result<Option<String>, Refusal> {
    Ok(head.one("x-request-id")?.and_then(plain_request_id))
}

fn plain_request_id(id: &str) -> Option<String> {
    let plain = !id.is_empty()
        && id.len() <= MAX_REQUEST_ID
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._:".contains(&b));
    plain.then(|| id.to_string())
}
