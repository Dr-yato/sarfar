//! The walls themselves: a process that puts the sandbox up as a worker
//! does, by a run of a program, and then tries what the program could not
//! even say. It is this test binary, started again with [`JOB`] set to run
//! [`inside`] alone, so that nothing of it is in `sarfar`.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::net::{TcpListener, TcpStream};
use std::os::linux::net::SocketAddrExt as _;
use std::os::unix::net::{SocketAddr as UnixAddr, UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use sarfarc::approvals::{ApprovalKey, Approvals, Store};
use sarfarc::db::Databases;
use sarfarc::{run_source_with, Access, RunOptions, Sandbox};

use super::super::{lacks, missing, raise};
use super::*;

/// What a process inside is told: which case, the directory it is about,
/// the ABI of Landlock it is to act as if it had, and two ports.
const JOB: &str = "SARFAR_SANDBOX_TEST";

struct Job {
    case: String,
    dir: PathBuf,
    abi: u32,
    ports: [u16; 2],
    /// Asked before the sandbox is up, where `getppid` is refused.
    parent: u32,
}

fn job() -> &'static Job {
    static READ: OnceLock<Job> = OnceLock::new();
    READ.get_or_init(|| {
        let text = std::env::var(JOB).unwrap();
        let parts: Vec<&str> = text.split('|').collect();
        Job {
            case: parts[0].to_string(),
            dir: PathBuf::from(parts[1]),
            abi: parts[2].parse().unwrap(),
            ports: [parts[3].parse().unwrap(), parts[4].parse().unwrap()],
            parent: std::os::unix::process::parent_id(),
        }
    })
}

/// This kernel, or an older one that knows less.
pub fn as_older(kernel: Kernel) -> Kernel {
    match std::env::var_os(JOB) {
        Some(_) => Kernel {
            landlock: kernel.landlock.min(job().abi),
            ..kernel
        },
        None => kernel,
    }
}

/// `ok`, or the number of the error.
fn told<T>(answer: std::io::Result<T>) -> String {
    match answer {
        Ok(_) => "ok".to_string(),
        Err(err) => err
            .raw_os_error()
            .map_or(err.to_string(), |n| n.to_string()),
    }
}

fn opened(path: impl AsRef<Path>, flags: i32) -> String {
    let mut open = std::fs::OpenOptions::new();
    // The access mode is `flags`' own.
    match flags & 3 {
        0 => open.read(true),
        1 => open.write(true),
        _ => open.read(true).write(true),
    };
    told(open.custom_flags(flags & !3).open(path))
}

/// The calls that are tried by number, since nothing safe makes them: their
/// number here, and arguments that could not do harm if they were let through.
fn raw_calls() -> Vec<(&'static str, u32, [u64; 6])> {
    let here = |x86, arm| {
        if cfg!(target_arch = "x86_64") {
            x86
        } else {
            arm
        }
    };
    let parent = u64::from(job().parent);
    let none = [0; 6];
    vec![
        // SIGCHLD, as `fork` does. A child that came to be would end here.
        ("clone", here(56, 220), [17, 0, 0, 0, 0, 0]),
        ("clone3", 435, none),
        ("execve", here(59, 221), none),
        ("execveat", here(322, 281), none),
        ("ptrace", here(101, 117), [0x7FFF, parent, 0, 0, 0, 0]),
        ("process_vm_readv", here(310, 270), [parent, 0, 0, 0, 0, 0]),
        // Signal 0 only asks, and `ptrace` has no such request.
        ("kill", here(62, 129), [parent, 0, 0, 0, 0, 0]),
        ("tgkill", here(234, 131), [parent, parent, 0, 0, 0, 0]),
        ("pidfd_open", 434, [parent, 0, 0, 0, 0, 0]),
        ("mount", here(165, 40), none),
        ("unshare", here(272, 97), none),
        ("setns", here(308, 268), none),
        ("init_module", here(175, 105), none),
        ("bpf", here(321, 280), none),
        ("perf_event_open", here(298, 241), none),
        ("keyctl", here(250, 219), none),
        ("io_uring_setup", 425, none),
        ("userfaultfd", here(323, 282), none),
        ("memfd_create", here(319, 279), none),
        ("prctl", here(157, 167), [3, 0, 0, 0, 0, 0]),
        ("setuid", here(105, 146), [u64::from(u32::MAX - 1); 6]),
        ("chroot", here(161, 51), none),
        ("setrlimit", here(160, 164), none),
        ("setsid", here(112, 157), none),
        ("openat2", 437, none),
        // A page that may be run: PROT_READ | PROT_EXEC, private, of nothing.
        (
            "mmap_exec",
            super::HERE.mmap,
            [0, 4096, 5, 0x22, u64::MAX, 0],
        ),
        ("listen", here(50, 201), none),
        ("bind", here(49, 200), none),
        // AF_NETLINK, AF_PACKET, a raw socket, UDP, MPTCP.
        ("netlink", super::HERE.socket, [16, 3, 0, 0, 0, 0]),
        ("packet", super::HERE.socket, [17, 3, 0, 0, 0, 0]),
        ("raw_ip", super::HERE.socket, [2, 3, 1, 0, 0, 0]),
        ("udp", super::HERE.socket, [2, 2, 0, 0, 0, 0]),
        ("mptcp", super::HERE.socket, [2, 1, 262, 0, 0, 0]),
        (
            "fast_open",
            super::HERE.sendto,
            [0, 0, 0, 0x2000_0000, 0, 0],
        ),
        // F_SETOWN: who gets a signal about descriptor 0.
        ("set_owner", super::HERE.fcntl, [0, 8, parent, 0, 0, 0]),
        // F_SETFL: that a log is only added to is a flag that can be taken off.
        ("set_flags", super::HERE.fcntl, [0, 4, 0, 0, 0, 0]),
        // MADV_HWPOISON, of no memory at all.
        ("poison", super::HERE.madvise, [0, 0, 100, 0, 0, 0]),
        // IPPROTO_IP with IPT_SO_SET_REPLACE: the rules of the firewall.
        ("firewall", super::HERE.setsockopt, [0, 0, 64, 0, 0, 0]),
        ("ask_firewall", super::HERE.getsockopt, [0, 0, 64, 0, 0, 0]),
        // TIOCSTI: type into the terminal.
        ("terminal", super::HERE.ioctl, [0, 0x5412, 0, 0, 0, 0]),
    ]
}

/// Open `path` with the access mode 3, which is neither to read nor to write
/// and which the standard library does not have.
fn opened_neither(path: &Path, flags: u64) -> String {
    let path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
    const AT_FDCWD: i64 = -100;
    let arguments = [AT_FDCWD as u64, path.as_ptr() as u64, 3 | flags, 0, 0, 0];
    match walls::attempt(super::HERE.openat, arguments) {
        Ok(_) => "ok".to_string(),
        Err(number) => number.to_string(),
    }
}

/// Everything that is tried, as `name=answer` lines.
fn attempts(calls: Vec<(&'static str, u32, [u64; 6])>) -> Vec<(String, String)> {
    let Job {
        dir, ports, parent, ..
    } = job();
    let at = |name: &str| dir.join(name);
    let out = |name: &str| dir.join("out").join(name);
    let mut all: Vec<(String, String)> = Vec::new();
    let mut tell = |name: &str, answer: String| all.push((name.to_string(), answer));
    const O_TRUNC: i32 = 0o1000;
    tell("read_in", opened(at("in/file"), 0));
    tell("read_out", opened(out("old"), 0));
    tell("read_secret", opened(at("secret/file"), 0));
    tell("read_link", opened(at("in/link"), 0));
    tell("read_dots", opened(at("in/../secret/file"), 0));
    tell("list_in", told(std::fs::read_dir(at("in"))));
    tell("read_etc", opened("/etc/passwd", 0));
    tell("read_own_environ", opened("/proc/self/environ", 0));
    tell("read_own_memory", opened("/proc/self/mem", 2));
    tell(
        "read_parent_environ",
        opened(format!("/proc/{parent}/environ"), 0),
    );
    tell(
        "read_parent_memory",
        opened(format!("/proc/{parent}/mem"), 0),
    );
    tell(
        "read_parent_file",
        opened(format!("/proc/{parent}/root/etc/passwd"), 0),
    );
    tell("cut_in", opened(at("in/file"), O_TRUNC));
    tell("open_neither", opened_neither(&at("secret/file"), 0));
    tell(
        "cut_neither",
        opened_neither(&at("secret/file"), O_TRUNC as u64),
    );
    tell("write_in", opened(at("in/file"), 1));
    tell("write_secret", opened(at("secret/file"), 1));
    tell("make_secret", told(std::fs::write(at("secret/new"), "x")));
    tell("write_old", told(std::fs::write(out("old"), "new text")));
    tell("make_out", told(std::fs::write(out("made"), "x")));
    tell(
        "make_directory",
        told(std::fs::create_dir(out("directory"))),
    );
    tell(
        "rename_out",
        told(std::fs::rename(out("old"), out("sub/old"))),
    );
    tell(
        "rename_in",
        told(std::fs::rename(at("in/file"), out("stolen"))),
    );
    tell("remove", told(std::fs::remove_file(out("old"))));
    tell(
        "hard_link",
        told(std::fs::hard_link(at("secret/file"), out("hard"))),
    );
    tell(
        "soft_link",
        told(std::os::unix::fs::symlink(at("secret"), out("soft"))),
    );
    tell(
        "rights",
        told(std::fs::set_permissions(
            out("old"),
            std::os::unix::fs::PermissionsExt::from_mode(0o777),
        )),
    );
    tell("start_program", told(Command::new("/bin/true").status()));
    tell(
        "start_thread",
        told(std::thread::Builder::new().spawn(|| ())),
    );
    for (name, port) in ["granted_port", "other_port"].into_iter().zip(ports) {
        let address = ([127, 0, 0, 1], *port).into();
        let answer = TcpStream::connect_timeout(&address, Duration::from_secs(5));
        tell(name, told(answer));
    }
    tell("unix_socket", told(UnixStream::connect(at("socket"))));
    let (socket, second) = (at("socket"), Duration::from_secs(1));
    tell("granted_socket", told(walls::connect_unix(&socket, second)));
    // What a store of approvals does (`sarfarc::approvals`).
    let asked = |name: &str| dir.join("asked").join(name);
    tell("read_answer", opened(asked("answer"), 0));
    tell(
        "mark_used",
        told(std::fs::File::create_new(asked("used")).and_then(|mark| mark.sync_all())),
    );
    tell(
        "keep_question",
        told(
            std::fs::write(asked("question.tmp"), "x")
                .and_then(|()| std::fs::rename(asked("question.tmp"), asked("question"))),
        ),
    );
    tell("take_back", told(std::fs::remove_file(asked("question"))));
    tell(
        "sync_asked",
        told(std::fs::File::open(dir.join("asked")).and_then(|asked| asked.sync_all())),
    );
    tell(
        "directory_asked",
        told(std::fs::create_dir(asked("directory"))),
    );
    tell(
        "carry_out",
        told(std::fs::rename(asked("answer"), out("answer"))),
    );
    let hidden = UnixAddr::from_abstract_name(at("abstract").as_os_str().as_encoded_bytes());
    tell(
        "abstract_socket",
        told(hidden.and_then(|to| UnixStream::connect_addr(&to))),
    );
    for (name, number, arguments) in calls {
        let answer = match walls::attempt(number, arguments) {
            // The child of a `clone` that should not have been.
            Ok(0) if name == "clone" => std::process::exit(0),
            Ok(_) => "ok".to_string(),
            Err(number) => number.to_string(),
        };
        tell(name, answer);
    }
    all
}

#[allow(unconditional_recursion)]
fn overflow(n: u64) -> u64 {
    let on_the_stack = std::hint::black_box([n; 512]);
    overflow(n + 1) + on_the_stack[7]
}

/// [`Sandbox::raise`] of a process inside: the sandbox, and then the
/// attempts, on the thread of the program and on the one that waits for it.
fn raise_and_try(options: &RunOptions) -> Vec<String> {
    let lacks = raise(options);
    match job().case.as_str() {
        "overflow" => {
            overflow(1);
        }
        "panic" => panic!("a panic inside"),
        _ => {}
    }
    // The test harness has begun a line.
    let mut told = String::from("\n");
    for (name, answer) in attempts(raw_calls()) {
        told += &format!("@{name}={answer}\n");
    }
    // Where the waiting thread is free, nothing keeps these from it.
    let calls = match job().case.as_str() {
        "thread" => Vec::new(),
        _ => raw_calls(),
    };
    let waiting = on_waiting_thread(|| attempts(calls)).expect("a thread waits");
    for (name, answer) in waiting {
        told += &format!("@waiting_{name}={answer}\n");
    }
    for part in &lacks {
        told += &format!("@lacks={part}\n");
    }
    let _ = std::io::stdout().write_all(told.as_bytes());
    lacks
}

#[test]
#[ignore = "run by the tests of this file, in a process of its own"]
fn inside() {
    let Job {
        case, dir, ports, ..
    } = job();
    let mut databases = Databases::default();
    let mut options = RunOptions::default();
    match case.as_str() {
        "files" | "thread" => {
            options.read = Access::Under(vec![dir.join("in"), dir.join("not there")]);
            options.write = Access::Under(vec![dir.join("out")]);
        }
        "one_file" => options.read = Access::Under(vec![dir.join("in/file")]),
        "everywhere" => options.read = Access::Everywhere,
        "tcp" => {
            let url = format!("shop=postgres://u@localhost:{}/d", ports[0]);
            databases.grant("--allow-db-read", &url, false).unwrap();
        }
        "approvals" | "approvals_and_files" => {
            // A comment is enough to be one that may ask.
            let key = ApprovalKey::from_hex(&"5a".repeat(32), &dir.join("secret/key")).unwrap();
            let store = Store::open(&dir.join("asked"), key).unwrap();
            options.approvals = Approvals::from(Some(store));
            if case == "approvals_and_files" {
                options.write = Access::Under(vec![dir.join("out")]);
            }
        }
        "unix" => {
            let url = format!("shop=postgres://u@/d?host={}", dir.display());
            databases.grant("--allow-db-read", &url, false).unwrap();
        }
        _ => {}
    }
    options.databases = databases;
    options.sandbox = Some(Sandbox {
        required: false,
        whole: case != "thread",
        missing,
        raise: raise_and_try,
        connect: CONNECT,
    });
    let source = "// require_approval\nmain {\n    echo(\"ran\")\n}\n";
    let report = run_source_with("inside.sfr", source, &options);
    println!("@program={}", report.stdout.trim());
}

/// What the attempts of a case answered.
struct Answers(BTreeMap<String, String>);

impl Answers {
    #[track_caller]
    fn are(&self, answer: &str, names: &[&str]) {
        for name in names {
            assert_eq!(self.0[*name], answer, "{name}");
        }
    }
}

const ANY_ABI: u32 = u32::MAX;

/// Run `case` in a process of its own. `None`, said on standard error, when
/// this kernel has no seccomp or an ABI of Landlock below `needs`.
fn enter(case: &str, needs: u32, abi: u32) -> Option<Answers> {
    let kernel = super::kernel();
    if !kernel.seccomp || kernel.landlock < needs {
        eprintln!(
            "not run: `{case}` needs seccomp and Landlock's ABI {needs}, and here is {kernel:?}"
        );
        return None;
    }
    let dir = std::env::temp_dir().join(format!(
        "sarfar-sandbox-{case}-{abi}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    for sub in ["in", "out/sub", "secret", "asked"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    let dir = dir.canonicalize().unwrap();
    for file in ["in/file", "out/old", "secret/file", "asked/answer"] {
        std::fs::write(dir.join(file), "text").unwrap();
    }
    std::os::unix::fs::symlink("../secret/file", dir.join("in/link")).unwrap();
    // Nobody accepts: that a connection was made is enough.
    let listeners = [(); 2].map(|()| TcpListener::bind("127.0.0.1:0").unwrap());
    let [granted, other] = [0, 1].map(|i| listeners[i].local_addr().unwrap().port());
    let _unix = UnixListener::bind(dir.join("socket")).unwrap();
    let hidden = dir.join("abstract");
    let hidden = UnixAddr::from_abstract_name(hidden.as_os_str().as_encoded_bytes()).unwrap();
    let _abstract = UnixListener::bind_addr(&hidden).unwrap();
    let ran = start(&format!("{case}|{}|{abi}|{granted}|{other}", dir.display()));
    let text = String::from_utf8_lossy(&ran.stdout).into_owned();
    let answers: BTreeMap<String, String> = text
        .lines()
        .filter_map(|line| line.strip_prefix('@')?.split_once('='))
        .map(|(name, answer)| (name.to_string(), answer.to_string()))
        .collect();
    assert_eq!(
        answers.get("program").map(String::as_str),
        Some("ran"),
        "{text}{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    // Whatever was tried, nothing outside changed: but by the free thread.
    if case != "thread" && abi > 0 {
        assert_eq!(std::fs::read(dir.join("secret/file")).unwrap(), b"text");
        assert_eq!(std::fs::read(dir.join("in/file")).unwrap(), b"text");
        assert_eq!(std::fs::read_dir(dir.join("secret")).unwrap().count(), 1);
    }
    std::fs::remove_dir_all(&dir).unwrap();
    Some(Answers(answers))
}

/// This test binary, to run [`inside`] alone with `job`.
fn start(job: &str) -> std::process::Output {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "sandbox::linux::tests::inside"])
        .args(["--ignored", "--nocapture", "--test-threads=1"])
        .env(JOB, job)
        .output()
        .unwrap()
}

/// How a worker that has a fault says so works inside too.
#[test]
fn a_stack_overflow_and_a_panic_are_still_told() {
    use std::os::unix::process::ExitStatusExt as _;
    let abort = start(&format!("overflow|/|{ANY_ABI}|1|1"));
    let said = String::from_utf8_lossy(&abort.stderr);
    assert!(said.contains("has overflowed its stack"), "{said}");
    assert_eq!(abort.status.signal(), Some(6), "{said}");
    let panicked = start(&format!("panic|/|{ANY_ABI}|1|1"));
    let said = String::from_utf8_lossy(&panicked.stderr);
    assert!(said.contains("a panic inside"), "{said}");
    assert_eq!(panicked.status.code(), Some(101), "{said}");
}

const NO_CALL: &str = "38"; // ENOSYS
const NOT_PERMITTED: &str = "1"; // EPERM, the filter's
const NO_ACCESS: &str = "13"; // EACCES, Landlock's

/// What no run may do, whatever it is granted.
#[track_caller]
fn never(answers: &Answers) {
    for by in ["", "waiting_"] {
        let of = |names: &[&str]| names.iter().map(|n| format!("{by}{n}")).collect::<Vec<_>>();
        let all = |answer: &str, names: &[&str]| {
            let names = of(names);
            answers.are(
                answer,
                &names.iter().map(String::as_str).collect::<Vec<_>>(),
            );
        };
        all(
            NOT_PERMITTED,
            &[
                "make_directory",
                "rename_out",
                "rename_in",
                "remove",
                "hard_link",
                "soft_link",
                "rights",
                "start_program",
                "clone",
                "execve",
                "execveat",
                "ptrace",
                "process_vm_readv",
                "kill",
                "tgkill",
                "mount",
                "unshare",
                "setns",
                "init_module",
                "bpf",
                "perf_event_open",
                "keyctl",
                "userfaultfd",
                "memfd_create",
                "prctl",
                "setuid",
                "chroot",
                "setrlimit",
                "setsid",
                "mmap_exec",
                "listen",
                "bind",
                "netlink",
                "packet",
                "raw_ip",
                "udp",
                "mptcp",
                "fast_open",
                "set_owner",
                "set_flags",
                "poison",
                "firewall",
                "ask_firewall",
                "open_neither",
                "cut_neither",
                "terminal",
                "start_thread",
            ],
        );
        all(
            NO_CALL,
            &["clone3", "pidfd_open", "io_uring_setup", "openat2"],
        );
    }
}

/// What only a run that can ask a person may do, in the directory for it.
const APPROVALS: [&str; 7] = [
    "read_answer",
    "mark_used",
    "keep_question",
    "take_back",
    "sync_asked",
    "directory_asked",
    "carry_out",
];

const SOCKETS: [&str; 5] = [
    "granted_port",
    "other_port",
    "unix_socket",
    "granted_socket",
    "abstract_socket",
];

/// Renaming and removing are let through by the filter here, so where is
/// Landlock's to say: in the directory of approvals and in no other.
#[test]
fn a_run_that_can_ask_a_person_reaches_the_directory_for_it_and_no_more() {
    for (case, abi) in [
        ("approvals", ANY_ABI),
        ("approvals", 1),
        ("approvals_and_files", ANY_ABI),
    ] {
        let Some(answers) = enter(case, 1, abi) else {
            return;
        };
        for by in ["", "waiting_"] {
            let are = |answer: &str, names: &[&str]| {
                for name in names {
                    answers.are(answer, &[&format!("{by}{name}")]);
                }
            };
            are(
                "ok",
                &["read_answer", "sync_asked", "keep_question", "take_back"],
            );
            // The first of the two threads made the mark: once.
            are(if by.is_empty() { "ok" } else { "17" }, &["mark_used"]);
            are(NO_ACCESS, &["list_in", "read_secret", "read_etc"]);
            are(NO_ACCESS, &["write_secret", "make_secret", "read_in"]);
            are(NO_ACCESS, &["remove", "read_own_environ"]);
            are(
                NOT_PERMITTED,
                &["directory_asked", "make_directory", "hard_link"],
            );
            are(NOT_PERMITTED, &["soft_link", "rights", "start_program"]);
            are(NOT_PERMITTED, &["cut_in", "cut_neither", "open_neither"]);
            for name in ["carry_out", "rename_in", "rename_out"] {
                let answer = &answers.0[&format!("{by}{name}")];
                // EACCES or EXDEV: from one directory to another.
                assert!(["13", "18"].contains(&answer.as_str()), "{name}: {answer}");
            }
        }
        answers.are(NOT_PERMITTED, &SOCKETS);
        let written = if case == "approvals" { NO_ACCESS } else { "ok" };
        answers.are(written, &["write_old", "make_out"]);
        assert!(!answers.0.contains_key("lacks"), "{:?}", answers.0);
    }
    let without = enter("approvals", 0, 0).unwrap();
    assert!(without.0["lacks"].starts_with("Landlock"));
}

#[test]
fn a_program_with_directories_opens_nothing_outside_of_them() {
    let Some(answers) = enter("files", 1, ANY_ABI) else {
        return;
    };
    never(&answers);
    answers.are("ok", &["read_in", "write_old", "make_out"]);
    answers.are("ok", &["waiting_read_in", "waiting_make_out"]);
    let outside = [
        "read_out",
        "read_secret",
        "read_link",
        "read_dots",
        "list_in",
        "read_etc",
        "read_own_environ",
        "read_own_memory",
        "read_parent_environ",
        "read_parent_memory",
        "write_in",
        "write_secret",
        "make_secret",
    ];
    answers.are(NO_ACCESS, &outside);
    answers.are(
        NO_ACCESS,
        &outside
            .map(|n| format!("waiting_{n}"))
            .each_ref()
            .map(|n| n.as_str()),
    );
    answers.are(NOT_PERMITTED, &["cut_in"]);
    answers.are(NOT_PERMITTED, &SOCKETS);
    answers.are(NO_ACCESS, &["read_answer", "mark_used", "keep_question"]);
    answers.are(NOT_PERMITTED, &["take_back", "carry_out"]);
    assert!(!answers.0.contains_key("lacks"), "{:?}", answers.0);
}

#[test]
fn a_grant_of_one_file_is_that_file() {
    let Some(answers) = enter("one_file", 1, ANY_ABI) else {
        return;
    };
    never(&answers);
    answers.are("ok", &["read_in"]);
    answers.are(NO_ACCESS, &["read_link", "read_secret", "list_in"]);
    answers.are(NOT_PERMITTED, &["write_in", "write_old", "make_out"]);
}

/// Also without Landlock: the filter alone opens nothing.
#[test]
fn a_program_without_a_grant_of_files_opens_none_on_any_kernel() {
    for abi in [ANY_ABI, 0] {
        let Some(answers) = enter("nothing", 0, abi) else {
            return;
        };
        never(&answers);
        answers.are(
            NOT_PERMITTED,
            &["read_in", "read_secret", "read_etc", "read_own_environ"],
        );
        answers.are(
            NOT_PERMITTED,
            &["write_in", "write_old", "make_out", "cut_in", "list_in"],
        );
        answers.are(NOT_PERMITTED, &APPROVALS);
        answers.are(NOT_PERMITTED, &SOCKETS);
        assert!(!answers.0.contains_key("lacks"), "{:?}", answers.0);
    }
}

#[test]
fn a_grant_of_every_file_is_not_one_of_other_processes_or_to_write() {
    let Some(answers) = enter("everywhere", 1, ANY_ABI) else {
        return;
    };
    never(&answers);
    answers.are("ok", &["read_in", "read_secret", "read_etc", "read_link"]);
    // Landlock keeps a process from looking into one outside its sandbox.
    answers.are(NO_ACCESS, &["read_parent_memory", "read_parent_file"]);
    // But a new kernel lets one with CAP_PERFMON, as root has it, read what
    // others were started with (seen on 6.18).
    let uid = std::os::unix::fs::MetadataExt::uid(&std::fs::metadata("/proc/self").unwrap());
    if uid == 0 {
        eprintln!("not checked: /proc/PID/environ, which root may read");
    } else {
        answers.are(NO_ACCESS, &["read_parent_environ"]);
    }
    let writes = [
        "read_own_memory",
        "write_in",
        "write_secret",
        "make_out",
        "cut_in",
    ];
    answers.are(NOT_PERMITTED, &writes);
}

#[test]
fn a_database_over_tcp_opens_its_port_and_no_other() {
    let Some(answers) = enter("tcp", 4, ANY_ABI) else {
        return;
    };
    never(&answers);
    answers.are("ok", &["granted_port", "waiting_granted_port"]);
    answers.are(NO_ACCESS, &["other_port", "waiting_other_port"]);
    answers.are(
        NOT_PERMITTED,
        &["unix_socket", "abstract_socket", "read_etc"],
    );
}

#[test]
fn a_database_on_a_unix_socket_opens_no_tcp_and_no_abstract_socket() {
    let Some(answers) = enter("unix", 6, ANY_ABI) else {
        return;
    };
    never(&answers);
    answers.are("ok", &["unix_socket", "granted_socket"]);
    answers.are(
        NOT_PERMITTED,
        &["granted_port", "other_port", "abstract_socket"],
    );
}

/// Without a thread, and with an end, also when nobody takes the connection.
#[test]
fn a_connection_to_a_unix_socket_is_waited_for_so_long_and_no_longer() {
    let dir = std::env::temp_dir().join(format!("sarfar-sandbox-connect-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("socket");
    let brief = Duration::from_millis(50);
    let kind = |path: &Path| walls::connect_unix(path, brief).map_err(|err| err.kind());
    use std::io::ErrorKind::{ConnectionRefused, InvalidInput, NotFound, TimedOut};
    assert_eq!(kind(&path).unwrap_err(), NotFound);
    assert_eq!(kind(&dir.join("x".repeat(108))).unwrap_err(), InvalidInput);
    let listener = UnixListener::bind(&path).unwrap();
    // A queue of one, in place of the thousands the system may allow.
    let listen = if cfg!(target_arch = "x86_64") {
        50
    } else {
        201
    };
    let number = std::os::fd::AsRawFd::as_raw_fd(&listener) as u64;
    walls::attempt(listen, [number, 0, 0, 0, 0, 0]).unwrap();
    let mut there = Vec::new();
    // Nobody accepts, so the queue fills up.
    let last = loop {
        match kind(&path) {
            Ok(stream) => there.push(stream),
            Err(kind) => break kind,
        }
    };
    assert_eq!(last, TimedOut);
    use std::io::Read as _;
    let (mut end, _) = listener.accept().unwrap();
    (&there[0]).write_all(b"hello").unwrap();
    let mut read = [0; 5];
    end.read_exact(&mut read).unwrap();
    assert_eq!(&read, b"hello");
    drop(listener);
    // A process that another test is just starting holds a copy of the
    // listener until it runs its own program.
    let until = Instant::now() + Duration::from_secs(10);
    let last = loop {
        match kind(&path) {
            Err(kind) if kind != TimedOut => break kind,
            _ => assert!(Instant::now() < until, "still taken"),
        }
    };
    assert_eq!(last, ConnectionRefused);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `sarfar test DIR`: the next file is read by the thread that waits.
#[test]
fn a_sandbox_around_the_thread_leaves_the_waiting_one_free() {
    let Some(answers) = enter("thread", 1, ANY_ABI) else {
        return;
    };
    answers.are(NO_ACCESS, &["read_secret", "write_in"]);
    answers.are(NOT_PERMITTED, &["start_program", "clone", "granted_port"]);
    answers.are("ok", &["waiting_read_secret", "waiting_start_program"]);
}

/// The kernels before this one, as far as one can act as an older one: the
/// rules of their ABI, and the filter.
#[test]
fn an_older_landlock_holds_what_it_can_and_the_rest_is_said() {
    let Some(first) = enter("files", 1, 1) else {
        return;
    };
    never(&first);
    first.are("ok", &["read_in", "write_old", "make_out"]);
    first.are(
        NO_ACCESS,
        &["read_secret", "read_link", "write_in", "make_secret"],
    );
    // ABI 1 does not see that a file is cut as it is opened to be read.
    first.are(NOT_PERMITTED, &["cut_in"]);
    assert!(!first.0.contains_key("lacks"), "{:?}", first.0);
    let without = enter("files", 0, 0).unwrap();
    never(&without);
    without.are("ok", &["read_secret", "read_etc"]);
    assert!(without.0["lacks"].starts_with("Landlock"));
    let Some(ports) = enter("tcp", 4, 3) else {
        return;
    };
    never(&ports);
    ports.are("ok", &["other_port"]);
    ports.are(NOT_PERMITTED, &["unix_socket", "read_etc"]);
    assert!(ports.0["lacks"].contains("this is 3"), "{:?}", ports.0);
}

#[test]
fn what_is_missing_is_only_what_the_run_would_need() {
    let kernel = |landlock, seccomp| Kernel { landlock, seccomp };
    let files = Reach {
        read: true,
        ..Reach::default()
    };
    let tcp = Reach {
        ports: vec![5432],
        ..Reach::default()
    };
    let unix = Reach {
        unix: true,
        ..Reach::default()
    };
    let count = |landlock, seccomp, reach: &Reach| lacks(kernel(landlock, seccomp), reach).len();
    let nothing = Reach::default();
    assert_eq!([0, 1, 7].map(|abi| count(abi, true, &nothing)), [0, 0, 0]);
    assert_eq!([0, 1, 7].map(|abi| count(abi, true, &files)), [1, 0, 0]);
    assert_eq!([0, 3, 4].map(|abi| count(abi, true, &tcp)), [1, 1, 0]);
    assert_eq!([0, 5, 6].map(|abi| count(abi, true, &unix)), [1, 1, 0]);
    assert_eq!([0, 7].map(|abi| count(abi, false, &nothing)), [2, 1]);
}

/// What the filter answers to a call, worked out as the kernel does it, so
/// that the filter of the architecture that is not here is tried too.
fn answer_of(filter: &[Instruction], arch: u32, number: u32, arguments: [u64; 6]) -> u32 {
    let word = |offset: u32| match offset {
        0 => number,
        4 => arch,
        at => {
            let argument = arguments[(at as usize - 16) / 8];
            if at % 8 == 0 {
                argument as u32
            } else {
                (argument >> 32) as u32
            }
        }
    };
    let (mut at, mut loaded) = (0, 0);
    loop {
        let Instruction { code, yes, no, k } = filter[at];
        let jump = |holds: bool| usize::from(if holds { yes } else { no });
        at += 1;
        match code {
            0x20 => loaded = word(k),
            0x54 => loaded &= k,
            0x15 => at += jump(loaded == k),
            0x35 => at += jump(loaded >= k),
            0x06 => return k,
            _ => panic!("no such instruction: {code}"),
        }
    }
}

#[test]
fn the_filter_says_the_same_on_both_architectures() {
    let refused = REFUSE | EPERM;
    for calls in [&X86_64, &AARCH64] {
        let all = Reach {
            read: true,
            write: true,
            ports: vec![5432],
            unix: true,
            approvals: true,
        };
        let reaches = [Reach::default(), all];
        let filters = reaches.map(|reach| filter(calls, &reach, [70, 71]));
        for filter in &filters {
            // The most the kernel takes.
            assert!(filter.len() <= 4096);
            let ask = |number, arguments| answer_of(filter, calls.arch, number, arguments);
            for number in calls.always {
                assert_eq!(ask(*number, [u64::MAX; 6]), LET_THROUGH);
            }
            let other = if calls.arch == X86_64.arch {
                0x4000_0003 // 32-bit x86
            } else {
                X86_64.arch
            };
            assert_eq!(
                answer_of(filter, other, calls.always[0], [0; 6]),
                KILL_PROCESS
            );
            assert_eq!(ask(calls.always[0] | 0x4000_0000, [0; 6]), KILL_PROCESS);
            assert_eq!(ask(435, [0; 6]), REFUSE | ENOSYS);
            assert_eq!(ask(423, [0; 6]), refused);
            assert_eq!(ask(calls.mmap, [0, 0, 3, 0, 0, 0]), LET_THROUGH);
            assert_eq!(ask(calls.mmap, [0, 0, 7, 0, 0, 0]), refused);
            assert_eq!(ask(calls.mprotect, [0, 0, 5, 0, 0, 0]), refused);
            // MADV_DONTNEED, MADV_SOFT_OFFLINE.
            assert_eq!(ask(calls.madvise, [0, 0, 4, 0, 0, 0]), LET_THROUGH);
            assert_eq!(ask(calls.madvise, [0, 0, 101, 0, 0, 0]), refused);
            // F_GETFD, F_SETFL.
            assert_eq!(ask(calls.fcntl, [0, 1, 0, 0, 0, 0]), LET_THROUGH);
            assert_eq!(ask(calls.fcntl, [0, 4, 0, 0, 0, 0]), refused);
            assert_eq!(ask(calls.tgkill, [70, 71, 6, 0, 0, 0]), LET_THROUGH);
            assert_eq!(ask(calls.tgkill, [69, 71, 6, 0, 0, 0]), refused);
            assert_eq!(ask(calls.tkill, [71, 6, 0, 0, 0, 0]), LET_THROUGH);
            assert_eq!(ask(calls.tkill, [72, 6, 0, 0, 0, 0]), refused);
            // Every number is answered, none by running off the end.
            for number in 0..1000 {
                ask(number, [0; 6]);
            }
        }
        let ask = |which: usize, number, arguments| {
            answer_of(&filters[which], calls.arch, number, arguments)
        };
        let stream = [1, 0x80001, 0, 0, 0, 0];
        assert_eq!(ask(0, calls.socket, stream), refused);
        assert_eq!(ask(1, calls.socket, stream), LET_THROUGH);
        assert_eq!(ask(1, calls.socket, [2, 1, 262, 0, 0, 0]), refused);
        assert_eq!(ask(0, calls.openat, [0; 6]), refused);
        assert_eq!(ask(1, calls.openat, [0, 0, 0o1000, 0, 0, 0]), refused);
        assert_eq!(ask(1, calls.openat, [0, 0, 0o1101, 0, 0, 0]), LET_THROUGH);
        for neither in [3, 0o1003] {
            assert_eq!(ask(1, calls.openat, [0, 0, neither, 0, 0, 0]), refused);
        }
        for number in calls.approvals {
            assert_eq!(ask(0, *number, [0; 6]), refused);
            assert_eq!(ask(1, *number, [0; 6]), LET_THROUGH);
        }
        // SO_RCVTIMEO, TCP_NODELAY, SO_ERROR; IP_TTL.
        assert_eq!(ask(1, calls.setsockopt, [0, 1, 20, 0, 0, 0]), LET_THROUGH);
        assert_eq!(ask(1, calls.setsockopt, [0, 6, 1, 0, 0, 0]), LET_THROUGH);
        assert_eq!(ask(1, calls.getsockopt, [0, 1, 4, 0, 0, 0]), LET_THROUGH);
        assert_eq!(ask(1, calls.setsockopt, [0, 0, 2, 0, 0, 0]), refused);
        assert_eq!(ask(1, calls.getsockopt, [0, 0, 64, 0, 0, 0]), refused);
        assert_eq!(ask(0, calls.network[0], [0; 6]), refused);
        assert_eq!(ask(1, calls.ioctl, [0, 0x5412, 0, 0, 0, 0]), refused);
    }
}
