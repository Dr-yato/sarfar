//! `sarfar approve` (v0.87): a person reads what a program asks and answers.
//! Also the two flags with which the person who starts a program lets it be
//! approved. The request and the answer are `sarfarc::approvals`; this file
//! reads no program and runs none.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use sarfarc::approvals::{self, Answer, ApprovalKey, Request, Store, Verdict};
use sarfarc::{io_diagnostic, render_human, Diagnostic};

/// `--approvals DIR` and `--approval-key-file FILE`.
#[derive(Default)]
pub struct Flags {
    pub dir: Option<PathBuf>,
    pub key_file: Option<PathBuf>,
}

impl Flags {
    pub fn flag(&mut self, arg: &str, args: &[String], index: &mut usize) -> Result<bool, String> {
        for (flag, slot) in [
            ("--approvals", &mut self.dir),
            ("--approval-key-file", &mut self.key_file),
        ] {
            if let Some(value) = crate::flag_value(flag, arg, args, index)? {
                crate::once(flag, slot.is_some())?;
                *slot = Some(PathBuf::from(value));
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The store the flags name, whose key and directory no program of this
    /// process can read from here on. The first error is of the command
    /// line, the second of a file.
    pub fn store(&self) -> Result<Result<Option<Store>, Box<Diagnostic>>, String> {
        let (dir, file) = match (&self.dir, &self.key_file) {
            (None, None) => return Ok(Ok(None)),
            (Some(dir), Some(file)) => (dir, file),
            (Some(_), None) => return Err("`--approvals DIR` needs the key that answers are checked with: give `--approval-key-file FILE` too".to_string()),
            (None, Some(_)) => return Err("`--approval-key-file` is the key of the answers in `--approvals DIR`: give `--approvals DIR` too".to_string()),
        };
        Ok(key(file).and_then(|key| {
            Store::open(dir, key).map(Some).map_err(|why| {
                let mut diagnostic = io_diagnostic(
                    &dir.display().to_string(),
                    &format!("approvals cannot be kept there: {why}, so nothing ran"),
                );
                diagnostic.suggested_fix = Some("Name a directory that this command may write to, and that nobody else may: `--approvals DIR`.".to_string());
                Box::new(diagnostic)
            })
        }))
    }
}

fn key(file: &Path) -> Result<ApprovalKey, Box<Diagnostic>> {
    ApprovalKey::read(file).map_err(|why| {
        let mut diagnostic = io_diagnostic(
            &approvals::file_name(&file.display().to_string()),
            &format!("{why}, so it is no key for approvals, and nothing was done"),
        );
        diagnostic.suggested_fix = Some(format!(
            "Name a file with {} to {} random bytes that only you can read, such as one written by `openssl rand -out approval.key 32`.",
            sarfarc::chain::MIN_KEY,
            sarfarc::chain::MAX_KEY
        ));
        Box::new(diagnostic)
    })
}

/// `30m`, `8h`, `2d` in seconds.
fn duration(text: &str) -> Result<u64, String> {
    let bad = || {
        format!("`--valid-for` needs a whole number above 0 followed by `m`, `h`, or `d`, and at most 30d, such as `--valid-for 8h`, found `{text}`")
    };
    let (digits, unit) = match text.char_indices().last() {
        Some((at, 'm')) => (&text[..at], 60),
        Some((at, 'h')) => (&text[..at], 60 * 60),
        Some((at, 'd')) => (&text[..at], 24 * 60 * 60),
        _ => return Err(bad()),
    };
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(bad());
    }
    digits
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(unit))
        .filter(|seconds| (1..=approvals::MAX_VALID).contains(seconds))
        .ok_or_else(bad)
}

/// A name or a reason that goes into the answer.
fn words(flag: &str, text: String, most: usize) -> Result<String, String> {
    if text.trim().is_empty() || text.chars().count() > most || text.chars().any(char::is_control) {
        return Err(format!(
            "`{flag}` needs a text of at most {most} characters on one line"
        ));
    }
    Ok(text)
}

/// `sarfar approve REQUEST --key-file KEY [options]`: 0 when an answer was
/// written, 1 when none was given, 3 when a file cannot be read or written.
pub fn approve(args: &[String]) -> Result<i32, String> {
    let (mut file, mut key_file, mut by, mut reason, mut valid) = (None, None, None, None, None);
    let (mut yes, mut deny) = (false, false);
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        let mut taken = false;
        for (flag, slot) in [
            ("--key-file", &mut key_file),
            ("--by", &mut by),
            ("--reason", &mut reason),
            ("--valid-for", &mut valid),
        ] {
            if let Some(value) = crate::flag_value(flag, arg, args, &mut index)? {
                crate::once(flag, slot.is_some())?;
                *slot = Some(value);
                taken = true;
                break;
            }
        }
        if taken {
        } else if arg == "--yes" {
            crate::once(arg, yes)?;
            yes = true;
        } else if arg == "--deny" {
            crate::once(arg, deny)?;
            deny = true;
        } else if arg.starts_with('-') {
            return Err(format!("unknown option `{}`", approvals::file_name(arg)));
        } else if file.is_some() {
            return Err(format!(
                "unexpected argument `{}`: one question is answered at a time",
                approvals::file_name(arg)
            ));
        } else {
            file = Some(arg.clone());
        }
        index += 1;
    }
    let file = file.ok_or("missing request (`sarfar approve <request> --key-file KEY`)")?;
    let key_file = key_file.ok_or("missing `--key-file KEY`, the key that `--approval-key-file` of the program's run names: an answer without it counts for nothing")?;
    if yes && deny {
        return Err("`--yes` and `--deny` cannot be used together".to_string());
    }
    if reason.is_some() && !deny {
        return Err("`--reason` says why a step is denied: give `--deny` too".to_string());
    }
    let valid = valid.map_or(Ok(approvals::DEFAULT_VALID), |text| duration(&text))?;
    let by = match by {
        Some(name) => words("--by", name, approvals::MAX_BY)?,
        None => ["USER", "USERNAME"]
            .into_iter()
            .filter_map(|name| std::env::var(name).ok())
            .find_map(|name| words("--by", name, approvals::MAX_BY).ok())
            .ok_or("missing `--by NAME`: who answers, for the log of the run")?,
    };
    let reason = reason
        .map(|text| words("--reason", text, approvals::MAX_REASON))
        .transpose()?;
    let asks = !yes && !deny;
    // Both ways: who types an answer has to see the question.
    if asks && !(std::io::stdin().is_terminal() && std::io::stdout().is_terminal()) {
        return Err("there is no terminal to ask on: look at the request here with a terminal, or answer with `--yes` or `--deny`".to_string());
    }
    let stopped = |diagnostic: Diagnostic| {
        eprint!("{}", render_human(&[diagnostic]));
        Ok(3)
    };
    let key = match key(Path::new(&key_file)) {
        Ok(key) => key,
        Err(diagnostic) => return stopped(*diagnostic),
    };
    let path = Path::new(&file);
    let request = approvals::read_small(path)
        .map_err(|err| err.to_string())
        .and_then(|text| Request::read(&text));
    let request = match request {
        Ok(request) => request,
        Err(why) => {
            let name = approvals::file_name(&file);
            let mut diagnostic = io_diagnostic(&name, &format!("{why}, so nothing was answered"));
            diagnostic.suggested_fix = Some("Name the `.request.json` file that a run wrote into the directory of `--approvals DIR`, or a file with the exact text of `approval.request` in the report of a run.".to_string());
            return stopped(diagnostic);
        }
    };
    let digest = request.digest();
    let dir = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut shown = request.shown();
    if let Some(before) = approvals::answered_before(dir, &digest, &key) {
        shown.push_str(&format!("\n  NOTE: {before}\n"));
    }
    crate::write_streams(&shown, "");
    let verdict = if yes {
        Verdict::Approved
    } else if deny {
        Verdict::Denied
    } else {
        print!(
            "\n{}\nApprove this? Type `yes` or `no`: ",
            approvals::set_in(&approvals::visible(&request.text))
        );
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        match line.trim() {
            "yes" => Verdict::Approved,
            "no" => Verdict::Denied,
            _ => {
                println!("nothing was answered");
                return Ok(1);
            }
        }
    };
    let answer = Answer::new(
        &digest,
        verdict,
        &by,
        reason.as_deref(),
        approvals::now(),
        valid,
        &key,
    );
    let to = dir.join(approvals::answer_name(&digest));
    if let Err(why) = approvals::replace(&to, &answer.to_text()) {
        return stopped(io_diagnostic(
            &approvals::file_name(&to.display().to_string()),
            &format!("the answer could not be written: {why}"),
        ));
    }
    println!(
        "{} by {} until {}{}: {}",
        match verdict {
            Verdict::Approved => "approved",
            Verdict::Denied => "denied",
        },
        approvals::visible(&by),
        answer.until,
        match verdict {
            Verdict::Approved => ", for one time",
            Verdict::Denied => "",
        },
        approvals::file_name(&to.display().to_string())
    );
    Ok(0)
}
