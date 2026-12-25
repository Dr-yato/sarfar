//! Approval by a person (v0.87, `docs/approvals.md`): a program that calls
//! `require_approval("Pay {total} to {vendor}")` goes past the call only with
//! a yes that a person gave for exactly that text and those values, in that
//! place of that program, started with those arguments.
//!
//! A run without the yes writes a [`Request`] and ends. A person reads it with
//! `sarfar approve`, which shows it by [`Request::shown`] and writes an
//! [`Answer`], and the program is started again. The run makes the request
//! again from what it computes, and never reads the one that was written: an
//! answer counts when it names the hash of what the run is about to do.
//!
//! **Who can say yes.** An answer carries an HMAC-SHA-256 with a key. Whoever
//! holds the key can say yes, and that includes whoever checks an answer, so
//! the process that runs the program holds it, and neither the program nor
//! the one who asks for the run may. The key and the directory are withheld
//! from every program ([`crate::paths::withhold`]).
//!
//! **One yes is for one time.** Before the program goes on, a file named
//! after the answer is created in the directory, and an answer whose file is
//! there already counts no more ([`Store::take`]).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize, Serializer};
use serde_json::value::RawValue;

use crate::audit::TextHash;
use crate::chain::AuditKey;
use crate::date::Date;
use crate::package::sha256_hex;
use crate::paths::{withhold, Withheld};

/// What a request's `request` field says, and an answer's `approval`: the
/// form it has. Both also keep what is hashed here apart from anything else a
/// key is used for.
const REQUEST: &str = "sarfar-approval-request-v1";
const ANSWER: &str = "sarfar-approval-v1";
/// The most bytes of a request: a person is to read it.
pub const MAX_REQUEST: usize = 64 << 10;
/// The most characters of the text a person is asked.
pub const MAX_TEXT: usize = 500;
/// The most values after the text of one call.
pub const MAX_VALUES: usize = 32;
/// How long a yes holds unless told otherwise, and at most, in seconds.
pub const DEFAULT_VALID: u64 = 60 * 60;
pub const MAX_VALID: u64 = 30 * 24 * 60 * 60;
/// How far ahead of this machine's clock an answer may have been given, in
/// milliseconds, before it counts for nothing.
const CLOCK_SLACK: u64 = 5 * 60 * 1000;
/// The most characters of the name of who answered, and of a reason.
pub const MAX_BY: usize = 100;
pub const MAX_REASON: usize = 500;

/// A piece of JSON kept as the text it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exact(pub String);

impl Serialize for Exact {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        RawValue::from_string(self.0.clone())
            .map_err(serde::ser::Error::custom)?
            .serialize(out)
    }
}

impl<'de> Deserialize<'de> for Exact {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Exact, D::Error> {
        Ok(Exact(Box::<RawValue>::deserialize(from)?.get().to_string()))
    }
}

/// What a person is asked. Its JSON text, with the fields in this order and
/// no white space, is what the digest is of, so nothing that is in it can
/// differ between the yes and the run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    request: String,
    /// Every file of the program, in load order.
    pub program: Vec<ProgramFile>,
    pub started: Started,
    /// Where in the source the call is.
    pub file: String,
    pub line: u32,
    pub function: String,
    /// Which call of `require_approval` of the run it is, from 1: the same
    /// words twice in a run are two questions.
    pub number: u64,
    /// The text, with its values in it.
    pub text: String,
    /// The values the text was made of, and those that follow it in the
    /// call, each as `to_json` writes it.
    pub values: Vec<Named>,
}

/// A source file of the program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgramFile {
    pub file: String,
    pub sha256: String,
}

/// How the run was started: the entry that was called and the SHA-256 of its
/// arguments, or `null` for `sarfar run`, and then that of the list `args()`
/// returns, as JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Started {
    pub entry: Option<String>,
    pub arguments_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Named {
    /// The value as the program names it: `total`, `payment.vendor`.
    pub name: String,
    pub value: Exact,
}

impl Request {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        program: Vec<ProgramFile>,
        started: Started,
        (file, line, function): (String, u32, String),
        number: u64,
        text: String,
        values: Vec<Named>,
    ) -> Request {
        Request {
            request: REQUEST.to_string(),
            program,
            started,
            file,
            line,
            function,
            number,
            text,
            values,
        }
    }

    /// The text that is hashed, written, and reported.
    pub fn to_text(&self) -> String {
        // Texts, numbers, and JSON that was written as such: cannot fail.
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Read a request from its file or a report. Only the text a run wrote:
    /// a field of another name would be one that nobody is shown.
    pub fn read(text: &str) -> Result<Request, String> {
        let text = text.trim_end_matches(['\n', '\r']);
        if text.len() > MAX_REQUEST {
            return Err(format!(
                "it is longer than the {MAX_REQUEST} bytes a request may have"
            ));
        }
        let request: Request =
            serde_json::from_str(text).map_err(|err| format!("it is not a request: {err}"))?;
        if request.request != REQUEST {
            return Err(format!(
                "it is a request of another form, {}, and this version knows {REQUEST}",
                visible(&request.request)
            ));
        }
        if request.to_text() != text {
            return Err("it is not as a run wrote it: other spaces, or another order. Take the exact text of the file, or of `approval.request` in the report".to_string());
        }
        Ok(request)
    }

    /// The hash that an answer names.
    pub fn digest(&self) -> String {
        digest_of(&self.to_text())
    }

    /// Everything the request says, for a person to decide on: each text as
    /// JSON writes it, with every character that a terminal would not show,
    /// or would obey, written as `\u` and its number ([`visible`]). A line of
    /// this form cannot be one of a value, because no value has a line break
    /// here and each of its lines starts with four spaces.
    pub fn shown(&self) -> String {
        let mut out = String::from("A program asks for an approval.\n\n");
        let more = |out: &mut String, head: &str, body: &str| {
            out.push_str(&format!("  {head}\n"));
            for line in wrapped(body, 96) {
                out.push_str(&format!("    {line}\n"));
            }
        };
        match &self.started.entry {
            Some(entry) => out.push_str(&format!(
                "  a call of the entry {}, arguments sha256 {}\n",
                visible(entry),
                visible(&self.started.arguments_sha256)
            )),
            None => out.push_str(&format!(
                "  a run of the program, arguments sha256 {}\n",
                visible(&self.started.arguments_sha256)
            )),
        }
        for file in &self.program {
            out.push_str(&format!(
                "  of {}, sha256 {}\n",
                visible(&file.file),
                visible(&file.sha256)
            ));
        }
        out.push_str(&format!(
            "  asked in {} at {}, line {}; question {} of the run\n\n",
            visible(&self.function),
            visible(&self.file),
            self.line,
            self.number
        ));
        for value in &self.values {
            more(
                &mut out,
                &format!("value {}:", visible(&value.name)),
                &escaped(&value.value.0),
            );
        }
        if self.values.is_empty() {
            out.push_str("  no values\n");
        }
        out.push('\n');
        more(&mut out, "the question:", &visible(&self.text));
        let foreign = self.foreign();
        if !foreign.is_empty() {
            out.push_str("\n  not plain ASCII, so look twice, one letter can look like another:\n");
            for line in wrapped(&foreign, 96) {
                out.push_str(&format!("    {line}\n"));
            }
        }
        out.push_str(&format!("\n  digest {}\n", self.digest()));
        out
    }

    /// Every character over ASCII that [`Request::shown`] shows as it is.
    fn foreign(&self) -> String {
        let mut seen: Vec<char> = Vec::new();
        let texts = [&self.text, &self.function, &self.file]
            .into_iter()
            .chain(self.program.iter().map(|file| &file.file))
            .chain(self.started.entry.iter())
            .chain(self.values.iter().flat_map(|v| [&v.name, &v.value.0]));
        for c in texts.flat_map(|text| text.chars()) {
            if !c.is_ascii() && !hidden(c) && !seen.contains(&c) {
                seen.push(c);
            }
            if seen.len() > 200 {
                return "more than 200 different characters".to_string();
            }
        }
        let shown: Vec<String> = seen
            .iter()
            .map(|c| format!("{c} U+{:04X}", *c as u32))
            .collect();
        shown.join("  ")
    }
}

/// The SHA-256 of a request's text.
pub fn digest_of(request: &str) -> String {
    sha256_hex(request.as_bytes())
}

/// `body` in lines of at most `width` characters.
fn wrapped(body: &str, width: usize) -> Vec<String> {
    let all: Vec<char> = body.chars().collect();
    all.chunks(width)
        .map(|line| line.iter().collect())
        .collect()
}

/// Whether a character is one a reader does not see, or that changes how
/// others are shown: controls and format characters, white space but the
/// plain space, blank letters, marks that are drawn over the letter before,
/// and what Rust's tables call not printable.
fn hidden(c: char) -> bool {
    crate::json::unprintable(c)
        || (c != ' ' && c.is_whitespace())
        || matches!(c as u32, 0x115F | 0x1160 | 0x2800 | 0x3164 | 0xFFA0 | 0xFE00..=0xFE0F | 0xE0000..=0xE0FFF)
        || (!c.is_ascii() && c.escape_debug().next() == Some('\\'))
}

/// `json`, JSON text, with each [`hidden`] character, and each space after
/// three others, as `\u` and its number: JSON of the same value.
pub(crate) fn escaped(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    let mut spaces = 0;
    for c in json.chars() {
        spaces = if c == ' ' { spaces + 1 } else { 0 };
        if hidden(c) || spaces > 3 {
            for unit in c.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// `text` as a JSON string in which nothing is hidden.
pub fn visible(text: &str) -> String {
    escaped(&serde_json::to_string(text).unwrap_or_default())
}

/// Yes or no.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Approved,
    Denied,
}

/// What a person answered. `mac` is the HMAC-SHA-256 of the JSON text of the
/// others, so a changed word, a longer time, or an answer moved to another
/// request is none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    approval: String,
    /// The digest of the request.
    pub request: String,
    pub answer: Verdict,
    /// Who answered, as the one who held the key said it.
    pub by: String,
    pub reason: Option<String>,
    pub at: String,
    pub until: String,
    mac: String,
}

impl Answer {
    /// The answer to the request of `digest`, given now and good for `valid`
    /// seconds.
    pub fn new(
        digest: &str,
        answer: Verdict,
        by: &str,
        reason: Option<&str>,
        now: u64,
        valid: u64,
        key: &ApprovalKey,
    ) -> Answer {
        let mut answer = Answer {
            approval: ANSWER.to_string(),
            request: digest.to_string(),
            answer,
            by: by.to_string(),
            reason: reason.map(str::to_string),
            at: time_text(now),
            until: time_text(now.saturating_add(valid.saturating_mul(1000))),
            mac: String::new(),
        };
        answer.mac = answer.mac_with(key);
        answer
    }

    fn mac_with(&self, key: &ApprovalKey) -> String {
        let mut plain = self.clone();
        plain.mac = String::new();
        let body = serde_json::to_string(&plain).unwrap_or_default();
        key.0.mac(format!("{ANSWER}\n{body}").as_bytes())
    }

    /// The file's text.
    pub fn to_text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default() + "\n"
    }

    /// The answer in `text` to the request of `digest`, when `key` made it.
    /// Nothing of an answer that is not is repeated.
    fn read(text: &str, digest: &str, key: &ApprovalKey) -> Result<Answer, &'static str> {
        let answer: Answer = serde_json::from_str(text).map_err(|_| "it is not an answer")?;
        if !same(answer.mac.as_bytes(), answer.mac_with(key).as_bytes()) {
            return Err("it was not made with the key of this run, or was changed since");
        }
        if answer.approval != ANSWER || answer.request != digest {
            return Err("it answers another request");
        }
        Ok(answer)
    }

    /// The name of the file that says that this answer was used.
    fn used_name(&self) -> String {
        format!("{}.used", self.mac)
    }
}

/// Whether two texts are the same, in a time that says nothing of where they
/// differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .fold(0u8, |differ, (a, b)| std::hint::black_box(differ | (a ^ b)))
            == 0
}

/// The key a person approves with, 32 to 4096 bytes of a file. Making one
/// withholds the file, and any that holds the same, from every program of
/// this process.
#[derive(Debug, Clone)]
pub struct ApprovalKey(AuditKey);

impl ApprovalKey {
    /// The error says what is wrong and nothing of what the file holds.
    pub fn read(file: &Path) -> Result<ApprovalKey, String> {
        AuditKey::read_as(file, Withheld::ApprovalKey).map(ApprovalKey)
    }

    /// The key as text, for the pipe between a server and its worker. Never
    /// for a command line, a message, or a log.
    pub fn expose_hex(&self) -> String {
        self.0.expose_hex()
    }

    pub fn from_hex(digits: &str, file: &Path) -> Result<ApprovalKey, String> {
        AuditKey::from_hex_as(digits, file, Withheld::ApprovalKey).map(ApprovalKey)
    }

    pub fn file(&self) -> &Path {
        self.0.file()
    }
}

/// The directory of requests and answers, and the key that answers are
/// checked with: what the person who starts a program gives it.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
    key: ApprovalKey,
}

/// What a run found when it looked for a person's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Found {
    Yes(Answer),
    No(Answer),
    /// Given, and its time is over.
    Expired(Answer),
    /// A yes that a run went on with before.
    Used(Answer),
    /// A file that is no answer, and why.
    Invalid(&'static str),
    Nothing,
}

impl Store {
    /// The store in `dir`, which is made if it is not there, for this user
    /// alone where the system knows that. From here on
    /// no program of this process can read or write anything in it.
    pub fn open(dir: &Path, key: ApprovalKey) -> Result<Store, String> {
        let mut new = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut new, 0o700);
        match new.create(dir) {
            Err(err) if err.kind() != std::io::ErrorKind::AlreadyExists => {
                return Err(err.to_string())
            }
            _ => {}
        }
        if !dir.is_dir() {
            return Err("it is not a directory".to_string());
        }
        let dir = crate::paths::canonicalize(dir).map_err(|err| err.to_string())?;
        withhold(&dir, Withheld::Approvals);
        Ok(Store { dir, key })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn key(&self) -> &ApprovalKey {
        &self.key
    }

    /// Keep a request for a person to read, and say where.
    pub(crate) fn keep(&self, digest: &str, text: &str) -> Result<PathBuf, String> {
        let file = self.dir.join(request_name(digest));
        let text = format!("{text}\n");
        if std::fs::read_to_string(&file).is_ok_and(|there| there == text) {
            return Ok(file);
        }
        replace(&file, &text).map(|()| file)
    }

    /// What a person said to the request of `digest`, at the time `now`.
    pub(crate) fn look(&self, digest: &str, now: u64) -> Found {
        let file = self.dir.join(answer_name(digest));
        let text = match read_small(&file) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Found::Nothing,
            Err(_) => return Found::Invalid("it cannot be read"),
        };
        let answer = match Answer::read(&text, digest, &self.key) {
            Ok(answer) => answer,
            Err(why) => return Found::Invalid(why),
        };
        let (Some(at), Some(until)) = (time_of(&answer.at), time_of(&answer.until)) else {
            return Found::Invalid("it has no time");
        };
        if at > now.saturating_add(CLOCK_SLACK) {
            return Found::Invalid(
                "it was given later than now, so the clock of one of the two machines is wrong",
            );
        }
        if now >= until {
            return Found::Expired(answer);
        }
        if answer.answer == Verdict::Denied {
            return Found::No(answer);
        }
        // Looked at again, and settled, by `take`.
        if self.dir.join(answer.used_name()).exists() {
            return Found::Used(answer);
        }
        Found::Yes(answer)
    }

    /// Use the yes `answer`, which nobody can do twice: of any number of runs
    /// that try, on this machine or on others that share the directory, the
    /// file is created by one. `Ok(false)` when it was used already.
    pub(crate) fn take(&self, answer: &Answer, now: u64) -> Result<bool, String> {
        let file = self.dir.join(answer.used_name());
        let mut made = match std::fs::File::create_new(&file) {
            Ok(made) => made,
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
            Err(err) => return Err(err.to_string()),
        };
        // On the disk before the program goes on.
        made.write_all(format!("{} {}\n", answer.request, time_text(now)).as_bytes())
            .and_then(|()| made.sync_all())
            .map_err(|err| err.to_string())?;
        Ok(true)
    }
}

/// The file of a request, and of the answer to it, in the directory.
pub fn request_name(digest: &str) -> String {
    format!("{digest}.request.json")
}

pub fn answer_name(digest: &str) -> String {
    format!("{digest}.answer.json")
}

/// What was answered before to the request of `digest` in `dir`, in a few
/// words, for the person who is asked it again. Only of an answer that `key`
/// made.
pub fn answered_before(dir: &Path, digest: &str, key: &ApprovalKey) -> Option<String> {
    let text = read_small(&dir.join(answer_name(digest))).ok()?;
    let answer = Answer::read(&text, digest, key).ok()?;
    let used = read_small(&dir.join(answer.used_name())).ok();
    let what = match (answer.answer, used) {
        (Verdict::Denied, _) => "denied".to_string(),
        (Verdict::Approved, None) => "approved, and not used yet,".to_string(),
        (Verdict::Approved, Some(used)) => {
            let when = used.split_whitespace().nth(1).unwrap_or("").to_string();
            format!("approved, and USED at {}, so the step was probably done once already; it was approved", visible(&when))
        }
    };
    Some(format!(
        "this same question was {what} by {} at {}",
        visible(&answer.by),
        answer.at
    ))
}

/// Write `text` to `file` so that a reader finds the old file or the whole
/// new one.
pub fn replace(file: &Path, text: &str) -> Result<(), String> {
    let new = file.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&new, text)
        .and_then(|()| std::fs::rename(&new, file))
        .map_err(|err| {
            let _ = std::fs::remove_file(&new);
            err.to_string()
        })
}

/// The text of a regular file that is no longer than a request.
pub fn read_small(file: &Path) -> std::io::Result<String> {
    let other = |what: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, what);
    if !std::fs::metadata(file)?.is_file() {
        return Err(other("it is not a regular file"));
    }
    let mut text = String::new();
    std::fs::File::open(file)?
        .take(MAX_REQUEST as u64 + 3)
        .read_to_string(&mut text)?;
    Ok(text)
}

/// The time, in milliseconds since 1970 in UTC.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

const DAY: u64 = 24 * 60 * 60 * 1000;

fn epoch() -> i64 {
    Date::from_ymd(1970, 1, 1).map_or(0, Date::ordinal)
}

/// `2026-12-25T10:00:00.123Z`.
pub fn time_text(ms: u64) -> String {
    let date = i64::try_from(ms / DAY)
        .ok()
        .and_then(|days| Date::from_ordinal(epoch() + days).ok());
    let (seconds, rest) = (ms % DAY / 1000, ms % 1000);
    format!(
        "{}T{:02}:{:02}:{:02}.{rest:03}Z",
        date.map_or_else(|| "9999-12-31".to_string(), Date::to_text),
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// The time [`time_text`] wrote, and no other spelling of one.
fn time_of(text: &str) -> Option<u64> {
    let (date, _) = text.split_once('T')?;
    let days = u64::try_from(Date::parse(date).ok()?.ordinal() - epoch()).ok()?;
    let digits = |range: std::ops::Range<usize>| text.get(range)?.parse::<u64>().ok();
    let ms = days * DAY
        + digits(11..13)? * 3_600_000
        + digits(14..16)? * 60_000
        + digits(17..19)? * 1000
        + digits(20..23)?;
    (time_text(ms) == text).then_some(ms)
}

/// What a run knows about approvals: the store the person who started it
/// gave, and what every request of it says ([`crate::run_source_with`] and
/// the calls fill that in; callers leave it empty).
#[derive(Debug, Clone, Default)]
pub struct Approvals {
    pub store: Option<Store>,
    pub(crate) asked: Option<Box<Asked>>,
}

#[derive(Debug, Clone)]
pub(crate) struct Asked {
    pub(crate) program: Vec<ProgramFile>,
    pub(crate) started: Started,
}

impl Approvals {
    /// Approvals from `store`, or none that could be given.
    pub fn from(store: Option<Store>) -> Approvals {
        Approvals { store, asked: None }
    }
}

impl Asked {
    /// What the requests of a run of `files` say, whose names are `shown`:
    /// a call of `entry` with the JSON text `arguments`, or a run with
    /// `args`. `None` when no file names `require_approval`, so that no other
    /// program is hashed for nothing.
    pub(crate) fn of(
        files: &[(String, String)],
        shown: impl FnOnce() -> Vec<String>,
        entry: Option<(&str, &str)>,
        args: &[String],
    ) -> Option<Box<Asked>> {
        let asks = |text: &str| text.contains(crate::ast::Builtin::RequireApproval.name());
        if !files.iter().any(|(_, text)| asks(text)) {
            return None;
        }
        let arguments = match entry {
            Some((_, arguments)) => arguments.to_string(),
            None => serde_json::to_string(args).unwrap_or_default(),
        };
        Some(Box::new(Asked {
            program: files
                .iter()
                .zip(shown())
                .map(|((_, text), file)| ProgramFile {
                    file,
                    sha256: sha256_hex(text.as_bytes()),
                })
                .collect(),
            started: Started {
                entry: entry.map(|(name, _)| name.to_string()),
                arguments_sha256: TextHash::of(&arguments).sha256,
            },
        }))
    }
}

/// Why a run stopped at a call of `require_approval`, in its report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    /// The digest of the request, and of the name of its files.
    pub digest: String,
    /// The exact text of the request, for the person who decides: a string,
    /// because a digest is of bytes. Left out where a server keeps it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<String>,
}
