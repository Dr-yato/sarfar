//! Reading one HTTP/1.1 request and writing one response, for `sarfar
//! serve` ([`crate::serve`]).
//!
//! It is small and strict on purpose. A connection carries one request:
//! every response says `Connection: close`, so nothing that follows a
//! request is ever read as another one, and the ways to smuggle a second
//! request past a proxy have nothing to work on. Whatever two readers of
//! HTTP could understand in two ways is refused and not repaired: a line
//! that ends in a bare line feed, a folded header, white space before a
//! colon, two `Host`s, two `Content-Length`s, and any
//! `Transfer-Encoding`, `chunked` included.
//!
//! Nothing of a request is quoted in an answer: a refusal says what is
//! wrong in fixed words. Reading takes at most the bytes and the time it is
//! given, whatever the client does.

use std::io::{self, Read, Write};
use std::net::{IpAddr, Shutdown, TcpStream};
use std::time::{Duration, Instant};

/// The most bytes of a request's first line and its headers.
pub const MAX_HEAD: usize = 16 * 1024;
/// The most headers of a request.
pub const MAX_HEADERS: usize = 100;
/// How long, after its answer, a connection is still read, and what comes
/// dropped, for the client to have read the answer and closed its end.
const LINGER: Duration = Duration::from_secs(2);

/// Why a request is refused before any call is made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The HTTP status.
    pub http: u16,
    /// One word for programs, such as `body_too_large`.
    pub reason: &'static str,
    pub message: String,
    pub fix: String,
    /// Headers the status asks for, such as `Allow`.
    pub headers: Vec<(&'static str, String)>,
}

impl Refusal {
    pub fn new(
        http: u16,
        reason: &'static str,
        message: impl Into<String>,
        fix: impl Into<String>,
    ) -> Refusal {
        Refusal {
            http,
            reason,
            message: message.into(),
            fix: fix.into(),
            headers: Vec::new(),
        }
    }

    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Refusal {
        self.headers.push((name, value.into()));
        self
    }
}

/// A request that is not HTTP as this server reads it.
fn malformed(what: &str) -> Refusal {
    Refusal::new(
        400,
        "malformed_request",
        format!("the request is not well-formed HTTP/1.1: {what}"),
        "Send the request with an HTTP library. This server refuses what two readers could understand in two ways and repairs nothing.",
    )
}

/// The first line and the headers of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    pub method: String,
    /// The path, as written: `/call/vat`.
    pub path: String,
    /// The host the request names, lower case, without its port.
    pub host: String,
    /// Every header, its name in lower case.
    headers: Vec<(String, String)>,
}

impl Head {
    /// The value of the header `name` (lower case). One that is there more
    /// than once is refused.
    pub fn one(&self, name: &str) -> Result<Option<&str>, Refusal> {
        let mut found = self.headers.iter().filter(|(n, _)| n == name);
        let value = found.next().map(|(_, value)| value.as_str());
        if found.next().is_some() {
            return Err(malformed("a header that may be there once is there twice"));
        }
        Ok(value)
    }

    /// The length of the body the head announces; `None` when it announces
    /// none.
    pub fn body_length(&self) -> Result<Option<u64>, Refusal> {
        let length = self.one("content-length")?;
        if self.headers.iter().any(|(n, _)| n == "transfer-encoding") {
            // Both at once is how a request is smuggled: it has two
            // lengths, and a proxy may have believed the other.
            if length.is_some() {
                return Err(malformed(
                    "it has both `Content-Length` and `Transfer-Encoding`",
                ));
            }
            return Err(Refusal::new(
                411,
                "length_required",
                "this server takes no `Transfer-Encoding`, `chunked` included",
                "Send the body in one piece with its `Content-Length`.",
            ));
        }
        let Some(length) = length else {
            return Ok(None);
        };
        // Digits only: `+5`, `5, 5`, and `0x5` are not lengths.
        if length.is_empty() || !length.bytes().all(|b| b.is_ascii_digit()) {
            return Err(malformed("its `Content-Length` is not a number"));
        }
        // More than 2^64 is more than any limit.
        Ok(Some(length.parse().unwrap_or(u64::MAX)))
    }
}

/// A character of a header's name or of a method (RFC 9110, `tchar`).
fn token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
}

/// Where the head that starts `bytes` ends: the index after its empty
/// line. `None` when it is not all there yet. Looks at the bytes from
/// `from` on, and refuses at once what no head holds, so that a client
/// that speaks something else is told, and not waited for.
pub fn head_end(bytes: &[u8], from: usize) -> Result<Option<usize>, Refusal> {
    // The first byte of a TLS handshake.
    if bytes.first() == Some(&0x16) {
        return Err(Refusal::new(
            400,
            "tls",
            "this server speaks plain HTTP, and the request looks like TLS",
            "Use `http://`. For `https://`, put a reverse proxy in front of the server (docs/serving.md).",
        ));
    }
    for at in from..bytes.len() {
        match bytes[at] {
            b'\n' => {
                if at == 0 || bytes[at - 1] != b'\r' {
                    return Err(malformed("a line ends in a bare line feed"));
                }
                if at >= 3 && bytes[at - 2] == b'\n' {
                    return Ok(Some(at + 1));
                }
                if at == 1 {
                    return Err(malformed("its first line is empty"));
                }
            }
            b'\r' => {
                if bytes.get(at + 1).is_some_and(|next| *next != b'\n') {
                    return Err(malformed("it holds a bare carriage return"));
                }
            }
            b'\t' | b' '..=0x7e | 0x80..=0xff => {}
            _ => return Err(malformed("it holds a control character")),
        }
    }
    Ok(None)
}

/// Read the head in `bytes`, which [`head_end`] found whole: it ends in an
/// empty line.
pub fn parse_head(bytes: &[u8]) -> Result<Head, Refusal> {
    let mut lines = bytes
        .split(|byte| *byte == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line));
    let first = lines.next().unwrap_or_default();
    let mut parts = first.split(|byte| *byte == b' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(malformed(
            "its first line is not a method, a path, and a version",
        ));
    };
    if method.is_empty() || !method.iter().all(|b| token(*b)) {
        return Err(malformed("its method is not a word"));
    }
    match version {
        b"HTTP/1.1" | b"HTTP/1.0" => {}
        version if version.starts_with(b"HTTP/") => {
            return Err(Refusal::new(
                505,
                "http_version",
                "this server speaks HTTP/1.1",
                "Send the request as HTTP/1.1.",
            ))
        }
        _ => return Err(malformed("its first line names no HTTP version")),
    }
    if target.is_empty() || !target.iter().all(|b| (0x21..=0x7e).contains(b)) {
        return Err(malformed("its path holds a character no path may hold"));
    }
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        if headers.len() == MAX_HEADERS {
            return Err(Refusal::new(
                431,
                "headers_too_large",
                format!("the request has more than {MAX_HEADERS} headers"),
                "Send fewer headers.",
            ));
        }
        if matches!(line[0], b' ' | b'\t') {
            return Err(malformed("a header goes on over a second line"));
        }
        let Some(colon) = line.iter().position(|b| *b == b':') else {
            return Err(malformed("a header has no colon"));
        };
        let (name, value) = (&line[..colon], &line[colon + 1..]);
        if name.is_empty() || !name.iter().all(|b| token(*b)) {
            return Err(malformed("the name of a header is not a word"));
        }
        let blank = |b: &u8| matches!(b, b' ' | b'\t');
        let from = value.iter().position(|b| !blank(b)).unwrap_or(value.len());
        let to = value
            .iter()
            .rposition(|b| !blank(b))
            .map_or(from, |at| at + 1);
        headers.push((
            String::from_utf8_lossy(name).to_ascii_lowercase(),
            // A header this server reads is ASCII; the others only have to
            // be passed over.
            String::from_utf8_lossy(&value[from..to]).into_owned(),
        ));
    }
    let mut head = Head {
        method: String::from_utf8_lossy(method).into_owned(),
        path: String::from_utf8_lossy(target).into_owned(),
        host: String::new(),
        headers,
    };
    let Some(host) = head.one("host")? else {
        return Err(malformed("it has no `Host`"));
    };
    head.host = host_name(host).ok_or_else(|| malformed("its `Host` is not a host"))?;
    // The others that decide who sent the request and what is in it are
    // there once too, also where this server has no use for them.
    for name in ["authorization", "content-length", "content-type", "origin"] {
        head.one(name)?;
    }
    // `POST http://host/path` is for a proxy, `*` for `OPTIONS` alone.
    if !head.path.starts_with('/') {
        return Err(malformed(
            "its first line names no path that starts with `/` (this server is no proxy)",
        ));
    }
    Ok(head)
}

/// The host of a `Host` header, `name`, `name:port`, `127.0.0.1:port`, or
/// `[::1]:port`: in lower case, without the port, the brackets, and a last
/// dot. `None` when it is not one.
pub fn host_name(value: &str) -> Option<String> {
    let port_ok = |port: &str| {
        port.is_empty() || (port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit()))
    };
    if let Some(rest) = value.strip_prefix('[') {
        let (address, port) = rest.split_once(']')?;
        let address: std::net::Ipv6Addr = address.parse().ok()?;
        return (port.is_empty() || port.strip_prefix(':').is_some_and(port_ok))
            .then(|| address.to_string());
    }
    let (name, port) = value.split_once(':').unwrap_or((value, ""));
    let name = name.strip_suffix('.').unwrap_or(name);
    let named = !name.is_empty()
        && name.len() <= 253
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    (named && port_ok(port)).then(|| name.to_ascii_lowercase())
}

/// Whether a request for `host` ([`host_name`]) may be meant for this
/// server: `localhost`, an IP address, or one of `allowed`. A page that
/// makes a browser reach this server under a name of its own (DNS
/// rebinding) needs a name, so an address can stand for itself.
pub fn host_is_ours(host: &str, allowed: &[String]) -> bool {
    host == "localhost" || host.parse::<IpAddr>().is_ok() || allowed.iter().any(|own| own == host)
}

/// A connection, read and written by a deadline.
pub struct Connection {
    stream: TcpStream,
    /// What was read and not used yet.
    buffer: Vec<u8>,
}

/// What came of reading a head.
pub enum Came {
    Head(Head),
    /// The client closed the connection, or did nothing until the
    /// deadline, without sending a byte: nobody waits for an answer.
    Nothing,
}

fn too_slow(what: &str) -> Refusal {
    Refusal::new(
        408,
        "too_slow",
        format!("{what} did not come in time"),
        "Send the whole request at once. The server's operator can allow more time: `sarfar serve --request-seconds N`.",
    )
}

impl Connection {
    pub fn new(stream: TcpStream) -> Connection {
        // One answer in one write: nothing to wait for.
        let _ = stream.set_nodelay(true);
        Connection {
            stream,
            buffer: Vec::new(),
        }
    }

    /// Read some more into the buffer: how many bytes, 0 at the end of
    /// what the client sends. An error of kind `TimedOut` at the deadline.
    fn fill(&mut self, deadline: Instant) -> io::Result<usize> {
        let mut chunk = [0u8; 16 * 1024];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.stream.set_read_timeout(Some(left))?;
            match self.stream.read(&mut chunk) {
                Ok(read) => {
                    self.buffer.extend_from_slice(&chunk[..read]);
                    return Ok(read);
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                // Unix says the one, Windows the other.
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    return Err(io::ErrorKind::TimedOut.into())
                }
                Err(err) => return Err(err),
            }
        }
    }

    /// Read the head of the request.
    pub fn read_head(&mut self, deadline: Instant) -> Result<Came, Refusal> {
        let mut looked = 0;
        loop {
            // A carriage return at the end is looked at again with what
            // follows it.
            if let Some(end) = head_end(&self.buffer, looked)? {
                if end > MAX_HEAD {
                    return Err(head_too_large(&self.buffer));
                }
                let head = parse_head(&self.buffer[..end])?;
                self.buffer.drain(..end);
                return Ok(Came::Head(head));
            }
            if self.buffer.len() > MAX_HEAD {
                return Err(head_too_large(&self.buffer));
            }
            looked = self.buffer.len().saturating_sub(1);
            match self.fill(deadline) {
                Ok(0) | Err(_) if self.buffer.is_empty() => return Ok(Came::Nothing),
                Ok(0) => return Err(malformed("it ends inside its headers")),
                Ok(_) => {}
                Err(err) if err.kind() == io::ErrorKind::TimedOut => {
                    return Err(too_slow("the headers of the request"))
                }
                // The connection broke: the answer reaches nobody.
                Err(_) => return Ok(Came::Nothing),
            }
        }
    }

    /// Read the body, of `length` bytes. What the client sends after it is
    /// not looked at.
    pub fn read_body(&mut self, length: u64, deadline: Instant) -> Result<Vec<u8>, Refusal> {
        while (self.buffer.len() as u64) < length {
            match self.fill(deadline) {
                Ok(0) => {
                    return Err(malformed(
                        "its body is shorter than its `Content-Length` says",
                    ))
                }
                Ok(_) => {}
                Err(err) if err.kind() == io::ErrorKind::TimedOut => {
                    return Err(too_slow("the body of the request"))
                }
                Err(_) => return Err(malformed("the connection broke inside its body")),
            }
        }
        let mut body = std::mem::take(&mut self.buffer);
        body.truncate(length as usize);
        Ok(body)
    }

    /// Tell a client that asked first (`Expect: 100-continue`) to send the
    /// body.
    pub fn go_on(&mut self, deadline: Instant) {
        self.write(b"HTTP/1.1 100 Continue\r\n\r\n", deadline);
    }

    /// Write `bytes` until the deadline. A client that went away, or does
    /// not read, gets no more.
    fn write(&mut self, mut bytes: &[u8], deadline: Instant) -> bool {
        while !bytes.is_empty() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() || self.stream.set_write_timeout(Some(left)).is_err() {
                return false;
            }
            match self.stream.write(&bytes[..bytes.len().min(64 * 1024)]) {
                Ok(0) => return false,
                Ok(written) => bytes = &bytes[written..],
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return false,
            }
        }
        true
    }

    /// Write the answer, tell `done` whether all of it was written, and
    /// end the connection.
    pub fn answer(mut self, response: &Response, deadline: Instant, done: impl FnOnce(bool)) {
        let written = self.write(&response.bytes(), deadline);
        let _ = self.stream.shutdown(Shutdown::Write);
        done(written);
        if !written {
            return;
        }
        // Closing a socket with bytes nobody read resets the connection,
        // and the client may lose the answer. So what the client still
        // sends is read and dropped, until it closes its end, for a moment.
        let until = Instant::now() + LINGER;
        loop {
            self.buffer.clear();
            if !matches!(self.fill(until), Ok(read) if read > 0) {
                break;
            }
        }
    }

    /// Answer without waiting for anything: for a connection past the
    /// most there may be.
    pub fn answer_at_once(mut self, response: &Response) {
        let _ = self.stream.set_nonblocking(true);
        let mut chunk = [0u8; 16 * 1024];
        let _ = self.stream.read(&mut chunk);
        let _ = self.stream.write(&response.bytes());
        let _ = self.stream.shutdown(Shutdown::Write);
    }
}

fn head_too_large(buffer: &[u8]) -> Refusal {
    let limit = MAX_HEAD;
    if !buffer[..buffer.len().min(limit)].contains(&b'\n') {
        return Refusal::new(
            414,
            "path_too_long",
            format!("the first line of the request is longer than {limit} bytes"),
            "Arguments go into the body, not into the path.",
        );
    }
    Refusal::new(
        431,
        "headers_too_large",
        format!("the headers of the request are longer than {limit} bytes"),
        "Send fewer or shorter headers.",
    )
}

/// An answer.
#[derive(Debug, Clone)]
pub struct Response {
    pub http: u16,
    pub headers: Vec<(&'static str, String)>,
    /// JSON text.
    pub body: std::sync::Arc<Vec<u8>>,
    /// Whether only the length of the body is sent (`HEAD`).
    pub head_only: bool,
}

impl Response {
    pub fn json(http: u16, body: impl Into<Vec<u8>>) -> Response {
        Response {
            http,
            headers: Vec::new(),
            body: std::sync::Arc::new(body.into()),
            head_only: false,
        }
    }

    fn bytes(&self) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 {} {}\r\nDate: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n",
            self.http,
            phrase(self.http),
            crate::serve::http_date()
        );
        if self.http == 202 {
            // A message that gets no reply: there is no JSON either.
            out.push_str("Content-Length: 0\r\n");
        } else if self.http != 204 {
            out.push_str(&format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                self.body.len()
            ));
        }
        for (name, value) in &self.headers {
            // Every value is this server's own or was checked. Should one
            // ever hold a line break, it is not sent.
            if value.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
                out.push_str(&format!("{name}: {value}\r\n"));
            }
        }
        out.push_str("\r\n");
        let mut out = out.into_bytes();
        if !self.head_only && !matches!(self.http, 202 | 204) {
            out.extend_from_slice(&self.body);
        }
        out
    }
}

fn phrase(http: u16) -> &'static str {
    match http {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        411 => "Length Required",
        413 => "Content Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        417 => "Expectation Failed",
        421 => "Misdirected Request",
        409 => "Conflict",
        422 => "Unprocessable Content",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        505 => "HTTP Version Not Supported",
        _ => "Unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What reading `text` as a whole head gives.
    fn read(text: &str) -> Result<Head, Refusal> {
        let end = head_end(text.as_bytes(), 0)?.expect("a whole head");
        parse_head(&text.as_bytes()[..end])
    }

    fn status(text: &str) -> u16 {
        read(text)
            .and_then(|head| head.body_length().map(|_| ()))
            .map_or_else(|refusal| refusal.http, |()| 200)
    }

    #[test]
    fn a_head_is_read_into_its_parts() {
        let head = read("POST /call/vat HTTP/1.1\r\nHost: LocalHost:80\r\ncontent-LENGTH:  12 \r\nX: a: b\r\n\r\nrest").unwrap();
        assert_eq!(
            (head.method.as_str(), head.path.as_str(), head.host.as_str()),
            ("POST", "/call/vat", "localhost")
        );
        assert_eq!(head.body_length().unwrap(), Some(12));
        assert_eq!(head.one("x").unwrap(), Some("a: b"));
        assert_eq!(head.one("y").unwrap(), None);
        assert_eq!(
            head_end(b"GET / HTTP/1.1\r\nHost: a\r\n\r", 0).unwrap(),
            None
        );
    }

    #[test]
    fn what_two_readers_could_read_in_two_ways_is_refused() {
        let ok = "Host: a\r\n";
        for (text, http) in [
            (format!("GET / HTTP/1.1\r\n{ok}\r\n"), 200),
            (format!("GET / HTTP/1.0\r\n{ok}\r\n"), 200),
            // Two lengths, or one that is no number.
            (
                format!("POST / HTTP/1.1\r\n{ok}Content-Length: 5\r\nContent-Length: 5\r\n\r\n"),
                400,
            ),
            (
                format!("POST / HTTP/1.1\r\n{ok}Content-Length: 5, 5\r\n\r\n"),
                400,
            ),
            (
                format!("POST / HTTP/1.1\r\n{ok}Content-Length: +5\r\n\r\n"),
                400,
            ),
            (
                format!("POST / HTTP/1.1\r\n{ok}Content-Length: 0x5\r\n\r\n"),
                400,
            ),
            (
                format!("POST / HTTP/1.1\r\n{ok}Content-Length:\r\n\r\n"),
                400,
            ),
            (
                format!("POST / HTTP/1.1\r\n{ok}Content-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n"),
                400,
            ),
            (
                format!("POST / HTTP/1.1\r\n{ok}Transfer-Encoding: chunked\r\n\r\n"),
                411,
            ),
            (
                format!("POST / HTTP/1.1\r\n{ok}Transfer-Encoding : chunked\r\n\r\n"),
                400,
            ),
            // Folded, without a colon, without a name.
            (format!("GET / HTTP/1.1\r\n{ok}A: b\r\n c\r\n\r\n"), 400),
            (format!("GET / HTTP/1.1\r\n{ok}A\r\n\r\n"), 400),
            (format!("GET / HTTP/1.1\r\n{ok}: b\r\n\r\n"), 400),
            // Hosts.
            ("GET / HTTP/1.1\r\n\r\n".to_string(), 400),
            (format!("GET / HTTP/1.1\r\n{ok}{ok}\r\n"), 400),
            // The other headers that may be there once.
            (
                format!("GET / HTTP/1.1\r\n{ok}Authorization: a\r\nAuthorization: a\r\n\r\n"),
                400,
            ),
            (
                format!("GET / HTTP/1.1\r\n{ok}Content-Type: a\r\ncontent-type: b\r\n\r\n"),
                400,
            ),
            (
                format!("GET / HTTP/1.1\r\n{ok}Origin: a\r\nOrigin: b\r\n\r\n"),
                400,
            ),
            ("GET / HTTP/1.1\r\nHost: a b\r\n\r\n".to_string(), 400),
            ("GET / HTTP/1.1\r\nHost: u@a\r\n\r\n".to_string(), 400),
            // First lines.
            (format!("GET  / HTTP/1.1\r\n{ok}\r\n"), 400),
            (format!("GET / HTTP/1.1 \r\n{ok}\r\n"), 400),
            (format!("GET /\r\n{ok}\r\n"), 400),
            (format!("GET http://a/ HTTP/1.1\r\n{ok}\r\n"), 400),
            (format!("OPTIONS * HTTP/1.1\r\n{ok}\r\n"), 400),
            (format!("G(T / HTTP/1.1\r\n{ok}\r\n"), 400),
            (format!("GET / HTTP/2.0\r\n{ok}\r\n"), 505),
            (format!("GET / HTPP/1.1\r\n{ok}\r\n"), 400),
            (format!("GET /\u{e9} HTTP/1.1\r\n{ok}\r\n"), 400),
        ] {
            assert_eq!(status(&text), http, "{text:?}");
        }
        for broken in [
            &b"GET / HTTP/1.1\nHost: a\n\n"[..],
            b"GET / HTTP/1.1\r\nHost: a\n\r\n",
            b"GET / HTTP/1.1\r\nA: b\rc\r\n\r\n",
            b"GET / HTTP/1.1\r\nA: b\0c\r\n\r\n",
            b"GET / HTTP/1.1\r\nA: \x1b[31m\r\n\r\n",
            b"\r\nGET / HTTP/1.1\r\n\r\n",
            b"\x16\x03\x01\x02\x00",
        ] {
            assert_eq!(head_end(broken, 0).unwrap_err().http, 400, "{broken:?}");
        }
        let many = format!(
            "GET / HTTP/1.1\r\n{ok}{}\r\n",
            "A: b\r\n".repeat(MAX_HEADERS)
        );
        assert_eq!(status(&many), 431);
    }

    #[test]
    fn a_host_is_ours_when_it_is_an_address_localhost_or_named_at_the_start() {
        let own = vec!["api.example.com".to_string()];
        for (value, name, ours) in [
            ("localhost", "localhost", true),
            ("LOCALHOST.:7370", "localhost", true),
            ("127.0.0.1:7370", "127.0.0.1", true),
            ("[::1]:7370", "::1", true),
            ("[::1]", "::1", true),
            ("10.0.0.7", "10.0.0.7", true),
            ("api.example.com:443", "api.example.com", true),
            ("evil.example", "evil.example", false),
            ("localhost.evil.example", "localhost.evil.example", false),
            ("127.0.0.1.evil.example", "127.0.0.1.evil.example", false),
        ] {
            assert_eq!(host_name(value).as_deref(), Some(name), "{value}");
            assert_eq!(host_is_ours(name, &own), ours, "{value}");
        }
        for not in [
            "", ":80", "a:b", "a:123456", "[::1", "[x]", "[::1]x", "a/b", "a,b",
        ] {
            assert_eq!(host_name(not), None, "{not}");
        }
    }

    /// No bytes make the reader panic, and a head that is read again from
    /// any split of its bytes is the same: a small fuzz with a fixed seed.
    #[test]
    fn no_bytes_make_the_reader_panic() {
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        let pieces: [&[u8]; 22] = [
            b"GET",
            b"POST",
            b" ",
            b"  ",
            b"/",
            b"/call/vat",
            b" HTTP/1.1",
            b"HTTP/1.0",
            b"\r\n",
            b"\r\n\r\n",
            b"\n",
            b"\r",
            b"Host: a",
            b"Host:",
            b"Content-Length: 3",
            b"Content-Length: 99999999999999999999999",
            b"Transfer-Encoding: chunked",
            b":",
            b"\t",
            b"\0",
            b"\xff\xfe",
            b"[::1]:",
        ];
        for _ in 0..200_000 {
            let mut bytes = Vec::new();
            for _ in 0..next(14) {
                bytes.extend_from_slice(pieces[next(pieces.len())]);
            }
            let whole = head_end(&bytes, 0);
            if let Ok(Some(end)) = whole {
                if let Ok(head) = parse_head(&bytes[..end]) {
                    let _ = head.body_length();
                    assert!(head.path.starts_with('/') && !head.host.is_empty());
                }
            }
            // As it is read from a connection: byte by byte.
            let mut looked = 0;
            let mut found = Ok(None);
            for len in 1..=bytes.len() {
                found = head_end(&bytes[..len], looked);
                if !matches!(found, Ok(None)) {
                    break;
                }
                looked = len - 1;
            }
            match (&whole, &found) {
                (Ok(a), Ok(b)) => assert_eq!(a, b, "{bytes:?}"),
                (Err(_), Err(_)) => {}
                // The whole was refused for what follows the head's end, or
                // the other way round: never.
                _ => panic!("{bytes:?}: {whole:?} and {found:?}"),
            }
        }
    }
}
