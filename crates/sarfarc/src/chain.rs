//! The hash chain of an audit log: each record's line ends in a hash over
//! the hash before it and the record's own bytes, so a record that is
//! edited, removed, added, or moved breaks the chain at that place.
//! `docs/audit.md` defines the bytes; [`Chain`] writes them and [`verify`]
//! reads them back, a line at a time.
//!
//! A line is the record's JSON object with one more field, the last:
//! `...,"hash":"<64 lowercase hexadecimal digits>"}` and `\n`. With `R` the
//! object without that field and `P` the hash of the line before as its 64
//! digits ([`GENESIS`] for the first line), the hash is `SHA-256(P R)`, or
//! with a key `HMAC-SHA-256(key, P R)`. The first record names which in its
//! `chain` field. Inside a JSON string every `"` is written `\"`, so no
//! text of a program can look like the field.
//!
//! What a chain shows, and what it does not: whoever can rewrite a whole
//! file can compute a chain without a key again, so its last hash, the
//! *seal*, is worth something only where it is kept away from the file.

use std::io::{self, BufRead, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::audit::{aborted_reason, AuditRecord};
use crate::package::sha256::{hex, hex_digits, Sha256};
use crate::paths::Withheld;

/// The hash before the first record: 64 zeros.
pub const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";
/// What the first record's `chain` says for a chain without a key.
pub const SHA256: &str = "sha256-v1";
/// The same for a chain with a key.
pub const HMAC: &str = "hmac-sha256-v1";
/// `,"hash":"`, 64 digits, and `"}`: what ends every line.
const FIELD: &str = ",\"hash\":\"";
const SUFFIX: usize = FIELD.len() + 64 + 2;
/// The longest line [`verify`] and the summary hold: 16 MiB. The records
/// `sarfar` writes cut the program's texts and are far shorter.
pub const MAX_LINE: usize = 16 << 20;
/// The fewest bytes of a key: as many as the hash has.
pub const MIN_KEY: usize = 32;
/// The most bytes of a key file.
pub const MAX_KEY: usize = 4096;

/// The key of a keyed chain (HMAC-SHA-256, RFC 2104). The host's: the
/// program never sees it. Making one from a file also withholds that file
/// from every program this process runs or checks
/// ([`crate::paths::withhold`]).
#[derive(Clone)]
pub struct AuditKey {
    bytes: Arc<[u8]>,
    file: PathBuf,
    /// The hash after the key's inner and its outer block, from which every
    /// record's starts.
    inner: Sha256,
    outer: Sha256,
}

/// Never the key.
impl std::fmt::Debug for AuditKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AuditKey({})", self.file.display())
    }
}

impl AuditKey {
    /// The key in `file`: all of its bytes, as they are. An error says what
    /// is wrong and nothing of what the file holds.
    pub fn read(file: &Path) -> Result<AuditKey, String> {
        AuditKey::read_as(file, Withheld::Key)
    }

    /// [`AuditKey::read`] for a key that is withheld as `what`: the one
    /// approvals are made with is of the same kind.
    pub(crate) fn read_as(file: &Path, what: Withheld) -> Result<AuditKey, String> {
        // Not a pipe or a device, which could wait for ever.
        let meta = std::fs::metadata(file).map_err(|err| err.to_string())?;
        if !meta.is_file() {
            return Err("it is not a regular file".to_string());
        }
        let mut bytes = Vec::new();
        std::fs::File::open(file)
            .and_then(|open| open.take(MAX_KEY as u64 + 1).read_to_end(&mut bytes))
            .map_err(|err| err.to_string())?;
        AuditKey::of_as(&bytes, file, what)
    }

    /// The key `bytes`, which the host read from `file`.
    pub fn of(bytes: &[u8], file: &Path) -> Result<AuditKey, String> {
        AuditKey::of_as(bytes, file, Withheld::Key)
    }

    fn of_as(bytes: &[u8], file: &Path, what: Withheld) -> Result<AuditKey, String> {
        // Withheld whatever its length: it was meant as a key.
        crate::paths::withhold(file, what);
        if bytes.len() < MIN_KEY {
            return Err(format!(
                "it holds {} bytes, and a key has at least {MIN_KEY}",
                bytes.len()
            ));
        }
        if bytes.len() > MAX_KEY {
            return Err(format!(
                "it holds more than {MAX_KEY} bytes, the most a key has"
            ));
        }
        let shared: Arc<[u8]> = bytes.into();
        crate::paths::withhold_bytes(&shared, what);
        let mut block = [0u8; 64];
        if bytes.len() > 64 {
            let mut hash = Sha256::new();
            hash.update(bytes);
            block[..32].copy_from_slice(&hash.bytes());
        } else {
            block[..bytes.len()].copy_from_slice(bytes);
        }
        let start = |pad: u8| {
            let mut hash = Sha256::new();
            hash.update(&block.map(|byte| byte ^ pad));
            hash
        };
        Ok(AuditKey {
            bytes: shared,
            file: file.to_path_buf(),
            inner: start(0x36),
            outer: start(0x5c),
        })
    }

    /// The key as hexadecimal digits, for the pipe between a server and its
    /// worker. Never for a command line, a message, or a log.
    pub fn expose_hex(&self) -> String {
        hex(&self.bytes)
    }

    /// The key [`AuditKey::expose_hex`] wrote.
    pub fn from_hex(digits: &str, file: &Path) -> Result<AuditKey, String> {
        AuditKey::from_hex_as(digits, file, Withheld::Key)
    }

    pub(crate) fn from_hex_as(
        digits: &str,
        file: &Path,
        what: Withheld,
    ) -> Result<AuditKey, String> {
        let digit = |byte: u8| (byte as char).to_digit(16).map(|d| d as u8);
        let bytes: Option<Vec<u8>> = digits
            .as_bytes()
            .chunks(2)
            .map(|pair| match pair {
                [high, low] => Some(digit(*high)? << 4 | digit(*low)?),
                _ => None,
            })
            .collect();
        AuditKey::of_as(&bytes.ok_or("it is not hexadecimal")?, file, what)
    }

    /// The HMAC-SHA-256 of `text` with the key, as 64 digits.
    pub(crate) fn mac(&self, text: &[u8]) -> String {
        hex(&digest(Some(self), "", &[text]))
    }

    /// The file the key was read from.
    pub fn file(&self) -> &Path {
        &self.file
    }
}

/// The hash of the record `body` (its JSON object without the `hash`
/// field, in one or more pieces) after the hash `prev`.
fn digest(key: Option<&AuditKey>, prev: &str, body: &[&[u8]]) -> [u8; 32] {
    let mut hash = key.map_or_else(Sha256::new, |key| key.inner.clone());
    hash.update(prev.as_bytes());
    for piece in body {
        hash.update(piece);
    }
    match key {
        None => hash.bytes(),
        Some(key) => {
            let mut outer = key.outer.clone();
            outer.update(&hash.bytes());
            outer.bytes()
        }
    }
}

/// A record with its hash: one line of a log, as a result that returns the
/// log holds it. Written as JSON it is the line's bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainedRecord {
    #[serde(flatten)]
    pub record: AuditRecord,
    pub hash: String,
}

impl ChainedRecord {
    /// The line this record is in the log's file, `\n` included.
    pub fn line(&self) -> String {
        // Strings, numbers, and `null` only: this cannot fail.
        let mut line = serde_json::to_string(self).unwrap_or_default();
        line.push('\n');
        line
    }
}

/// A hash as its 64 digits.
pub(crate) type Digits = [u8; 64];

pub(crate) fn text_of(digits: &Digits) -> &str {
    std::str::from_utf8(digits).expect("hexadecimal digits")
}

/// The writer's end of a chain.
#[derive(Debug, Clone)]
pub struct Chain {
    prev: String,
    key: Option<AuditKey>,
}

impl Chain {
    /// A chain that starts, or goes on after the hash `prev`.
    pub fn after(prev: Option<String>, key: Option<AuditKey>) -> Chain {
        Chain {
            prev: prev.unwrap_or_else(|| GENESIS.to_string()),
            key,
        }
    }

    /// What the first record's `chain` field says.
    pub fn name(key: Option<&AuditKey>) -> String {
        if key.is_some() { HMAC } else { SHA256 }.to_string()
    }

    /// The line of `record`, its `\n` included, and its hash. The chain
    /// goes on from it only after [`Chain::wrote`]: a line that could not
    /// be written is not part of the log.
    pub fn line(&self, record: &AuditRecord) -> Result<(String, String), String> {
        let mut line = serde_json::to_vec(record).map_err(|err| err.to_string())?;
        let digits = self.close(&mut line);
        let line = String::from_utf8(line).map_err(|err| err.to_string())?;
        Ok((line, text_of(&digits).to_string()))
    }

    /// Make the record's JSON object in `line` its line, as [`Chain::line`]
    /// does, and return the hash.
    pub(crate) fn close(&self, line: &mut Vec<u8>) -> Digits {
        let digits = hex_digits(&digest(self.key.as_ref(), &self.prev, &[line]));
        line.pop();
        line.extend_from_slice(FIELD.as_bytes());
        line.extend_from_slice(&digits);
        line.extend_from_slice(b"\"}\n");
        digits
    }

    /// [`Chain::wrote`], for the hash [`Chain::close`] returned.
    pub(crate) fn closed(&mut self, digits: &Digits) {
        self.prev.clear();
        self.prev.push_str(text_of(digits));
    }

    /// The line with this hash is in the log.
    pub fn wrote(&mut self, hash: String) {
        self.prev = hash;
    }

    /// The hash of the last line written: the log's seal.
    pub fn seal(&self) -> &str {
        &self.prev
    }
}

/// The hash a line (without its `\n`) ends in, when it ends in one.
pub fn hash_of(line: &[u8]) -> Option<&str> {
    let suffix = line.get(line.len().checked_sub(SUFFIX)?..)?;
    let digits = suffix
        .strip_prefix(FIELD.as_bytes())?
        .strip_suffix(b"\"}")?;
    digits
        .iter()
        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        .then(|| std::str::from_utf8(digits).ok())?
}

/// `text` as a seal, 64 hexadecimal digits in either case.
pub fn parse_seal(text: &str) -> Option<String> {
    (text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| text.to_ascii_lowercase())
}

/// What [`verify`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChainStatus {
    /// Every line follows from the one before, the log has its end, no
    /// record was dropped, and the seal, when one was given, is the log's.
    Intact,
    /// The chain holds as far as the log goes, and the log is not whole:
    /// it was cut off, or its run was.
    Incomplete,
    /// A line does not follow from the one before, or the seal is another.
    Altered,
    /// The log has no chain, so nothing can be said about it.
    NotChained,
    /// The log has a chain that was not checked: it needs a key that was
    /// not given, was not made with the key that was, or is of a kind this
    /// version does not know.
    NotChecked,
}

/// The kind of change that broke a chain, as far as the lines tell it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// The record's bytes are not the ones its hash was made for.
    Edited,
    /// Records before this one are missing: removed, or moved.
    Removed,
    /// The record before stands here again.
    Repeated,
    /// A record that belongs further up: added, or moved.
    OutOfPlace,
    /// A `header` after the first line: another log starts here.
    AnotherLog,
    /// A line after the log's last record.
    Appended,
    /// The log does not start with its first record.
    StartMissing,
    /// The line is not a record.
    NotARecord,
    /// The record has no `hash` as its last field, or the first record no
    /// `chain`.
    HashMissing,
    /// The line's end is not the one written: `\r\n`, or none.
    LineEnd,
    /// The `end` record counts another number of records.
    WrongTotal,
    /// The chain holds, and ends in another hash than the seal given.
    OtherSeal,
}

/// The result of [`verify`], for people and as JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verification {
    pub status: ChainStatus,
    /// The first record's `chain`, when it is one this version knows.
    pub chain: Option<String>,
    /// The lines whose hashes were checked and hold.
    pub records: u64,
    /// The hash of the last of them.
    pub seal: Option<String>,
    /// Whether it is the seal that was given; `null` when none was, or
    /// nothing was checked.
    pub seal_matches: Option<bool>,
    /// The first line that does not hold, from 1.
    pub line: Option<u64>,
    pub change: Option<Change>,
    /// Why the log is incomplete: the `reason` of its `aborted` record,
    /// `no_end`, `unfinished_line`, or `dropped`.
    pub reason: Option<String>,
    pub message: String,
}

impl Verification {
    /// 0 for an intact log, 4 for an incomplete one whose chain holds, 1
    /// for everything else.
    pub fn exit_code(&self) -> i32 {
        match self.status {
            ChainStatus::Intact => 0,
            ChainStatus::Incomplete => 4,
            _ => 1,
        }
    }

    /// The human view of the same struct.
    pub fn render_human(&self) -> String {
        let status = match self.status {
            ChainStatus::Intact => "intact and complete",
            ChainStatus::Incomplete => "intact but INCOMPLETE",
            ChainStatus::Altered => "ALTERED",
            ChainStatus::NotChained => "not chained",
            ChainStatus::NotChecked => "NOT CHECKED",
        };
        let mut out = format!("{status}: {}\n", self.message);
        if let (Some(seal), Some(chain)) = (&self.seal, &self.chain) {
            out.push_str(&format!(
                "{} hold, {chain}, up to the seal {seal}\n",
                plural(self.records)
            ));
        }
        let holds = matches!(self.status, ChainStatus::Intact | ChainStatus::Incomplete);
        if holds && self.seal_matches.is_none() {
            out.push_str(if self.chain.as_deref() == Some(HMAC) {
                "note: no seal was compared: `--seal HASH`, with the seal the run printed, shows that this is that run's log and that nothing was cut off its end\n"
            } else {
                "note: no seal was compared: whoever can write the file can compute this chain again; `--seal HASH`, with the seal the run printed and you stored elsewhere, shows that it is that run's log\n"
            });
        }
        out
    }
}

fn plural(records: u64) -> String {
    if records == 1 {
        "1 record".to_string()
    } else {
        format!("{records} records")
    }
}

/// The fields of a record the chain's own rules read; the others are only
/// hashed, so a record of a later version is no problem.
#[derive(Deserialize)]
struct Shape {
    record: String,
    seq: u64,
    chain: Option<String>,
    status: Option<String>,
    reason: Option<String>,
    diagnostic: Option<String>,
    records: Option<u64>,
    dropped: Option<u64>,
    /// Read so that a second one is refused.
    #[serde(rename = "hash")]
    _hash: Option<String>,
}

/// One line of a log, as [`next_line`] reads it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Line {
    /// There is none.
    None,
    /// A line, without its `\n`, in the buffer.
    Whole,
    /// Bytes at the end of the file with no `\n` after them.
    Unended,
    /// More than [`MAX_LINE`] bytes; the buffer holds the first of them.
    TooLong,
}

/// Read the next line into `line`, holding at most [`MAX_LINE`] bytes.
pub(crate) fn next_line(log: &mut impl BufRead, line: &mut Vec<u8>) -> io::Result<Line> {
    line.clear();
    let read = log.take(MAX_LINE as u64 + 1).read_until(b'\n', line)?;
    Ok(if read == 0 {
        Line::None
    } else if line.last() == Some(&b'\n') {
        line.pop();
        Line::Whole
    } else if read > MAX_LINE {
        Line::TooLong
    } else {
        Line::Unended
    })
}

/// Checks a log line by line: what [`verify`] and the summary share.
pub(crate) struct Checker<'k> {
    key: Option<&'k AuditKey>,
    given: Option<String>,
    lines: u64,
    /// The hash of the last line that holds.
    prev: String,
    /// Where the hash is the seal that was given.
    sealed_at: Option<u64>,
    chain: Option<String>,
    /// How the log ended, once it has.
    end: Option<End>,
    /// The last line was not finished.
    unfinished: bool,
    /// What was decided before the end.
    verdict: Option<(ChainStatus, Option<Change>, String)>,
}

struct End {
    aborted: bool,
    status: Option<String>,
    reason: Option<String>,
    diagnostic: Option<String>,
    dropped: u64,
}

impl<'k> Checker<'k> {
    pub(crate) fn new(key: Option<&'k AuditKey>, seal: Option<&str>) -> Checker<'k> {
        Checker {
            key,
            given: seal.map(str::to_ascii_lowercase),
            lines: 0,
            prev: GENESIS.to_string(),
            sealed_at: None,
            chain: None,
            end: None,
            unfinished: false,
            verdict: None,
        }
    }

    /// Whether the rest of the log need not be read.
    pub(crate) fn decided(&self) -> bool {
        self.verdict.is_some()
    }

    /// Whether the last line fed was one the run did not finish.
    pub(crate) fn unfinished(&self) -> bool {
        self.unfinished
    }

    /// The first line that does not hold and what is wrong, for a log that
    /// has a chain and was altered.
    pub(crate) fn altered(&self) -> Option<(u64, &str)> {
        match &self.verdict {
            Some((ChainStatus::Altered, _, why)) => Some((self.lines + 1, why)),
            _ => None,
        }
    }

    /// Take the next line.
    pub(crate) fn feed(&mut self, line: &[u8], how: &Line) {
        if self.decided() || *how == Line::None {
            return;
        }
        match self.check(line, how) {
            Ok(Some(hash)) => {
                self.prev = hash;
                self.lines += 1;
                if self.given.as_ref() == Some(&self.prev) {
                    self.sealed_at = Some(self.lines);
                }
            }
            Ok(None) => {}
            Err(verdict) => self.verdict = Some(verdict),
        }
    }

    /// The hash of `line` when it holds, or `None` for a line that was not
    /// finished.
    fn check(
        &mut self,
        line: &[u8],
        how: &Line,
    ) -> Result<Option<String>, (ChainStatus, Option<Change>, String)> {
        let altered =
            |change: Change, why: &str| Err((ChainStatus::Altered, Some(change), why.to_string()));
        let expected = self.lines + 1;
        if expected == 1 {
            self.start(line)?;
        }
        if self.end.as_ref().is_some_and(|end| end.aborted) {
            return altered(
                Change::Appended,
                "it stands after the `aborted` record, the last of its log: it was added",
            );
        }
        let ended = self.end.is_some();
        if *how == Line::TooLong {
            return altered(
                Change::NotARecord,
                "it is longer than any record `sarfar` writes",
            );
        }
        let shape = serde_json::from_slice::<Shape>(line).ok();
        let stored = hash_of(line);
        if *how == Line::Unended && !ended && (shape.is_none() || stored.is_none()) {
            self.unfinished = true;
            return Ok(None);
        }
        if ended && shape.as_ref().is_none_or(|s| s.record != "aborted") {
            return altered(
                Change::Appended,
                "it stands after the `end` record, the last of its log: it was added",
            );
        }
        if line.last() == Some(&b'\r') {
            return altered(
                Change::LineEnd,
                "it ends in `\\r\\n`, and `sarfar` writes `\\n`: the file's line ends were converted (by an editor, a transfer in text mode, or a version control system); compare a copy that was not",
            );
        }
        let Some(shape) = shape else {
            return altered(Change::NotARecord, "it is not a record");
        };
        let Some(stored) = stored else {
            return altered(
                Change::HashMissing,
                "the record does not end in its `hash`: it was edited, or added",
            );
        };
        if shape.seq != expected {
            let (change, why) = if expected == 1 {
                (
                    Change::StartMissing,
                    format!(
                        "the log starts with record {}: the records before it are missing",
                        shape.seq
                    ),
                )
            } else if shape.record == "header" {
                (
                    Change::AnotherLog,
                    "another log starts here: two logs were joined".to_string(),
                )
            } else if shape.seq > expected {
                (
                    Change::Removed,
                    format!(
                        "it is record {}, where record {expected} follows: {} missing here, removed or moved (or its number was edited)",
                        shape.seq,
                        match shape.seq - expected {
                            1 => "1 record is".to_string(),
                            n => format!("{n} records are"),
                        }
                    ),
                )
            } else if shape.seq == self.lines && stored == self.prev {
                (Change::Repeated, format!("it repeats record {}", shape.seq))
            } else {
                (
                    Change::OutOfPlace,
                    format!(
                        "it is record {}, where record {expected} follows: it was added or moved",
                        shape.seq
                    ),
                )
            };
            return Err((ChainStatus::Altered, Some(change), why));
        }
        if expected == 1 && !matches!(shape.record.as_str(), "header" | "aborted") {
            return altered(
                Change::StartMissing,
                "the log does not start with its `header`",
            );
        }
        // The record as it was hashed: the line without the field.
        let body = &line[..line.len() - SUFFIX];
        let found = hex_digits(&digest(self.key, &self.prev, &[body, b"}"]));
        if found != stored.as_bytes() {
            return altered(
                Change::Edited,
                match (expected, self.key) {
                    (1, Some(_)) => "its hash is not that of its bytes under this key: the record was edited, or the key is not the one the run had",
                    (1, None) => "its hash is not that of its bytes: the record was edited",
                    _ => "its hash is not that of the hash before it and its bytes: this record was edited, or it is from another log, or the records before it were replaced",
                },
            );
        }
        if *how == Line::Unended {
            return altered(
                Change::LineEnd,
                "the line end after it is missing: the file's last byte was removed",
            );
        }
        match shape.record.as_str() {
            "header" if expected > 1 => {
                return altered(Change::AnotherLog, "a second `header` stands here");
            }
            "end" | "aborted" => {
                if shape.record == "end" && shape.records != Some(expected) {
                    return altered(
                        Change::WrongTotal,
                        "the `end` record counts another number of records than the log has",
                    );
                }
                let before = self.end.take();
                self.end = Some(End {
                    aborted: shape.record == "aborted",
                    status: shape.status,
                    reason: shape.reason,
                    diagnostic: shape.diagnostic,
                    dropped: before.map_or(shape.dropped.unwrap_or(0), |end| end.dropped),
                });
            }
            _ => {}
        }
        Ok(Some(stored.to_string()))
    }

    /// The first line says what chain the log has.
    fn start(&mut self, line: &[u8]) -> Result<(), (ChainStatus, Option<Change>, String)> {
        let altered =
            |change: Change, why: &str| Err((ChainStatus::Altered, Some(change), why.to_string()));
        // Looked at past a byte order mark or a `\r` that was put there,
        // so that a chained log with one is not taken for one without.
        let marked = line.strip_prefix(b"\xef\xbb\xbf");
        let bare = marked.unwrap_or(line);
        let bare = bare.strip_suffix(b"\r").unwrap_or(bare);
        let shape = serde_json::from_slice::<Shape>(bare).ok();
        let Some(chain) = shape.as_ref().and_then(|shape| shape.chain.clone()) else {
            return match (hash_of(bare), shape) {
                (Some(_), Some(shape)) if shape.record != "header" || shape.seq != 1 => altered(
                    Change::StartMissing,
                    "the log does not start with its `header`: the records before this one are missing",
                ),
                (Some(_), _) => altered(
                    Change::HashMissing,
                    "the first record has a `hash` and does not name its `chain`: it was edited",
                ),
                (None, _) => Err((
                    ChainStatus::NotChained,
                    None,
                    "the first record names no `chain`: this is a log from before `sarfar` chained them (0.79 to 0.81), a log whose hashes were taken out, or no audit log; whether it was changed cannot be told".to_string(),
                )),
            };
        };
        if marked.is_some() {
            return altered(
                Change::Edited,
                "a byte order mark was put before the first record: a program saved the file again",
            );
        }
        let unchecked = |why: String| Err((ChainStatus::NotChecked, None, why));
        match (chain.as_str(), self.key) {
            (SHA256, None) | (HMAC, Some(_)) => {}
            (HMAC, None) => {
                return unchecked("the log is chained with a key, which is needed to check it: give the run's key with `--audit-key-file FILE`".to_string())
            }
            (SHA256, Some(_)) => {
                return unchecked("the log is chained without a key, though one was given to check it: the run had no key, or somebody without the key wrote the log again".to_string())
            }
            _ => {
                return unchecked("the first record names a `chain` this version of `sarfar` does not know: check it with the version that wrote it".to_string())
            }
        }
        self.chain = Some(chain);
        Ok(())
    }

    /// The verdict on the log as fed.
    pub(crate) fn finish(self) -> Verification {
        let chained = self.chain.is_some() && self.lines > 0;
        let mut out = Verification {
            status: ChainStatus::Altered,
            chain: self.chain,
            records: self.lines,
            seal: chained.then(|| self.prev.clone()),
            seal_matches: None,
            line: None,
            change: None,
            reason: None,
            message: String::new(),
        };
        let matches = |sealed: Option<u64>| self.given.as_ref().map(|_| sealed == Some(self.lines));
        if let Some((status, change, why)) = self.verdict {
            out.status = status;
            out.change = change;
            if status == ChainStatus::Altered {
                out.line = Some(self.lines + 1);
                out.message = format!("line {}: {why}", self.lines + 1);
                out.seal_matches = self.given.as_ref().map(|_| false);
            } else {
                out.message = why;
            }
            return out;
        }
        if self.lines == 0 && !self.unfinished {
            out.status = ChainStatus::NotChained;
            out.message = "the file is empty: it holds no record at all".to_string();
            return out;
        }
        if self.lines > 0 {
            out.seal_matches = matches(self.sealed_at);
        }
        if let (Some(_), Some(false)) = (&self.given, out.seal_matches) {
            // The seal of an earlier line: the rest was written after it.
            if let Some(at) = self.sealed_at {
                out.change = Some(Change::Appended);
                out.line = Some(at + 1);
                out.message = format!(
                    "line {}: the seal is that of line {at}: this line and what follows were added after the log was sealed",
                    at + 1
                );
            } else {
                out.change = Some(Change::OtherSeal);
                out.message = "the chain holds and ends in another hash than the seal: records were cut off its end, the file was written again, or the seal is that of another run".to_string();
            }
            return out;
        }
        if self.unfinished && out.seal_matches == Some(true) {
            out.change = Some(Change::Appended);
            out.line = Some(self.lines + 1);
            out.message = format!(
                "line {}: the seal is that of the line before: these bytes were added after the log was sealed",
                self.lines + 1
            );
            return out;
        }
        out.status = ChainStatus::Incomplete;
        let how = self.end.as_ref();
        if self.unfinished {
            out.reason = Some("unfinished_line".to_string());
            out.message = format!(
                "line {} is not finished: the run was stopped while it wrote it, or the file was cut",
                self.lines + 1
            );
            return out;
        }
        let Some(end) = how else {
            out.reason = Some("no_end".to_string());
            out.message = "the log has no `end` record: the run was stopped from outside, or the end of the file was cut off".to_string();
            return out;
        };
        if end.aborted {
            let reason = word(end.reason.as_deref().unwrap_or(""));
            out.message = format!(
                "{}; the log ends where the run was stopped",
                aborted_reason(&reason)
            );
            out.reason = Some(reason);
            return out;
        }
        if end.dropped > 0 {
            out.reason = Some("dropped".to_string());
            out.message = format!(
                "the run left out {} event records at the log's cap",
                end.dropped
            );
            return out;
        }
        out.status = ChainStatus::Intact;
        out.message = match (end.status.as_deref(), &end.diagnostic) {
            (Some("finished"), _) => "the program finished".to_string(),
            (_, Some(id)) => format!("the program was stopped by {}", word(id)),
            _ => "the program was stopped".to_string(),
        };
        out
    }
}

/// A word of a log, which is data: its letters, digits, `_`, and `-`, and
/// not more than 32 of them.
fn word(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .take(32)
        .collect()
}

/// Check the chain of `log`, with the key the run had, if it had one, and
/// against `seal` ([`parse_seal`]), the hash the run gave at its end. Reads
/// the log once and holds one line of it at a time.
pub fn verify(
    mut log: impl BufRead,
    key: Option<&AuditKey>,
    seal: Option<&str>,
) -> io::Result<Verification> {
    let mut checker = Checker::new(key, seal);
    let mut line = Vec::new();
    while !checker.decided() {
        match next_line(&mut log, &mut line)? {
            Line::None => break,
            how => checker.feed(&line, &how),
        }
    }
    Ok(checker.finish())
}
