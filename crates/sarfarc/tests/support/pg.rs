//! A PostgreSQL server that is none (databases): enough of its protocol to
//! answer a client that keeps to it, and whatever a test wants to answer in
//! place of that. Shared by the test crates of `sarfarc` and `sarfar`
//! (`#[path]`), so no test but those of a real server needs one.

#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The object ids of the types the tests use.
pub const BOOL: u32 = 16;
pub const INT8: u32 = 20;
pub const INT4: u32 = 23;
pub const TEXT: u32 = 25;
pub const DATE: u32 = 1082;
pub const NUMERIC: u32 = 1700;

pub type Row = Vec<Option<String>>;

/// What the server answers to one statement.
#[derive(Clone)]
pub enum Reply {
    Rows(Vec<(&'static str, u32)>, Vec<Row>),
    /// No rows, and the tag, `UPDATE 1`.
    Done(&'static str),
    /// Refused when it runs: code, message, detail.
    Refuse(&'static str, &'static str, &'static str),
    /// Refused when it is read: code, message, hint, and place.
    Unread(&'static str, &'static str, &'static str, u32),
    /// These bytes in place of the answer to `Parse` and `Describe`.
    Described(Vec<u8>),
    /// These columns, and then these bytes in place of the rows, and nothing
    /// after them.
    Then(Vec<(&'static str, u32)>, Vec<u8>),
    /// Nothing, for as long as the client waits.
    Silence,
    /// The connection is closed.
    Gone,
}

/// What it answers to `COMMIT`.
#[derive(Clone, Copy, PartialEq)]
pub enum Commit {
    Done,
    /// As after a statement that failed.
    RolledBack,
    Refused,
    Gone,
}

pub struct Server {
    pub port: u16,
    /// What clients sent, a line each: `connect`, `begin ...`, the SQL with
    /// ` <- ` and its values, `commit`, `rollback`, `terminate`, and `closed`
    /// for a connection that ended.
    log: Arc<Mutex<Vec<String>>>,
}

impl Server {
    /// A grant of this server under the name `shop`.
    pub fn grant(&self) -> String {
        format!("shop=postgres://tester@127.0.0.1:{}/shop_db", self.port)
    }

    pub fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }

    /// The log once it holds `line` (a client's end is seen a moment after
    /// it), or a panic.
    pub fn log_with(&self, line: &str) -> Vec<String> {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            let log = self.log();
            if log.iter().any(|l| l == line) {
                return log;
            }
            assert!(Instant::now() < until, "no `{line}` in {log:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

type Answer = dyn Fn(&str, &[Option<String>]) -> Reply + Send + Sync;

/// A server that takes any user and answers each statement as `answer` says.
pub fn server(answer: impl Fn(&str, &[Option<String>]) -> Reply + Send + Sync + 'static) -> Server {
    committing(Commit::Done, answer)
}

pub fn committing(
    commit: Commit,
    answer: impl Fn(&str, &[Option<String>]) -> Reply + Send + Sync + 'static,
) -> Server {
    let answer: Arc<Answer> = Arc::new(answer);
    listen(move |mut stream, log| {
        start(&mut stream)?;
        stream.write_all(&greeting()).ok()?;
        session(stream, &*answer, commit, log)
    })
}

/// A server that sends `bytes` to whoever connects, once the client has sent
/// its first message, and then nothing until the client is gone.
pub fn raw(bytes: Vec<u8>) -> Server {
    listen(move |mut stream, _| {
        start(&mut stream)?;
        let _ = stream.write_all(&bytes);
        let mut rest = [0; 1024];
        while stream.read(&mut rest).ok()? > 0 {}
        Some(())
    })
}

fn listen(
    each: impl Fn(TcpStream, &Mutex<Vec<String>>) -> Option<()> + Send + Sync + 'static,
) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let log = Arc::new(Mutex::new(Vec::new()));
    let each = Arc::new(each);
    let kept = Arc::clone(&log);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (each, log) = (Arc::clone(&each), Arc::clone(&kept));
            std::thread::spawn(move || {
                log.lock().unwrap().push("connect".to_string());
                each(stream, &log);
                log.lock().unwrap().push("closed".to_string());
            });
        }
    });
    Server { port, log }
}

/// One message with its length.
pub fn message(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![kind];
    out.extend((body.len() as u32 + 4).to_be_bytes());
    out.extend(body);
    out
}

/// "You are who you say", two settings, a key, and "ready".
pub fn greeting() -> Vec<u8> {
    [
        message(b'R', &0u32.to_be_bytes()),
        message(b'S', b"server_version\x0016.0\0"),
        message(b'S', b"in_hot_standby\0off\0"),
        message(b'N', b"SNOTICE\0Msecret notice\0\0"),
        message(b'K', &[0; 8]),
        ready(b'I'),
    ]
    .concat()
}

pub fn ready(state: u8) -> Vec<u8> {
    message(b'Z', &[state])
}

pub fn refusal(code: &str, text: &str, detail: &str) -> Vec<u8> {
    message(
        b'E',
        format!("SERROR\0VERROR\0C{code}\0M{text}\0D{detail}\0Hhint {detail}\0Wwhere {detail}\0Ffile.c\0\0")
            .as_bytes(),
    )
}

pub fn columns(columns: &[(&str, u32)]) -> Vec<u8> {
    let none: Vec<_> = columns.iter().map(|(name, id)| (*name, *id, 0)).collect();
    columns_from(0, &none)
}

/// Columns of the table with the object id `table`, each with its number
/// there, or 0.
pub fn columns_from(table: u32, columns: &[(&str, u32, u16)]) -> Vec<u8> {
    let mut body = (columns.len() as u16).to_be_bytes().to_vec();
    for (name, id, number) in columns {
        body.extend(name.as_bytes());
        body.push(0);
        body.extend(if *number == 0 { 0 } else { table }.to_be_bytes());
        body.extend(number.to_be_bytes());
        body.extend(id.to_be_bytes());
        body.extend([0; 2]);
        body.extend((-1i32).to_be_bytes());
        body.extend([0; 2]);
    }
    message(b'T', &body)
}

pub fn row(cells: &[Option<String>]) -> Vec<u8> {
    let mut body = (cells.len() as u16).to_be_bytes().to_vec();
    for cell in cells {
        match cell {
            None => body.extend((-1i32).to_be_bytes()),
            Some(text) => {
                body.extend((text.len() as u32).to_be_bytes());
                body.extend(text.as_bytes());
            }
        }
    }
    message(b'D', &body)
}

pub fn cells(texts: &[&str]) -> Row {
    texts
        .iter()
        .map(|text| (*text != "NULL").then(|| text.to_string()))
        .collect()
}

fn read(stream: &mut TcpStream, len: usize) -> Option<Vec<u8>> {
    let mut bytes = vec![0; len];
    stream.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn length(bytes: &[u8]) -> usize {
    u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize
}

/// Read the message a session starts with.
fn start(stream: &mut TcpStream) -> Option<()> {
    let head = read(stream, 4)?;
    read(stream, length(&head) - 4)?;
    Some(())
}

fn text(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap();
    String::from_utf8(bytes[..end].to_vec()).unwrap()
}

fn session(
    mut stream: TcpStream,
    answer: &Answer,
    commit: Commit,
    log: &Mutex<Vec<String>>,
) -> Option<()> {
    let say = |line: String| log.lock().unwrap().push(line);
    let mut state = b'I';
    let mut sql = String::new();
    // What a statement will do is asked of the test once, before it has its
    // values, for its columns, and once with them.
    let mut reply = Reply::Done("");
    let mut skip = false;
    loop {
        let head = read(&mut stream, 5)?;
        let body = read(&mut stream, length(&head[1..]) - 4)?;
        let mut out = Vec::new();
        match head[0] {
            b'Q' => {
                let text = text(&body);
                let word = text.split(' ').next().unwrap_or_default().to_string();
                match word.as_str() {
                    "BEGIN" => {
                        say(text.to_lowercase());
                        state = b'T';
                        out.extend(message(b'C', b"BEGIN\0"));
                        out.extend(message(b'C', b"SET\0"));
                    }
                    "COMMIT" => {
                        say("commit".to_string());
                        state = b'I';
                        match commit {
                            Commit::Done => out.extend(message(b'C', b"COMMIT\0")),
                            Commit::RolledBack => out.extend(message(b'C', b"ROLLBACK\0")),
                            Commit::Refused => {
                                out.extend(refusal("40001", "could not serialize access", "row 7"))
                            }
                            Commit::Gone => return Some(()),
                        }
                    }
                    // The transactions of a test, inside one that is open.
                    "SAVEPOINT" | "RELEASE" | "SET" => {
                        say(text.to_lowercase());
                        state = b'T';
                        out.extend(message(b'C', b"RELEASE\0"));
                    }
                    "ROLLBACK" if text.starts_with("ROLLBACK TO") => {
                        say(text.to_lowercase());
                        state = b'T';
                        out.extend(message(b'C', b"RELEASE\0"));
                    }
                    "ROLLBACK" => {
                        say("rollback".to_string());
                        state = b'I';
                        out.extend(message(b'C', b"ROLLBACK\0"));
                    }
                    other => panic!("a client sent `{other}` by itself"),
                }
                out.extend(ready(state));
            }
            b'P' => {
                sql = text(&body[1..]);
                skip = false;
                let types = &body[1 + sql.len() + 1..];
                let count = u16::from_be_bytes(types[..2].try_into().unwrap()) as usize;
                reply = answer(&sql, &vec![None; count]);
                match &reply {
                    Reply::Described(bytes) => {
                        stream.write_all(bytes).ok()?;
                        skip = true;
                    }
                    Reply::Unread(code, text, hint, place) => {
                        let body = format!(
                            "SERROR\0VERROR\0C{code}\0M{text}\0H{hint}\0P{place}\0Ffile.c\0\0"
                        );
                        out.extend(message(b'E', body.as_bytes()));
                        state = b'E';
                        skip = true;
                    }
                    Reply::Silence => {
                        let _ = read(&mut stream, 1 << 24);
                        return Some(());
                    }
                    Reply::Gone => return Some(()),
                    _ => {
                        out.extend(message(b'1', b""));
                        out.extend(message(b't', types));
                    }
                }
            }
            b'D' if !skip => match &reply {
                Reply::Rows(names, _) | Reply::Then(names, _) => out.extend(columns(names)),
                _ => out.extend(message(b'n', b"")),
            },
            b'B' if !skip => {
                let values = bound(&body);
                let shown: Vec<&str> = values
                    .iter()
                    .map(|v| v.as_deref().unwrap_or("NULL"))
                    .collect();
                say(if shown.is_empty() {
                    sql.clone()
                } else {
                    format!("{sql} <- {}", shown.join(", "))
                });
                reply = answer(&sql, &values);
                out.extend(message(b'2', b""));
            }
            b'E' if !skip => match &reply {
                Reply::Rows(_, rows) => {
                    let most = length(&body[body.len() - 4..]);
                    let most = if most == 0 { rows.len() } else { most };
                    for cells in rows.iter().take(most) {
                        out.extend(row(cells));
                    }
                    if rows.len() > most {
                        out.extend(message(b's', b""));
                    } else {
                        out.extend(message(b'C', format!("SELECT {}\0", rows.len()).as_bytes()));
                    }
                }
                Reply::Done(tag) => out.extend(message(b'C', format!("{tag}\0").as_bytes())),
                Reply::Refuse(code, text, detail) => {
                    out.extend(refusal(code, text, detail));
                    state = b'E';
                    skip = true;
                }
                Reply::Then(_, bytes) => {
                    let _ = stream.write_all(bytes);
                    let _ = read(&mut stream, 1 << 24);
                    return Some(());
                }
                _ => return Some(()),
            },
            b'S' => out.extend(ready(state)),
            b'X' => {
                say("terminate".to_string());
                return Some(());
            }
            _ => {}
        }
        stream.write_all(&out).ok()?;
    }
}

/// The values of a `Bind`, all of them as text.
fn bound(body: &[u8]) -> Vec<Option<String>> {
    // The portal, the statement, and no formats.
    let mut at = 4;
    let count = u16::from_be_bytes([body[at], body[at + 1]]);
    at += 2;
    (0..count)
        .map(|_| {
            let len = u32::from_be_bytes(body[at..at + 4].try_into().unwrap());
            at += 4;
            (len != u32::MAX).then(|| {
                at += len as usize;
                String::from_utf8(body[at - len as usize..at].to_vec()).unwrap()
            })
        })
        .collect()
}
