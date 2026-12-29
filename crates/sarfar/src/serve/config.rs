//! The command line of `sarfar serve`: everything the person who starts
//! the server decides.

use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sarfarc::db::Databases;
use sarfarc::paths::{withhold, withhold_bytes, Withheld};
use sarfarc::{Access, EnvAccess, RunOptions};

use crate::hard::{self, Hard};
use crate::{http, LimitFlags, Limits};

/// Where the server listens unless told otherwise: this machine only.
const DEFAULT_ADDRESS: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 7370);
/// The largest body (`--max-body`): 1 MiB. `sarfar call` takes 64 MiB;
/// here as many bodies as there are connections may be held at once.
const DEFAULT_MAX_BODY: u64 = 1 << 20;
/// The most connections at once (`--max-connections`).
const DEFAULT_MAX_CONNECTIONS: u64 = 128;
/// The time a request, and then its answer, may take on the wire
/// (`--request-seconds`).
const DEFAULT_REQUEST_SECONDS: u64 = 30;
/// How long a call waits for one of the running ones to end
/// (`--queue-seconds`).
const DEFAULT_QUEUE_SECONDS: u64 = 10;
/// The largest answer of a worker (`--hard-output`): 4 MiB. As many as
/// there are connections may be held at once, for clients that read slowly.
const DEFAULT_ANSWER: u64 = 4 << 20;
/// The most seconds a flag of the server means: more than a century. A
/// time further away is one no clock here can count to.
const MAX_SECONDS: u64 = u32::MAX as u64;
/// The fewest and the most characters of a token.
const TOKEN_CHARS: std::ops::RangeInclusive<usize> = 32..=4096;

/// What the person who starts the server decides.
pub struct Config {
    pub file: String,
    pub address: SocketAddr,
    /// Read messages of the Model Context Protocol from standard input, and
    /// open no port.
    pub stdio: bool,
    pub token_file: Option<PathBuf>,
    pub hosts: Vec<String>,
    pub origins: Vec<String>,
    pub max_body: u64,
    pub max_connections: u64,
    pub max_calls: u64,
    pub ready_workers: u64,
    pub request_seconds: u64,
    pub queue_seconds: u64,
    pub numbers: bool,
    pub private_errors: bool,
    pub read: Access,
    pub write: Access,
    pub env: EnvAccess,
    pub databases: Databases,
    pub approvals: crate::approve::Flags,
    pub limits: Limits,
}

impl Config {
    pub fn read(args: &[String]) -> Result<Config, String> {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get() as u64);
        let mut file = None;
        let mut address = None;
        let mut stdio = false;
        let mut token_file = None;
        let mut no_token = false;
        let mut hosts = Vec::new();
        let mut origins = Vec::new();
        let mut max_body = None;
        let mut numbers = false;
        let mut private_errors = false;
        let mut read = Access::Denied;
        let mut write = Access::Denied;
        let mut env = EnvAccess::Denied;
        let mut databases = Databases::default();
        let mut approvals = crate::approve::Flags::default();
        let mut limits = Limits::default();
        // The flags that take a number above 0, but for the last, which
        // may be 0.
        let mut numbered: [(&str, &str, Option<u64>); 5] = [
            ("--max-connections", "connections", None),
            ("--max-calls", "calls", None),
            ("--request-seconds", "seconds", None),
            ("--queue-seconds", "seconds", None),
            ("--ready-workers", "workers", None),
        ];
        let mut index = 0;
        'args: while index < args.len() {
            let arg = args[index].as_str();
            for (flag, what, slot) in &mut numbered {
                if let Some(value) = crate::flag_value(flag, arg, args, &mut index)? {
                    crate::once(flag, slot.is_some())?;
                    let none = *flag == "--ready-workers" && value == "0";
                    *slot = Some(if none {
                        0
                    } else {
                        crate::positive(flag, &value, what)?
                    });
                    index += 1;
                    continue 'args;
                }
            }
            if let Some(value) = crate::flag_value("--listen", arg, args, &mut index)? {
                crate::once("--listen", address.is_some())?;
                address = Some(listen_address(&value)?);
            } else if let Some(value) = crate::flag_value("--token-file", arg, args, &mut index)? {
                crate::once("--token-file", token_file.is_some())?;
                token_file = Some(PathBuf::from(value));
            } else if arg == "--stdio" {
                crate::once(arg, stdio)?;
                stdio = true;
            } else if arg == "--no-token" {
                crate::once(arg, no_token)?;
                no_token = true;
            } else if let Some(value) = crate::flag_value("--allow-host", arg, args, &mut index)? {
                let name = http::host_name(&value)
                    .filter(|name| !value.contains(':') && name.parse::<IpAddr>().is_err());
                hosts.push(name.ok_or_else(|| {
                    format!("`--allow-host` needs a name without a port, such as `--allow-host api.example.com`, found `{value}` (an address needs no flag)")
                })?);
            } else if let Some(value) = crate::flag_value("--allow-origin", arg, args, &mut index)?
            {
                origins.push(origin(&value).ok_or_else(|| {
                    format!("`--allow-origin` needs a scheme and a host, such as `--allow-origin https://app.example.com`, found `{value}`")
                })?);
            } else if let Some(value) = crate::flag_value("--max-body", arg, args, &mut index)? {
                crate::once("--max-body", max_body.is_some())?;
                let bytes =
                    sarfarc::parse_bytes(&value).map_err(|e| format!("`--max-body`: {e}"))?;
                if bytes > sarfarc::MAX_ARGUMENT_BYTES as u64 {
                    return Err(format!(
                        "`--max-body` is at most {} bytes, the most the arguments of a call may be, found `{value}`",
                        sarfarc::MAX_ARGUMENT_BYTES
                    ));
                }
                max_body = Some(bytes);
            } else if arg == "--numbers" {
                crate::once(arg, numbers)?;
                numbers = true;
            } else if arg == "--private-errors" {
                crate::once(arg, private_errors)?;
                private_errors = true;
            } else if let Some(rest) = arg.strip_prefix("--allow-read") {
                crate::grant(&mut read, rest, "--allow-read")?;
            } else if let Some(rest) = arg.strip_prefix("--allow-write") {
                crate::grant(&mut write, rest, "--allow-write")?;
            } else if let Some(rest) = arg.strip_prefix("--allow-env") {
                crate::grant_env(&mut env, rest)?;
            } else if crate::database_flag(&mut databases, arg, args, &mut index)?
                || approvals.flag(arg, args, &mut index)?
                || limits.flag(arg, args, &mut index, LimitFlags::Run)?
            {
            } else if arg.starts_with('-') {
                return Err(crate::unknown_option(arg));
            } else if file.is_some() {
                return Err(format!("unexpected argument `{arg}`"));
            } else {
                file = Some(arg.to_string());
            }
            index += 1;
        }
        let file = file.ok_or("missing file (`sarfar serve <file>`)")?;
        if stdio {
            // Each says something about who can reach a port, or how a
            // connection is used. Passed over, it would look as if it held.
            let of_the_port = [
                ("--listen", address.is_some()),
                ("--token-file", token_file.is_some()),
                ("--no-token", no_token),
                ("--allow-host", !hosts.is_empty()),
                ("--allow-origin", !origins.is_empty()),
                ("--max-connections", numbered[0].2.is_some()),
                ("--request-seconds", numbered[2].2.is_some()),
            ];
            if let Some((flag, _)) = of_the_port.iter().find(|(_, given)| *given) {
                return Err(format!(
                    "`{flag}` and `--stdio` cannot be used together: with `--stdio` the server opens no port, and answers only the program that started it"
                ));
            }
        }
        let address = address.unwrap_or(DEFAULT_ADDRESS);
        if no_token && token_file.is_some() {
            return Err("`--no-token` and `--token-file` cannot be used together".to_string());
        }
        // Another machine can reach it: only with a token, or because the
        // person said that it needs none.
        if !address.ip().to_canonical().is_loopback() && token_file.is_none() && !no_token {
            return Err(format!(
                "`--listen {address}` can be reached from other machines, so every client could call the entries of `{file}`: give the token a client has to show, `--token-file FILE` (32 characters or more, such as `openssl rand -hex 32` writes), or say that none is needed with `--no-token`"
            ));
        }
        // The limits of a strict call, with or without `--strict`: a
        // server has no call without a limit.
        let defaults = RunOptions {
            strict: true,
            max_steps: limits.max_steps,
            max_memory: limits.max_memory,
            max_output: limits.max_output,
            max_source: limits.max_source,
            ..RunOptions::default()
        }
        .with_strict_defaults();
        limits.sandbox = limits.sandbox.or(Some(crate::sandbox::Mode::On));
        limits.max_steps = defaults.max_steps;
        limits.max_memory = defaults.max_memory;
        limits.max_output = defaults.max_output;
        limits.max_source = defaults.max_source;
        limits.hard.output = limits.hard.output.or(Some(DEFAULT_ANSWER));
        limits.hard = Hard::resolve(
            limits.hard,
            Some(hard::Counted {
                steps: limits.max_steps,
                each_test: false,
                memory: limits.max_memory.unwrap_or_default(),
                output: limits.max_output.unwrap_or_default(),
                source: limits.max_source.unwrap_or_default(),
            }),
        );
        let [max_connections, max_calls, request_seconds, queue_seconds, ready_workers] =
            numbered.map(|(_, _, value)| value);
        let max_calls = max_calls.unwrap_or(cores);
        Ok(Config {
            file,
            address,
            stdio,
            token_file,
            hosts,
            origins,
            max_body: max_body.unwrap_or(DEFAULT_MAX_BODY),
            max_connections: max_connections.unwrap_or(DEFAULT_MAX_CONNECTIONS),
            max_calls,
            // An agent host starts a server of its own for each program, and
            // an agent mostly makes one call after the other.
            ready_workers: ready_workers.unwrap_or(if stdio { 1 } else { max_calls.min(cores) }),
            request_seconds: request_seconds
                .unwrap_or(DEFAULT_REQUEST_SECONDS)
                .min(MAX_SECONDS),
            queue_seconds: queue_seconds
                .unwrap_or(DEFAULT_QUEUE_SECONDS)
                .min(MAX_SECONDS),
            numbers,
            private_errors,
            read,
            write,
            env,
            databases,
            approvals,
            limits,
        })
    }
}

/// `ADDR:PORT` of `--listen`, with `localhost` for `127.0.0.1`. Any other
/// name is refused: what it stands for is not in the hands of the person
/// who reads the command.
fn listen_address(value: &str) -> Result<SocketAddr, String> {
    let named = value
        .strip_prefix("localhost:")
        .map(|port| format!("127.0.0.1:{port}"));
    named.as_deref().unwrap_or(value).parse().map_err(|_| {
        format!("`--listen` needs an IP address and a port, such as `127.0.0.1:7370`, `[::1]:7370`, or `127.0.0.1:0` for any free port, found `{value}`")
    })
}

/// An origin as a browser sends it, `scheme://host[:port]`, in lower case
/// and without the port that the scheme has anyway: `https://a:443` would
/// never be sent.
fn origin(value: &str) -> Option<String> {
    let value = value.to_ascii_lowercase();
    let (rest, port) = match value.strip_prefix("https://") {
        Some(rest) => (rest, ":443"),
        None => (value.strip_prefix("http://")?, ":80"),
    };
    http::host_name(rest)?;
    let plain = value.strip_suffix(port).or(value.strip_suffix(':'));
    Some(plain.unwrap_or(&value).to_string())
}

/// The token of `--token-file`: the file's text without a line break at
/// its end. The error says nothing of what the file holds.
pub fn read_token(file: &Path) -> Result<String, String> {
    // Withheld whatever it holds: it was meant as a token.
    withhold(file, Withheld::Token);
    let meta = std::fs::metadata(file).map_err(|err| err.to_string())?;
    if !meta.is_file() {
        return Err("it is not a regular file".to_string());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(file)
        .and_then(|open| {
            open.take(*TOKEN_CHARS.end() as u64 + 3)
                .read_to_end(&mut bytes)
        })
        .map_err(|err| err.to_string())?;
    let text = bytes
        .strip_suffix(b"\r\n")
        .or_else(|| bytes.strip_suffix(b"\n"))
        .unwrap_or(&bytes);
    if !TOKEN_CHARS.contains(&text.len()) {
        return Err(format!(
            "a token has {} to {} characters",
            TOKEN_CHARS.start(),
            TOKEN_CHARS.end()
        ));
    }
    let fits = |b: &u8| b.is_ascii_alphanumeric() || b"-._~+/=".contains(b);
    if !text.iter().all(fits) {
        return Err(
            "a token holds only letters, digits, and `-._~+/=`, on one line (what an `Authorization: Bearer` header can carry)"
                .to_string(),
        );
    }
    withhold_bytes(&Arc::from(text), Withheld::Token);
    Ok(String::from_utf8_lossy(text).into_owned())
}

/// The directory of `--audit DIR`, resolved; made if it is not there.
pub fn audit_directory(dir: &Path) -> Result<PathBuf, String> {
    match std::fs::create_dir(dir) {
        Err(err) if err.kind() != std::io::ErrorKind::AlreadyExists => return Err(err.to_string()),
        _ => {}
    }
    if !dir.is_dir() {
        return Err(
            "it is not a directory (`sarfar serve` writes one log for each call)".to_string(),
        );
    }
    sarfarc::paths::canonicalize(dir).map_err(|err| err.to_string())
}
