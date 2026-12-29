//! PostgreSQL's protocol, version 3, over a TCP connection or a Unix
//! socket: the start of a session, one statement at a time through the
//! extended protocol, and the few statements of a transaction.
//!
//! What a server sends is read as data from outside. Every length is checked
//! against what is there before anything is taken by it; a message's body is
//! read in pieces as it arrives, so a length nobody backs with bytes takes no
//! memory; a message longer than the caller has room for is not read at all;
//! and whatever does not fit the protocol ends the connection. Every wait has
//! an end: [`Connection::allow`] gives the next exchange its time.

use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use super::{scram, shown, Database, Databases, Place};

/// The longest message read, a row among them: 16 MiB.
pub const MAX_MESSAGE: u64 = 16 << 20;
/// The longest message sent, the values of a statement among them: 64 MiB,
/// as long as a file `read_file` reads.
pub const MAX_SENT: usize = 64 << 20;
/// The most notices and settings a server may send in one exchange.
const MAX_ASIDES: u32 = 10_000;
/// How much of a server's own words a message quotes.
const QUOTED: usize = 300;

/// A socket whose waits can be given an end.
trait Socket: Read + Write + Send {
    fn wait_at_most(&self, time: Duration) -> std::io::Result<()>;
}

impl Socket for TcpStream {
    fn wait_at_most(&self, time: Duration) -> std::io::Result<()> {
        settable(self.set_read_timeout(Some(time)))?;
        settable(self.set_write_timeout(Some(time)))
    }
}

#[cfg(unix)]
impl Socket for std::os::unix::net::UnixStream {
    fn wait_at_most(&self, time: Duration) -> std::io::Result<()> {
        settable(self.set_read_timeout(Some(time)))?;
        settable(self.set_write_timeout(Some(time)))
    }
}

/// macOS sets no timeout on a socket whose other end is gone, and says that
/// the argument is invalid. Nothing waits on such a socket, and what the
/// server said last, why it closed, can still be read from it.
fn settable(set: std::io::Result<()>) -> std::io::Result<()> {
    set.or_else(|err| match err.kind() {
        ErrorKind::InvalidInput => Ok(()),
        _ => Err(err),
    })
}

/// Why an exchange failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The server refused a statement, and the session goes on: the
    /// `SQLSTATE` and the server's one-line message. Its detail, which quotes
    /// the data (`Key (email)=(a@b.c) already exists`), its hint, and its
    /// place in the server's code are left out.
    Refused { code: String, message: String },
    /// The connection cannot be used any more.
    Lost(String),
    /// A row of this many bytes, more than the caller had room for. The
    /// connection cannot be used any more.
    TooLong(u64),
}

type Answer<T> = Result<T, Failure>;

fn lost<T>(what: impl Into<String>) -> Answer<T> {
    Err(Failure::Lost(what.into()))
}

/// What the server sent does not fit the protocol.
fn broken<T>(what: &str) -> Answer<T> {
    lost(format!(
        "the server does not speak PostgreSQL's protocol: {what}"
    ))
}

/// A column of a result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    /// The object id of its type.
    pub type_id: u32,
}

/// A column of a described statement, with where the database has it from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Described {
    pub column: Column,
    /// The object id of the table, or view, and the number of its column.
    /// `None` for a value the query computes.
    pub source: Option<(u32, u16)>,
}

/// What a server says of a statement it read and did not run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Description {
    /// The object ids of the types of its parameters.
    pub parameters: Vec<u32>,
    /// `None` when it returns no rows.
    pub columns: Option<Vec<Described>>,
}

/// Why a server did not take a statement it was only asked to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub code: String,
    pub message: String,
    /// What the server proposes. A statement that did not run has met no
    /// data, so this quotes none: it speaks of the statement's text and of
    /// the names in the catalogue.
    pub hint: Option<String>,
    /// The place in the statement, in characters from 1.
    pub position: Option<u32>,
}

/// The state of the session after an exchange.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Session {
    Idle,
    InTransaction,
    /// In a transaction that a failed statement left good for nothing but
    /// its end.
    Failed,
}

/// The next of what a running statement gives.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// A row, as the server sent it: [`cells`] takes it apart.
    Row(Vec<u8>),
    /// The end: how many rows were returned or changed. `None` when there
    /// are more than were asked for.
    End(Option<u64>),
}

/// One session.
pub struct Connection {
    socket: Box<dyn Socket>,
    /// When the running exchange has to be over.
    until: Instant,
    seconds: u64,
    /// Bytes that arrived and were not read yet.
    held: Vec<u8>,
    at: usize,
    asides: u32,
    /// The server only repeats another one's changes (`in_hot_standby`), and
    /// has no serializable transactions.
    pub standby: bool,
    /// The database keeps its texts in no encoding it knows (`SQL_ASCII`),
    /// so what it counts in one are bytes.
    counts_bytes: bool,
    /// The session of a test (v0.92): it is inside a transaction that is
    /// always rolled back, and those of the program are savepoints in it.
    pub in_test: bool,
}

/// `4` bytes, high one first.
fn number(bytes: &[u8]) -> Option<(i32, &[u8])> {
    let (four, rest) = bytes.split_first_chunk::<4>()?;
    Some((i32::from_be_bytes(*four), rest))
}

fn short(bytes: &[u8]) -> Option<(u16, &[u8])> {
    let (two, rest) = bytes.split_first_chunk::<2>()?;
    Some((u16::from_be_bytes(*two), rest))
}

/// A text that ends in a zero byte.
fn text(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let end = bytes.iter().position(|b| *b == 0)?;
    Some((&bytes[..end], &bytes[end + 1..]))
}

/// The cells of a row of `columns` columns; `None` is `NULL`.
pub fn cells(row: &[u8], columns: usize) -> Option<Vec<Option<&[u8]>>> {
    let (count, mut rest) = short(row)?;
    if usize::from(count) != columns {
        return None;
    }
    let mut cells = Vec::with_capacity(columns);
    for _ in 0..columns {
        let (len, after) = number(rest)?;
        rest = after;
        if len == -1 {
            cells.push(None);
            continue;
        }
        let len = usize::try_from(len).ok()?;
        if len > rest.len() {
            return None;
        }
        let (cell, after) = rest.split_at(len);
        cells.push(Some(cell));
        rest = after;
    }
    rest.is_empty().then_some(cells)
}

/// A message to send.
struct Message(Vec<u8>);

impl Message {
    /// `kind`, and room for the length.
    fn new(kind: u8) -> Message {
        Message(vec![kind, 0, 0, 0, 0])
    }

    fn text(mut self, text: &str) -> Message {
        self.0.extend_from_slice(text.as_bytes());
        self.0.push(0);
        self
    }

    fn short(mut self, n: u16) -> Message {
        self.0.extend_from_slice(&n.to_be_bytes());
        self
    }

    fn number(mut self, n: u32) -> Message {
        self.0.extend_from_slice(&n.to_be_bytes());
        self
    }

    fn bytes(mut self, bytes: &[u8]) -> Message {
        self.0.extend_from_slice(bytes);
        self
    }

    /// The message with its length. Its callers keep it under [`MAX_SENT`].
    fn end(mut self) -> Vec<u8> {
        let len = (self.0.len() - 1) as u32;
        self.0[1..5].copy_from_slice(&len.to_be_bytes());
        self.0
    }
}

/// Have a statement read and described, and nothing more: `Parse` of the
/// statement without a name, `Describe`, `Sync`.
fn to_read(sql: &str, types: &[u32]) -> Vec<u8> {
    let mut parse = Message::new(b'P')
        .text("")
        .text(sql)
        .short(types.len() as u16);
    for id in types {
        parse = parse.number(*id);
    }
    let mut out = parse.end();
    out.extend(Message::new(b'D').bytes(b"S").text("").end());
    out.extend(Message::new(b'S').end());
    out
}

impl Connection {
    /// Connect to `database` and start a session.
    pub fn open(database: &Database, all: &Databases) -> Answer<Connection> {
        let time = all.time();
        let until = Instant::now() + time;
        let mut connection = Connection {
            socket: socket(database, all, until)?,
            until,
            seconds: time.as_secs(),
            held: Vec::new(),
            at: 0,
            asides: 0,
            standby: false,
            counts_bytes: false,
            in_test: false,
        };
        // The start has no kind before its length.
        let mut start = Message::new(0).number(196_608);
        for (key, value) in [
            ("user", database.user.as_str()),
            ("database", database.database.as_str()),
            ("application_name", "sarfar"),
            ("client_encoding", "UTF8"),
            ("DateStyle", "ISO"),
            ("standard_conforming_strings", "on"),
        ] {
            start = start.text(key).text(value);
        }
        let start = start.bytes(&[0]).end();
        connection.send(&start[1..])?;
        connection.prove(database)?;
        // Its settings, the key to cancel a statement with, and the end.
        loop {
            let (kind, body) = connection.receive(MAX_MESSAGE)?;
            match kind {
                b'K' => {}
                b'Z' if session(&body) == Some(Session::Idle) => return Ok(connection),
                b'E' => return Err(refusal(&body, true)),
                _ => return broken("it did not start the session"),
            }
        }
    }

    /// Answer the server's question for a password.
    fn prove(&mut self, database: &Database) -> Answer<()> {
        let mut exchange = None;
        let mut expected: Option<scram::Expected> = None;
        let mut proved = false;
        loop {
            let (kind, body) = self.receive(MAX_MESSAGE)?;
            match kind {
                b'R' => {}
                b'E' => return Err(refusal(&body, true)),
                _ => return broken("it did not ask who is there"),
            }
            let Some((how, rest)) = number(&body) else {
                return broken("it did not ask who is there");
            };
            let secret = || {
                database.secret().ok_or_else(|| {
                    Failure::Lost("the server asks for a password, and the grant names none that could be read: add `?password_file=FILE` or `?password_env=NAME` to it".to_string())
                })
            };
            match how {
                // Good. A server that was given a password and did not show
                // that it knows it may be another one.
                0 if proved || database.password.is_none() => return Ok(()),
                0 => {
                    return lost("the server did not ask for the password the grant names, so it did not show that it is the right one: leave the password out of the grant if this server takes the user without one")
                }
                10 if exchange.is_none() => {
                    // Before anything is said of a password that is not there.
                    secret()?;
                    let mut names = rest;
                    let mut known = false;
                    while let Some((name, after)) = text(names).filter(|(name, _)| !name.is_empty())
                    {
                        known |= name == scram::MECHANISM.as_bytes();
                        names = after;
                    }
                    if !known {
                        return lost("the server takes the password in no way SARFAR knows, which is SCRAM-SHA-256");
                    }
                    let started = scram::Exchange::start();
                    let first = started.first();
                    self.send(
                        &Message::new(b'p')
                            .text(scram::MECHANISM)
                            .number(first.len() as u32)
                            .bytes(first.as_bytes())
                            .end(),
                    )?;
                    exchange = Some(started);
                }
                11 if expected.is_none() => {
                    let (Some(exchange), Ok(server)) = (&exchange, std::str::from_utf8(rest)) else {
                        return broken("it answered a question nobody asked");
                    };
                    let (last, wanted) = exchange
                        .prove(server, &secret()?.0)
                        .map_err(|why| Failure::Lost(format!("the server was not given the password: {why}")))?;
                    self.send(&Message::new(b'p').bytes(last.as_bytes()).end())?;
                    expected = Some(wanted);
                }
                12 if !proved => {
                    let last = std::str::from_utf8(rest).unwrap_or_default();
                    if !expected.as_ref().is_some_and(|wanted| wanted.met_by(last)) {
                        return lost("the server did not show that it knows the password: it is not the one the grant means, or something is in between");
                    }
                    proved = true;
                }
                3 => return lost("the server asks for the password in plain text, which SARFAR does not send: let it take SCRAM-SHA-256 (`scram-sha-256` in `pg_hba.conf`)"),
                5 => return lost("the server asks for the password as MD5, which is broken, and SARFAR does not send it: store the password again with `password_encryption = 'scram-sha-256'`, and write `scram-sha-256` in `pg_hba.conf`"),
                _ => return lost("the server asks for a proof of who is there that SARFAR does not know: it knows SCRAM-SHA-256, and a user the server takes without a password"),
            }
        }
    }

    /// Give the next exchange its time, and the second in which the server's
    /// own timeout, set to the same, can still be told from a dead server.
    pub fn allow(&mut self, time: Duration) {
        self.until = Instant::now() + time + Duration::from_secs(1);
        self.seconds = time.as_secs();
        self.asides = 0;
    }

    /// Run `sql`, statements of SARFAR's own without parameters or rows, and
    /// give the tag of the last one and the session's state.
    pub fn simple(&mut self, sql: &str) -> Answer<(String, Session)> {
        self.send(&Message::new(b'Q').text(sql).end())?;
        self.simple_answer()
    }

    fn simple_answer(&mut self) -> Answer<(String, Session)> {
        let mut last = String::new();
        let mut refused = None;
        loop {
            let (kind, body) = self.receive(MAX_MESSAGE)?;
            match kind {
                b'C' => last = tag(&body),
                b'E' if refused.is_none() => refused = Some(refused_only(&body)?),
                b'Z' => {
                    return match (refused, session(&body)) {
                        (Some(refused), _) => Err(refused),
                        (None, Some(session)) => Ok((last, session)),
                        (None, None) => broken("a state it does not have"),
                    }
                }
                _ => return broken("an answer to another question"),
            }
        }
    }

    /// Have the server read `sql`, a statement whose parameters have the
    /// types `types`, after `begin` when there is one. Gives the columns of
    /// its rows, `None` when it returns none. Nothing of it ran.
    pub fn prepare(
        &mut self,
        begin: Option<&str>,
        sql: &str,
        types: &[u32],
    ) -> Answer<Option<Vec<Column>>> {
        let mut out = Vec::new();
        if let Some(begin) = begin {
            out.extend(Message::new(b'Q').text(begin).end());
        }
        out.extend(to_read(sql, types));
        self.send(&out)?;
        let begun = match begin {
            Some(_) => self.simple_answer().map(Some),
            None => Ok(None),
        };
        // Both answers are read, so that the session can go on.
        if let Err(Failure::Lost(why)) = begun {
            return lost(why);
        }
        let mut columns = None;
        let mut described = false;
        let mut refused = None;
        let state = loop {
            let (kind, body) = self.receive(MAX_MESSAGE)?;
            match kind {
                b'1' => {}
                b't' => match short(&body) {
                    Some((count, _)) if usize::from(count) == types.len() => {}
                    _ => return broken("another number of parameters than the statement has"),
                },
                b'T' => {
                    described = true;
                    columns = match described_columns(&body) {
                        Some(columns) => Some(columns),
                        None => return broken("columns it does not describe"),
                    };
                }
                b'n' => described = true,
                b'E' if refused.is_none() => refused = Some(refused_only(&body)?),
                b'Z' => break session(&body),
                _ => return broken("an answer to another question"),
            }
        };
        match (begun, refused, state) {
            (Err(refused), ..) | (_, Some(refused), _) => Err(refused),
            (Ok(_), None, Some(Session::InTransaction)) if described => Ok(columns),
            _ => broken("a statement outside its transaction"),
        }
    }

    /// Have the server read `sql` and say what it takes and gives, in the
    /// open transaction. `types` are the types of its parameters, 0 for one
    /// the server is to find out. No portal is made of the statement and
    /// nothing is executed: `Parse`, `Describe`, `Sync`.
    pub fn describe(&mut self, sql: &str, types: &[u32]) -> Answer<Result<Description, Refusal>> {
        self.send(&to_read(sql, types))?;
        let mut parameters = None;
        let mut columns = None;
        let mut refused = None;
        let state = loop {
            let (kind, body) = self.receive(MAX_MESSAGE)?;
            match kind {
                b'1' => {}
                b't' if parameters.is_none() => match described_parameters(&body) {
                    Some(ids) => parameters = Some(ids),
                    None => return broken("parameters it does not describe"),
                },
                b'T' if columns.is_none() => match columns_with_source(&body) {
                    Some(found) => columns = Some(Some(found)),
                    None => return broken("columns it does not describe"),
                },
                b'n' if columns.is_none() => columns = Some(None),
                b'E' if refused.is_none() => refused = Some(refused_reading(&body)?),
                b'Z' => break session(&body),
                _ => return broken("an answer to another question"),
            }
        };
        match (refused, state, parameters, columns) {
            (Some(mut refused), Some(Session::Failed), ..) => {
                if self.counts_bytes {
                    refused.position = refused.position.and_then(|at| characters(sql, at));
                }
                Ok(Err(refused))
            }
            (None, Some(Session::InTransaction), Some(parameters), Some(columns)) => {
                Ok(Ok(Description {
                    parameters,
                    columns,
                }))
            }
            _ => broken("a statement outside its transaction"),
        }
    }

    /// Run the statement [`Connection::prepare`] read, with the values
    /// `values` in the text form of their types, and ask for at most `most`
    /// rows (0: all). [`Connection::next`] gives them.
    pub fn run(&mut self, values: &[Option<String>], most: u32) -> Answer<()> {
        let mut bind = Message::new(b'B')
            .text("")
            .text("")
            // Every value, and every column, as text.
            .short(0)
            .short(values.len() as u16);
        for value in values {
            bind = match value {
                Some(value) => bind.number(value.len() as u32).bytes(value.as_bytes()),
                None => bind.number(u32::MAX),
            };
        }
        let mut out = bind.short(0).end();
        out.extend(Message::new(b'E').text("").number(most).end());
        out.extend(Message::new(b'S').end());
        self.send(&out)
    }

    /// The next row of the running statement, no longer than `most` bytes,
    /// or its end. After [`Next::End`] and [`Failure::Refused`] the
    /// statement is over.
    pub fn next(&mut self, most: u64) -> Answer<Next> {
        let mut end: Option<Answer<Option<u64>>> = None;
        loop {
            let (kind, body) = self.receive(most.min(MAX_MESSAGE))?;
            match kind {
                b'2' if end.is_none() => {}
                b'D' if end.is_none() => return Ok(Next::Row(body)),
                b'C' if end.is_none() => {
                    let tag = tag(&body);
                    let count = tag.rsplit(' ').next().and_then(|n| n.parse().ok());
                    match count {
                        Some(count) => end = Some(Ok(Some(count))),
                        None => return broken("the end of another statement"),
                    }
                }
                // More rows than were asked for.
                b's' if end.is_none() => end = Some(Ok(None)),
                b'E' if !matches!(end, Some(Err(_))) => end = Some(Err(refused_only(&body)?)),
                b'Z' => {
                    return match (end, session(&body)) {
                        (Some(Err(refused)), _) => Err(refused),
                        (Some(Ok(count)), Some(Session::InTransaction)) => Ok(Next::End(count)),
                        _ => broken("a statement that ended its transaction"),
                    }
                }
                _ => return broken("an answer to another question"),
            }
        }
    }

    /// Read the running statement to its end, however it ends, and keep
    /// nothing of it.
    pub fn finish(&mut self) -> Answer<()> {
        loop {
            match self.next(MAX_MESSAGE) {
                Ok(Next::Row(_)) => {}
                Ok(Next::End(_)) | Err(Failure::Refused { .. }) => return Ok(()),
                Err(failure) => return Err(failure),
            }
        }
    }

    /// Say goodbye. The server ends the session, and rolls back what is open,
    /// whether it hears this or not.
    pub fn close(mut self) {
        self.allow(Duration::from_secs(1));
        let _ = self.send(&Message::new(b'X').end());
    }

    /// How long the exchange may still wait.
    fn left(&self) -> Answer<Duration> {
        match self.until.checked_duration_since(Instant::now()) {
            Some(left) if !left.is_zero() => Ok(left),
            _ => lost(format!(
                "the server took more than {} (`--db-seconds`)",
                if self.seconds == 1 {
                    "1 second".to_string()
                } else {
                    format!("{} seconds", self.seconds)
                }
            )),
        }
    }

    fn send(&mut self, mut bytes: &[u8]) -> Answer<()> {
        while !bytes.is_empty() {
            let left = self.left()?;
            let sent = self
                .socket
                .wait_at_most(left)
                .and_then(|()| self.socket.write(bytes));
            match sent {
                Ok(0) => return lost("the connection was closed"),
                Ok(sent) => bytes = &bytes[sent..],
                Err(err) => self.waited(&err)?,
            }
        }
        Ok(())
    }

    /// `Ok` when the wait that ended in `err` may go on.
    fn waited(&self, err: &std::io::Error) -> Answer<()> {
        match err.kind() {
            ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted => {
                self.left().map(|_| ())
            }
            _ => lost(format!("the connection broke: {err}")),
        }
    }

    /// `count` bytes, which `out` grows by as they arrive.
    fn take(&mut self, count: usize, out: &mut Vec<u8>) -> Answer<()> {
        let mut missing = count;
        while missing > 0 {
            if self.at == self.held.len() {
                self.held.resize(32 * 1024, 0);
                self.at = self.held.len();
                let left = self.left()?;
                let read = self
                    .socket
                    .wait_at_most(left)
                    .and_then(|()| self.socket.read(&mut self.held));
                match read {
                    Ok(0) => return lost("the server closed the connection"),
                    Ok(read) => {
                        self.held.truncate(read);
                        self.at = 0;
                    }
                    Err(err) => {
                        self.waited(&err)?;
                        continue;
                    }
                }
            }
            let piece = missing.min(self.held.len() - self.at);
            out.extend_from_slice(&self.held[self.at..self.at + piece]);
            self.at += piece;
            missing -= piece;
        }
        Ok(())
    }

    /// The next message that is an answer: its kind and its body, no longer
    /// than `most` bytes. Notices, which can quote data, are dropped, and of
    /// the settings only what [`Connection::standby`] needs is kept.
    fn receive(&mut self, most: u64) -> Answer<(u8, Vec<u8>)> {
        loop {
            let mut head = Vec::with_capacity(5);
            self.take(5, &mut head)?;
            let kind = head[0];
            let len = match number(&head[1..]) {
                Some((len, _)) if len >= 4 => (len - 4) as u64,
                _ => return broken("a message shorter than its own length"),
            };
            // Whatever is no row is short, however little room there is.
            if kind == b'D' && len > most {
                return Err(Failure::TooLong(len));
            }
            if len > MAX_MESSAGE {
                return broken(&format!("a message of {len} bytes that is no row"));
            }
            let mut body = Vec::new();
            self.take(len as usize, &mut body)?;
            match kind {
                b'N' | b'A' => {}
                b'S' => {
                    let setting = text(&body).and_then(|(key, rest)| Some((key, text(rest)?.0)));
                    match setting {
                        Some((b"in_hot_standby", value)) => self.standby = value == b"on",
                        Some((b"server_encoding", value)) => {
                            self.counts_bytes = value == b"SQL_ASCII";
                        }
                        // Set at the start of the session. A statement can
                        // change them for the session (`set_config`), and
                        // texts would then be stored and read wrong without
                        // a word, or a literal mean something else than the
                        // checker read in it.
                        Some((b"client_encoding", value)) if value != b"UTF8" => {
                            return lost("the session was set to another `client_encoding` than UTF8, in which every text is sent and read")
                        }
                        Some((b"standard_conforming_strings", value)) if value != b"on" => {
                            return lost("the session was set to read a backslash in a string of SQL as no character of its own (`standard_conforming_strings`)")
                        }
                        _ => {}
                    }
                }
                _ => return Ok((kind, body)),
            }
            self.asides += 1;
            if self.asides > MAX_ASIDES {
                return broken("notices without an end");
            }
        }
    }
}

/// The place in characters, from 1, of the byte `at` of `sql`, from 1.
fn characters(sql: &str, at: u32) -> Option<u32> {
    let before = sql.get(..(at as usize).checked_sub(1)?)?;
    u32::try_from(before.chars().count() + 1).ok()
}

/// The state in a `ReadyForQuery`.
fn session(body: &[u8]) -> Option<Session> {
    match body {
        b"I" => Some(Session::Idle),
        b"T" => Some(Session::InTransaction),
        b"E" => Some(Session::Failed),
        _ => None,
    }
}

/// The tag a statement ends with, `INSERT 0 3`.
fn tag(body: &[u8]) -> String {
    let tag = text(body).map_or(&b""[..], |(tag, _)| tag);
    shown(&String::from_utf8_lossy(tag), 64)
}

/// The columns of a `RowDescription`.
fn described_columns(body: &[u8]) -> Option<Vec<Column>> {
    let columns = columns_with_source(body)?;
    Some(columns.into_iter().map(|c| c.column).collect())
}

/// The columns of a `RowDescription`, each with the table it is from.
fn columns_with_source(body: &[u8]) -> Option<Vec<Described>> {
    let (count, mut rest) = short(body)?;
    let mut columns = Vec::new();
    for _ in 0..count {
        let (name, after) = text(rest)?;
        // The table and its column, the type, its size and modifier, and the
        // format, which is text (0) as nobody asked for another.
        let (table, after) = number(after)?;
        let (attribute, after) = short(after)?;
        let (id, after) = number(after)?;
        let (_, after) = short(after)?;
        let (_, after) = number(after)?;
        let (format, after) = short(after)?;
        if format != 0 {
            return None;
        }
        columns.push(Described {
            column: Column {
                name: String::from_utf8(name.to_vec()).ok()?,
                type_id: id as u32,
            },
            source: (table != 0 && attribute != 0).then_some((table as u32, attribute)),
        });
        rest = after;
    }
    rest.is_empty().then_some(columns)
}

/// The types in a `ParameterDescription`.
fn described_parameters(body: &[u8]) -> Option<Vec<u32>> {
    let (count, mut rest) = short(body)?;
    let mut ids = Vec::new();
    for _ in 0..count {
        let (id, after) = number(rest)?;
        ids.push(id as u32);
        rest = after;
    }
    rest.is_empty().then_some(ids)
}

/// What an `ErrorResponse` says: its code and its message, and none of the
/// fields that quote data. `ends` for one that ends the session.
fn refusal(body: &[u8], ends: bool) -> Failure {
    let (mut code, mut message, mut severity) = (String::new(), String::new(), &b""[..]);
    let mut rest = body;
    while let Some((&kind, after)) = rest.split_first() {
        let Some((value, after)) = text(after).filter(|_| kind != 0) else {
            break;
        };
        match kind {
            b'C' => code = String::from_utf8_lossy(value).into_owned(),
            b'M' => message = shown(&String::from_utf8_lossy(value), QUOTED),
            b'V' => severity = value,
            _ => {}
        }
        rest = after;
    }
    let is_code = code.len() == 5
        && code
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase());
    if !is_code {
        code = "XX000".to_string();
    }
    if ends || matches!(severity, b"FATAL" | b"PANIC") {
        Failure::Lost(format!("SQLSTATE {code}: {message}"))
    } else {
        Failure::Refused { code, message }
    }
}

/// The refusal in an `ErrorResponse`, after which the session goes on. One
/// that ends the session is an `Err` at once, with what the server said:
/// nothing but the end of the connection follows it.
fn refused_only(body: &[u8]) -> Answer<Failure> {
    match refusal(body, false) {
        ended @ Failure::Lost(_) => Err(ended),
        refused => Ok(refused),
    }
}

/// The refusal of a statement that was only read, with the server's hint and
/// the place in the text. One that ends the session is an `Err`.
fn refused_reading(body: &[u8]) -> Answer<Refusal> {
    let (code, message) = match refused_only(body)? {
        Failure::Refused { code, message } => (code, message),
        ended => return Err(ended),
    };
    let (mut hint, mut position) = (None, None);
    let mut rest = body;
    while let Some((&kind, after)) = rest.split_first() {
        let Some((value, after)) = text(after).filter(|_| kind != 0) else {
            break;
        };
        match kind {
            b'H' => hint = Some(shown(&String::from_utf8_lossy(value), QUOTED)),
            b'P' => {
                position = std::str::from_utf8(value)
                    .ok()
                    .and_then(|digits| digits.parse().ok())
            }
            _ => {}
        }
        rest = after;
    }
    Ok(Refusal {
        code,
        message,
        hint: hint.filter(|hint| !hint.is_empty()),
        position,
    })
}

/// What `work` gives within `time`, else `None`. The standard library looks a
/// name up and connects to a Unix socket without an end to the wait, which a
/// server that takes no connections, or no name server, makes a wait for
/// ever. So a thread does it, which is left behind when it takes too long:
/// what it gets then is closed at once.
pub(super) fn within<T: Send + 'static>(
    time: Duration,
    work: impl FnOnce() -> std::io::Result<T> + Send + 'static,
) -> Option<std::io::Result<T>> {
    let (done, answer) = std::sync::mpsc::channel();
    let started = std::thread::Builder::new()
        .name("database".to_string())
        .spawn(move || {
            let _ = done.send(work());
        });
    match started {
        Ok(_) => answer.recv_timeout(time).ok(),
        Err(err) => Some(Err(err)),
    }
}

/// Connect to where `database` is.
fn socket(database: &Database, all: &Databases, until: Instant) -> Answer<Box<dyn Socket>> {
    let late = || {
        Failure::Lost(format!(
            "no server answered within {} seconds (`--db-seconds`)",
            all.time().as_secs()
        ))
    };
    let left = || {
        until
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
            .ok_or_else(late)
    };
    let host = match &database.place {
        Place::Tcp { host, .. } => host,
        #[cfg(unix)]
        Place::Unix { dir, port } => {
            let path = dir.join(format!(".s.PGSQL.{port}"));
            let connected = match all.connect {
                Some(direct) => match (direct.0)(&path, left()?) {
                    Err(err) if err.kind() == ErrorKind::TimedOut => None,
                    done => Some(done),
                },
                None => within(left()?, move || {
                    std::os::unix::net::UnixStream::connect(path)
                }),
            };
            return match connected.ok_or_else(late)? {
                Ok(socket) => Ok(Box::new(socket)),
                Err(err) => lost(format!("no server at the granted Unix socket: {err}")),
            };
        }
        #[cfg(not(unix))]
        Place::Unix { .. } => return lost("this platform has no Unix sockets"),
    };
    let found = match database.addresses(left()?).ok_or_else(late)? {
        Ok(found) => found,
        Err(err) => return lost(format!("the granted host was not found: {err}")),
    };
    let mut why = "the granted host has no address".to_string();
    for address in found {
        // Asked of the address that is used, not of the name: `localhost`
        // stands for whatever this machine says it does.
        if !address.ip().to_canonical().is_loopback() && !all.plain_to(host) {
            why = "the granted host is not this machine, and nothing is sent to another one in plain text without `--db-plain-host`".to_string();
            continue;
        }
        match TcpStream::connect_timeout(&address, left()?) {
            Ok(socket) => {
                let _ = socket.set_nodelay(true);
                return Ok(Box::new(socket));
            }
            Err(err) => why = format!("no server at the granted address: {err}"),
        }
    }
    lost(why)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_without_an_end_of_its_own_ends_in_time() {
        // As the connection to a Unix socket whose server takes nobody.
        let (_open, closed) = std::sync::mpsc::channel::<()>();
        let started = Instant::now();
        let never = within(Duration::from_millis(50), move || {
            let _ = closed.recv();
            Ok(1)
        });
        assert!(never.is_none());
        assert!(started.elapsed() < Duration::from_secs(30));
        let found = within(Duration::from_secs(60), || Ok(1));
        assert_eq!(found.unwrap().unwrap(), 1);
    }

    #[test]
    fn a_socket_that_takes_no_timeout_can_still_be_read() {
        let of = |kind: ErrorKind| settable(Err(kind.into())).map_err(|err| err.kind());
        assert_eq!(of(ErrorKind::InvalidInput), Ok(()));
        assert_eq!(of(ErrorKind::NotConnected), Err(ErrorKind::NotConnected));
    }
}
