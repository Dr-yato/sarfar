//! Databases: which ones a run may use, and what is needed to speak to
//! them (`docs/databases.md`).
//!
//! A database is granted by name by the person who runs the program,
//! `--allow-db-read shop=postgres://reader@localhost/shop`, and the program
//! only ever says the name. This module holds the grant ([`Database`]) and
//! where its password comes from; [`sql`] reads the text of a statement
//! when the program is checked; [`wire`] speaks PostgreSQL's protocol,
//! version 3, over a socket, with [`scram`] to prove the password; and
//! [`rows`] turns what comes back into the type the program names. Nothing
//! here knows the interpreter: `interpreter/db.rs` joins the two. [`check`]
//! asks a database about the statements of a program that does not run.

use std::io::Read as _;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs as _};
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::paths::{withhold, withhold_bytes, withhold_environments, Withheld};

pub mod check;
pub mod rows;
pub mod scram;
pub mod sql;
pub mod wire;

/// The seconds a connection, and each statement, may take when nobody says
/// otherwise (`--db-seconds`).
pub const DEFAULT_SECONDS: u64 = 30;
/// The most seconds `--db-seconds` takes: a day. PostgreSQL's own timeout
/// counts milliseconds in 32 bits.
pub const MAX_SECONDS: u64 = 86_400;
/// The port of a grant that names none.
const DEFAULT_PORT: u16 = 5432;
/// The most characters of a password.
const MAX_PASSWORD: usize = 1024;
/// The fewest characters of a password that is withheld wherever it stands
/// in a file. A shorter one is likelier to be a word, which would withhold
/// files by chance (`postgres`), and could be found out by a program that
/// writes files of guesses and sees which of them it cannot read.
const SOUGHT_PASSWORD: usize = 16;

/// The databases a run may use. The default grants none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Databases {
    pub granted: Vec<Database>,
    /// `--db-seconds`: how long connecting, and then each statement, may
    /// take. `None`: [`DEFAULT_SECONDS`].
    pub seconds: Option<u64>,
    /// `--db-plain-host`: the hosts besides this machine that the program's
    /// data, and the proof of the password, may cross the network to in
    /// plain text.
    pub plain_hosts: Vec<String>,
    /// The environment variables with a password, each with the name of its
    /// database: of every grant of the command, also of one that a program
    /// does not declare and so is not given (`capabilities::grant`).
    variables: Vec<(String, String)>,
    /// The databases that a program under test declares with `db_write` and
    /// was not given (v0.92), for the flag that a stopped test names.
    #[serde(skip)]
    pub(crate) wanted: Vec<String>,
    /// How a server on a Unix socket is reached inside the sandbox.
    #[cfg(unix)]
    #[serde(skip)]
    connect: Option<Connector>,
}

/// Connect to the Unix socket at a path, and give up after a time
/// (`ErrorKind::TimedOut`), without a thread: inside the sandbox (v0.88)
/// none can be started.
#[cfg(unix)]
pub type ConnectUnix =
    fn(&std::path::Path, std::time::Duration) -> std::io::Result<std::os::unix::net::UnixStream>;

/// The way to connect says nothing about which databases are granted.
#[cfg(unix)]
#[derive(Debug, Clone, Copy)]
struct Connector(ConnectUnix);

#[cfg(unix)]
impl PartialEq for Connector {
    fn eq(&self, _: &Connector) -> bool {
        true
    }
}

#[cfg(unix)]
impl Eq for Connector {}

/// One granted database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Database {
    /// What the program calls it.
    pub name: String,
    /// `--allow-db-write`: read and write. Else every transaction is
    /// `READ ONLY`, which the database enforces.
    pub writes: bool,
    pub place: Place,
    pub user: String,
    /// What the server calls it.
    pub database: String,
    pub password: Option<PasswordFrom>,
    /// The password, once it was read ([`Databases::prepare`]).
    #[serde(skip)]
    secret: Option<Password>,
    /// The addresses of the server, or why there are none, when they were
    /// asked for before the first connection ([`Databases::locate`]).
    #[serde(skip)]
    pub(crate) located: Option<Result<Vec<SocketAddr>, String>>,
}

/// Where a database's server is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    Tcp {
        host: String,
        port: u16,
    },
    /// A Unix socket: `DIR/.s.PGSQL.PORT`.
    Unix {
        dir: PathBuf,
        port: u16,
    },
}

/// Where the password of a grant is: never in the grant itself, since every
/// process of the machine can read a command line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PasswordFrom {
    File(PathBuf),
    Env(String),
}

/// A password, which nothing here can print.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Password(pub(crate) String);

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<password>")
    }
}

/// Whether `name` can name a database in a grant and in a program: a letter,
/// then letters, digits, and `_`, at most 63 in all.
pub fn is_name(name: &str) -> bool {
    name.len() <= 63
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// The form of a grant, for messages.
const FORM: &str = "NAME=postgres://USER@HOST:PORT/DATABASE";

impl Databases {
    /// Add the grant `NAME=URL` of `flag`. An error never shows the grant:
    /// somebody may have written a password into it.
    pub fn grant(&mut self, flag: &str, text: &str, writes: bool) -> Result<(), String> {
        let database = Database::parse(text, writes).map_err(|why| format!("`{flag}`: {why}"))?;
        if self.named(&database.name).is_some() {
            return Err(format!(
                "`{flag}`: the database `{}` is granted twice; grant it once, with `--allow-db-write` when the program writes to it too",
                database.name
            ));
        }
        if let Some(PasswordFrom::Env(variable)) = &database.password {
            self.variables
                .push((variable.clone(), database.name.clone()));
        }
        self.granted.push(database);
        Ok(())
    }

    /// The database a program calls `name`.
    pub fn named(&self, name: &str) -> Option<&Database> {
        self.granted.iter().find(|database| database.name == name)
    }

    /// The time connecting, and then each statement, may take.
    pub fn time(&self) -> std::time::Duration {
        std::time::Duration::from_secs(
            self.seconds
                .unwrap_or(DEFAULT_SECONDS)
                .clamp(1, MAX_SECONDS),
        )
    }

    /// Whether what is sent to `host` may cross a network as it is.
    pub fn plain_to(&self, host: &str) -> bool {
        self.plain_hosts
            .iter()
            .any(|plain| plain.eq_ignore_ascii_case(host))
    }

    /// Refuse, before anything runs, a grant whose server is not on this
    /// machine and was not named with `--db-plain-host`: there is no TLS.
    pub fn check_hosts(&self) -> Result<(), String> {
        for database in &self.granted {
            let Place::Tcp { host, .. } = &database.place else {
                continue;
            };
            let here = host.eq_ignore_ascii_case("localhost")
                || host
                    .parse::<IpAddr>()
                    .is_ok_and(|ip| ip.to_canonical().is_loopback());
            if !here && !self.plain_to(host) {
                return Err(format!(
                    "the server of the database `{}` is at `{host}`, which is not this machine, and SARFAR has no TLS: everything the program sends and reads would cross the network in plain text. Reach the server through a tunnel that ends on this machine (`ssh -L`, `stunnel`), or, on a network you trust, say so with `--db-plain-host {host}`",
                    database.name
                ));
            }
        }
        Ok(())
    }

    /// Read every password and withhold it, and where it came from, from
    /// every program this process runs: no file that holds it is read for
    /// one, and `env` refuses the variable. An error names the database and
    /// the source of its password, and nothing of what it holds. It is the
    /// first one: a password that cannot be read leaves no other unread, and
    /// none that is not withheld.
    pub fn prepare(&mut self) -> Result<(), String> {
        let mut first = Ok(());
        for database in &mut self.granted {
            first = first.and(database.prepare());
        }
        first
    }

    /// Look up the name of every server now, and keep the answers: inside
    /// the sandbox (v0.88) neither `/etc/hosts` nor a name server is there.
    ///
    /// `connect` is how to reach one on a Unix socket from there.
    pub(crate) fn locate(&mut self, #[cfg(unix)] connect: Option<ConnectUnix>) {
        #[cfg(unix)]
        {
            self.connect = connect.map(Connector);
        }
        // For all of them together: nothing of the program ran yet, and it
        // may need none of them.
        let time = self.time();
        let since = std::time::Instant::now();
        for database in &mut self.granted {
            let left = time.saturating_sub(since.elapsed());
            let found = match database.addresses(left) {
                Some(found) => found.map_err(|err| err.to_string()),
                None => Err(format!("no answer within {} seconds", time.as_secs())),
            };
            database.located = Some(found);
        }
    }

    /// The database whose password is in the environment variable `name`,
    /// which no program may read, whatever the run grants and whatever the
    /// program declares.
    pub fn password_variable(&self, name: &str) -> Option<&str> {
        self.variables
            .iter()
            .find(|(variable, _)| crate::run_options::same_env_name(variable, name, cfg!(windows)))
            .map(|(_, database)| database.as_str())
    }
}

fn read_password_file(file: &std::path::Path) -> Result<Vec<u8>, String> {
    // Not a pipe or a device, which could wait for ever.
    let meta = std::fs::metadata(file).map_err(|err| err.to_string())?;
    if !meta.is_file() {
        return Err("it is not a regular file".to_string());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(file)
        .and_then(|open| open.take(MAX_PASSWORD as u64 + 3).read_to_end(&mut bytes))
        .map_err(|err| err.to_string())?;
    Ok(bytes)
}

impl Database {
    pub(crate) fn secret(&self) -> Option<&Password> {
        self.secret.as_ref()
    }

    /// The addresses of the server: those [`Databases::locate`] found, else
    /// looked up now, for at most `time`. None for a Unix socket. The outer
    /// `None`: it took longer.
    fn addresses(&self, time: std::time::Duration) -> Option<std::io::Result<Vec<SocketAddr>>> {
        match (&self.located, &self.place) {
            (Some(located), _) => Some(located.clone().map_err(std::io::Error::other)),
            (None, Place::Unix { .. }) => Some(Ok(Vec::new())),
            (None, Place::Tcp { host, port }) => {
                let (host, port) = (host.clone(), *port);
                wire::within(time, move || {
                    Ok((host.as_str(), port).to_socket_addrs()?.collect())
                })
            }
        }
    }

    /// See [`Databases::prepare`].
    fn prepare(&mut self) -> Result<(), String> {
        let Some(from) = &self.password else {
            return Ok(());
        };
        let of = format!("the password of the database `{}`", self.name);
        let text = match from {
            PasswordFrom::File(file) => {
                // Whatever it holds: it was meant as a password.
                withhold(file, Withheld::Password);
                let shown = file.display();
                let bytes = read_password_file(file)
                    .map_err(|why| format!("cannot read {of} from `{shown}`: {why}"))?;
                String::from_utf8(bytes).map_err(|_| format!("{of}, in `{shown}`, is not text"))?
            }
            PasswordFrom::Env(name) => {
                let value = std::env::var(name).map_err(|_| {
                    format!("cannot read {of}: the environment variable `{name}` is not set, or is not text")
                })?;
                withhold_environments();
                value
            }
        };
        let text = text.strip_suffix('\n').unwrap_or(&text);
        let text = text.strip_suffix('\r').unwrap_or(text);
        if text.is_empty() || text.len() > MAX_PASSWORD {
            return Err(format!(
                "{of} is empty, or longer than {MAX_PASSWORD} characters"
            ));
        }
        // SASLprep (RFC 4013), which a password goes through before it is
        // hashed, changes nothing of these characters. Any others would
        // need its tables.
        if !text.bytes().all(|b| (b' '..=b'~').contains(&b)) {
            return Err(format!("{of} has a character that is not printable ASCII, which SARFAR does not support in a password"));
        }
        if text.len() >= SOUGHT_PASSWORD {
            withhold_bytes(&Arc::from(text.as_bytes()), Withheld::Password);
        }
        self.secret = Some(Password(text.to_string()));
        Ok(())
    }

    /// `NAME=postgres://USER@HOST[:PORT]/DATABASE[?password_file=FILE]`,
    /// with `password_env=NAME` in place of `password_file`, and
    /// `host=DIR` and no HOST for a Unix socket. Strict: nothing is
    /// guessed, and whatever is not in this form is an error.
    fn parse(text: &str, writes: bool) -> Result<Database, String> {
        let (name, url) = text
            .split_once('=')
            .ok_or_else(|| format!("a database is granted as `{FORM}`"))?;
        if !is_name(name) {
            return Err(format!(
                "the name of a database, before the first `=`, is a letter followed by letters, digits, and `_`: `{FORM}`"
            ));
        }
        let of = |what: &str| format!("the address of the database `{name}` {what}: `{FORM}`");
        let rest = url
            .strip_prefix("postgres://")
            .or_else(|| url.strip_prefix("postgresql://"))
            .ok_or_else(|| of("starts with `postgres://`"))?;
        if rest.contains('#') || rest.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(of(
                "holds a `#`, a space, or a control character: write such a character as `%` and its two hexadecimal digits",
            ));
        }
        let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
        let (authority, database) = rest
            .split_once('/')
            .ok_or_else(|| of("names the database after a `/`"))?;
        let (user, host) = authority
            .rsplit_once('@')
            .ok_or_else(|| of("names the user before an `@`"))?;
        if user.contains(':') {
            return Err(format!(
                "the address of the database `{name}` holds a password, and every process of this machine can read a command line. Leave it out, and name where it is: `?password_file=FILE` or `?password_env=NAME` at the end of the address"
            ));
        }
        let part = |text: &str, what: &str| {
            decoded(text)
                .filter(|text| !text.is_empty() && !text.contains('\0'))
                .ok_or_else(|| of(&format!("has no {what}, or one that is not written right")))
        };
        let user = part(user, "user")?;
        let database = part(database, "database")?;
        let (mut password, mut socket) = (None, None);
        for pair in query.split('&').filter(|pair| !pair.is_empty()) {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let value = part(value, "value after a `=`")?;
            match key {
                "password_file" | "password_env" if password.is_some() => {
                    return Err(of("says twice where the password is"));
                }
                "password_file" => password = Some(PasswordFrom::File(PathBuf::from(value))),
                "password_env" => {
                    if crate::capabilities::env_name_problem(&value).is_some() {
                        return Err(of("names no environment variable after `password_env=`"));
                    }
                    password = Some(PasswordFrom::Env(value));
                }
                "host" if socket.is_none() => socket = Some(PathBuf::from(value)),
                _ => {
                    return Err(of(
                        "takes `password_file`, `password_env`, and `host` (the directory of a Unix socket) after the `?`, each once",
                    ));
                }
            }
        }
        // `[::1]:5432`, `127.0.0.1:5432`, `localhost`, or nothing.
        let (host, port) = match host.strip_prefix('[') {
            Some(rest) => {
                let (host, port) = rest
                    .split_once(']')
                    .filter(|(host, _)| host.parse::<std::net::Ipv6Addr>().is_ok())
                    .ok_or_else(|| of("has no IPv6 address between `[` and `]`"))?;
                (host, port)
            }
            None => host.split_at(host.find(':').unwrap_or(host.len())),
        };
        let port = match port.strip_prefix(':') {
            None if port.is_empty() => DEFAULT_PORT,
            Some(digits) => digits
                .parse()
                .ok()
                .filter(|&port| port > 0 && digits.bytes().all(|b| b.is_ascii_digit()))
                .ok_or_else(|| of("has no port after the `:`"))?,
            None => return Err(of("has something between the host and the `/`")),
        };
        let place = match (host.is_empty(), socket) {
            (true, Some(dir)) if cfg!(unix) => Place::Unix { dir, port },
            (true, Some(_)) => {
                return Err(of("names a Unix socket, which this platform does not have"))
            }
            (true, None) => return Err(of("names the host after the `@`")),
            (false, Some(_)) => {
                return Err(of("names a host and a Unix socket: leave one of them out"))
            }
            (false, None) => {
                let fits = |b: u8| b.is_ascii_alphanumeric() || b"-._:".contains(&b);
                if !host.bytes().all(fits) {
                    return Err(of("has a host that is no name and no address"));
                }
                Place::Tcp {
                    host: host.to_string(),
                    port,
                }
            }
        };
        Ok(Database {
            name: name.to_string(),
            writes,
            place,
            user,
            database,
            password,
            secret: None,
            located: None,
        })
    }
}

/// `text` with each `%XX` as the byte it stands for. `None` when that is
/// not text.
fn decoded(text: &str) -> Option<String> {
    let mut bytes = text.bytes();
    let mut out = Vec::with_capacity(text.len());
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let mut digit = || (bytes.next()? as char).to_digit(16);
        let (high, low) = (digit()?, digit()?);
        out.push((high * 16 + low) as u8);
    }
    String::from_utf8(out).ok()
}

/// A piece of what a server sent, for a message: at most `most` characters,
/// with `?` in place of any that is not printable or would change how the
/// line reads.
pub(crate) fn shown(text: &str, most: usize) -> String {
    let mut out: String = text
        .chars()
        .take(most)
        .map(|c| if crate::json::unprintable(c) { '?' } else { c })
        .collect();
    if text.chars().nth(most).is_some() {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests;
