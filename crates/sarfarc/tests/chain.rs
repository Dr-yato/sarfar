//! The hash chain of the audit log (`docs/audit.md`, "The hash chain"),
//! attacked: every way a file can be changed after the run is tried on a
//! real log, and the check must name the line and never call the result
//! intact. The bytes are pinned by hand-computed values, and by an
//! independent script in `crates/sarfar/tests/audit_chain.rs`.

use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use sarfarc::audit::{summarize, summarize_from};
use sarfarc::chain::{verify, AuditKey, ChainStatus, Change, Verification, MAX_LINE};
use sarfarc::{
    call_source_with, check_source_with, render_human, run_source_with, Access, AuditOptions,
    AuditTo, Imports, RunOptions, DEFAULT_AUDIT_BYTES,
};

#[path = "support/canary.rs"]
mod canary;

const SOURCE: &str = "main {\n    a := mul(money(1.05d, \"EUR\"), 0.5d, Rounding.HalfUp)\n    b := mul(money(2.05d, \"EUR\"), 0.5d, Rounding.HalfUp)\n    c := mul(money(3.05d, \"EUR\"), 0.5d, Rounding.HalfUp)\n    echo(\"{a} {b} {c}\")\n}\n";

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "sarfar-chain-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&path).unwrap();
    sarfarc::paths::canonicalize(&path).unwrap()
}

/// `path` inside a SARFAR string literal.
fn lit(path: &Path) -> String {
    path.display().to_string().replace('\\', "\\\\")
}

fn audited() -> RunOptions {
    RunOptions {
        audit: Some(AuditOptions {
            to: AuditTo::Report,
            max_records: 1000,
            max_bytes: DEFAULT_AUDIT_BYTES,
        }),
        ..RunOptions::default()
    }
}

/// The log of `source` as its file, and its seal.
fn log_with(source: &str, options: &RunOptions) -> (String, String) {
    let report = run_source_with("p.sfr", source, options);
    let text = report.audit.iter().map(|record| record.line()).collect();
    (text, *report.audit_seal.expect("a seal"))
}

fn log() -> (String, String) {
    log_with(SOURCE, &audited())
}

fn check(text: &str) -> Verification {
    verify(text.as_bytes(), None, None).unwrap()
}

/// `text` is altered at `line` by `change`, with and without its seal, and
/// is never summed.
fn altered(text: &str, line: u64, change: Change) {
    let (_, seal) = log();
    for seal in [None, Some(seal.as_str())] {
        let found = verify(text.as_bytes(), None, seal).unwrap();
        assert_eq!(
            (found.status, found.line, found.change),
            (ChainStatus::Altered, Some(line), Some(change)),
            "{found:?}\n{text}"
        );
        assert_eq!(found.exit_code(), 1);
        assert_eq!(found.records, line - 1);
        assert!(found.message.starts_with(&format!("line {line}: ")));
    }
    let refused = summarize(text).unwrap_err();
    assert!(refused.starts_with(&format!("line {line}: ")), "{refused}");
}

fn join(lines: &[&str]) -> String {
    lines.iter().map(|line| format!("{line}\n")).collect()
}

#[test]
fn an_untouched_log_is_intact_and_its_seal_is_the_last_hash() {
    let (text, seal) = log();
    let found = verify(text.as_bytes(), None, Some(&seal)).unwrap();
    assert_eq!(found.status, ChainStatus::Intact, "{found:?}");
    assert_eq!(found.exit_code(), 0);
    assert_eq!(found.records, 5);
    assert_eq!(found.seal.as_deref(), Some(seal.as_str()));
    assert_eq!(found.seal_matches, Some(true));
    assert_eq!(found.chain.as_deref(), Some("sha256-v1"));
    assert!(text.ends_with(&format!(",\"hash\":\"{seal}\"}}\n")));
    // Without a seal the output says what is not shown.
    let human = check(&text).render_human();
    assert!(human.starts_with("intact and complete: "), "{human}");
    assert!(human.contains("can compute this chain again"), "{human}");
    // The seal in capitals is the same number.
    let upper = verify(text.as_bytes(), None, Some(&seal.to_uppercase())).unwrap();
    assert_eq!(upper.status, ChainStatus::Intact);
    let summary = summarize(&text).unwrap();
    assert_eq!(summary.chain, ChainStatus::Intact);
    assert_eq!(summary.seal.as_deref(), Some(seal.as_str()));
    assert!(summary
        .render_human()
        .contains(&format!("chain: intact, seal {seal}\n")));
    // The same run gives the same bytes and the same seal.
    assert_eq!(log(), (text, seal));
}

#[test]
fn every_record_edited_removed_repeated_or_moved_is_found() {
    let (text, _) = log();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 5);
    for i in 0..lines.len() {
        let at = i as u64 + 1;
        // One byte of the record, or of its hash.
        let edited = match i {
            0 => lines[0].replacen("\"strict\":false", "\"strict\":true", 1),
            4 => lines[4].replacen("\"dropped\":0", "\"dropped\":1", 1),
            _ => lines[i].replacen("\"result\":\"", "\"result\":\"9", 1),
        };
        assert_ne!(edited, lines[i]);
        let mut changed = lines.clone();
        changed[i] = &edited;
        altered(&join(&changed), at, Change::Edited);
        let digit = lines[i].len() - 3;
        let other = if lines[i].as_bytes()[digit] == b'0' {
            "1"
        } else {
            "0"
        };
        let edited = format!("{}{other}{}", &lines[i][..digit], &lines[i][digit + 1..]);
        let mut changed = lines.clone();
        changed[i] = &edited;
        altered(&join(&changed), at, Change::Edited);
        // Removed. (The last one is a log cut short, below.)
        if i < 4 {
            let mut changed = lines.clone();
            changed.remove(i);
            let change = if i == 0 {
                Change::StartMissing
            } else {
                Change::Removed
            };
            altered(&join(&changed), at, change);
        }
        // Repeated.
        let mut changed = lines.clone();
        changed.insert(i, lines[i]);
        let change = match i {
            0 => Change::AnotherLog,
            4 => Change::Appended,
            _ => Change::Repeated,
        };
        altered(&join(&changed), at + 1, change);
        // A copy put further down.
        if i > 0 && i < 3 {
            let mut changed = lines.clone();
            changed.insert(i + 2, lines[i]);
            altered(&join(&changed), at + 2, Change::OutOfPlace);
        }
        // Swapped with the next.
        if i > 0 && i < 3 {
            let mut changed = lines.clone();
            changed.swap(i, i + 1);
            altered(&join(&changed), at, Change::Removed);
        }
        // Without its hash.
        let bare = format!("{}}}", &lines[i][..lines[i].len() - 75]);
        let mut changed = lines.clone();
        changed[i] = &bare;
        altered(&join(&changed), at, Change::HashMissing);
        // A line of something else, an empty one too, put before it.
        for foreign in ["", "x", "{}", "[1]", "{\"record\":\"rounding\"}"] {
            let mut changed = lines.clone();
            changed.insert(i, foreign);
            let text = join(&changed);
            let found = check(&text);
            if i == 0 {
                // Nothing says that this was a log.
                assert_eq!(found.status, ChainStatus::NotChained);
                assert_eq!(found.exit_code(), 1);
            } else {
                altered(&text, at, Change::NotARecord);
            }
        }
    }
    // Removed and numbered again, with every later hash left.
    let renumbered: Vec<String> = [0, 2, 3, 4]
        .iter()
        .enumerate()
        .map(|(new, old)| {
            lines[*old].replacen(
                &format!("\"seq\":{}", old + 1),
                &format!("\"seq\":{}", new + 1),
                1,
            )
        })
        .collect();
    let renumbered: Vec<&str> = renumbered.iter().map(String::as_str).collect();
    altered(&join(&renumbered), 2, Change::Edited);
}

#[test]
fn a_log_that_is_cut_short_is_never_complete() {
    let (text, seal) = log();
    let lines: Vec<&str> = text.lines().collect();
    // At every byte: never intact, with or without the seal, and never a
    // panic. Cut after a whole line the chain holds and the log has no end.
    for cut in 0..text.len() {
        let part = &text[..cut];
        let found = check(part);
        assert_ne!(found.status, ChainStatus::Intact, "cut at {cut}");
        assert_ne!(found.exit_code(), 0);
        let sealed = verify(part.as_bytes(), None, Some(&seal)).unwrap();
        assert_ne!(sealed.exit_code(), 0, "cut at {cut}");
        assert_ne!(sealed.exit_code(), 4, "cut at {cut}: {sealed:?}");
    }
    for keep in 1..5 {
        let part = join(&lines[..keep]);
        let found = check(&part);
        assert_eq!(found.status, ChainStatus::Incomplete);
        assert_eq!(found.reason.as_deref(), Some("no_end"));
        assert_eq!(found.records, keep as u64);
        assert_eq!(found.exit_code(), 4);
        // The seal tells a cut from a run that was stopped.
        let found = verify(part.as_bytes(), None, Some(&seal)).unwrap();
        assert_eq!(found.status, ChainStatus::Altered);
        assert_eq!(found.change, Some(Change::OtherSeal));
        let summary = summarize(&part).unwrap();
        assert_eq!(summary.status, "incomplete");
        assert_eq!(summary.chain, ChainStatus::Intact);
        // Half a line after them.
        let half = format!("{part}{}", &lines[keep][..lines[keep].len() / 2]);
        let found = check(&half);
        assert_eq!(found.status, ChainStatus::Incomplete);
        assert_eq!(found.reason.as_deref(), Some("unfinished_line"));
        let summary = summarize(&half).unwrap();
        assert_eq!(summary.reason.as_deref(), Some("unfinished_line"));
        assert!(summary
            .render_human()
            .contains("INCOMPLETE: the last line is not finished"));
        // After a log that was sealed there, it was added.
        let own = check(&part).seal.unwrap();
        let found = verify(half.as_bytes(), None, Some(&own)).unwrap();
        assert_eq!(found.change, Some(Change::Appended));
        assert_eq!(found.line, Some(keep as u64 + 1));
    }
    // Only the last line end is gone.
    altered(&text[..text.len() - 1], 5, Change::LineEnd);
}

#[test]
fn nothing_can_follow_the_end() {
    let (text, seal) = log();
    let last = text.lines().last().unwrap();
    for added in ["\n", "x", "x\n", " ", "{}\n", &format!("{last}\n"), last] {
        altered(&format!("{text}{added}"), 6, Change::Appended);
    }
    // A record that does follow by the rules, an `aborted` one, is the
    // supervisor's to add; anybody can compute it without a key, and only
    // the seal tells.
    let aborted = sarfarc::audit::AuditRecord::Aborted {
        seq: 6,
        reason: "memory".into(),
        diagnostic: "SFR-E0112".into(),
        chain: None,
    };
    let (line, _) = sarfarc::chain::Chain::after(Some(seal.clone()), None)
        .line(&aborted)
        .unwrap();
    let longer = format!("{text}{line}");
    let found = check(&longer);
    assert_eq!(found.status, ChainStatus::Incomplete);
    assert_eq!(found.reason.as_deref(), Some("memory"));
    let found = verify(longer.as_bytes(), None, Some(&seal)).unwrap();
    assert_eq!(
        (found.status, found.line, found.change),
        (ChainStatus::Altered, Some(6), Some(Change::Appended))
    );
    altered(&format!("{longer}{line}"), 7, Change::Appended);
}

#[test]
fn two_logs_cannot_be_spliced() {
    let (one, seal) = log();
    let (two, other) = log_with(&SOURCE.replace("1.05d", "7.05d"), &audited());
    let (a, b): (Vec<&str>, Vec<&str>) = (one.lines().collect(), two.lines().collect());
    for at in 1..5 {
        let mut spliced = a[..at].to_vec();
        spliced.extend(&b[at..]);
        altered(&join(&spliced), at as u64 + 1, Change::Edited);
    }
    altered(&format!("{one}{two}"), 6, Change::Appended);
    altered(&format!("{}{two}", join(&a[..3])), 4, Change::AnotherLog);
    // Another whole log in its place: only the seal tells.
    assert_eq!(check(&two).status, ChainStatus::Intact);
    let found = verify(two.as_bytes(), None, Some(&seal)).unwrap();
    assert_eq!(found.change, Some(Change::OtherSeal));
    assert_ne!(seal, other);
}

#[test]
fn converted_line_ends_and_a_byte_order_mark_are_named() {
    let (text, _) = log();
    altered(&text.replace('\n', "\r\n"), 1, Change::LineEnd);
    let lines: Vec<&str> = text.lines().collect();
    let one = format!("{}\r", lines[2]);
    altered(
        &join(&[lines[0], lines[1], &one, lines[3], lines[4]]),
        3,
        Change::LineEnd,
    );
    altered(&format!("\u{feff}{text}"), 1, Change::Edited);
    // Spaces that a JSON formatter puts in change nothing of the values,
    // and are found all the same.
    altered(
        &text.replacen("\"seq\":2,", "\"seq\": 2,", 1),
        2,
        Change::Edited,
    );
}

/// Without a key whoever writes the whole file can compute the chain: the
/// check of the chain passes, the rules of the log still hold it to a
/// shape, and the seal finds it.
#[test]
fn a_chain_computed_again_is_found_by_its_seal() {
    use sarfarc::audit::AuditRecord;
    let (text, seal) = log();
    let records = |text: &str| -> Vec<AuditRecord> {
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    };
    let again = |records: &[AuditRecord]| {
        let mut chain = sarfarc::chain::Chain::after(None, None);
        let mut out = String::new();
        for record in records {
            let (line, hash) = chain.line(record).unwrap();
            out.push_str(&line);
            chain.wrote(hash);
        }
        out
    };
    assert_eq!(again(&records(&text)), text);
    let mut forged = records(&text);
    if let AuditRecord::Rounding { result, .. } = &mut forged[1] {
        *result = "9999.99".into();
    }
    let forged = again(&forged);
    assert_eq!(check(&forged).status, ChainStatus::Intact);
    let found = verify(forged.as_bytes(), None, Some(&seal)).unwrap();
    assert_eq!(found.change, Some(Change::OtherSeal));
    // A record taken out: the total of `end` is another.
    let mut fewer = records(&text);
    fewer.remove(3);
    if let AuditRecord::End { seq, .. } = &mut fewer[3] {
        *seq = 4;
    }
    let found = check(&again(&fewer));
    assert_eq!(
        (found.line, found.change),
        (Some(4), Some(Change::WrongTotal))
    );
    // A log with no header, and one with two.
    let mut headless = records(&text)[1..2].to_vec();
    if let AuditRecord::Rounding { seq, .. } = &mut headless[0] {
        *seq = 1;
    }
    let found = check(&again(&headless));
    assert_eq!(
        (found.line, found.change),
        (Some(1), Some(Change::StartMissing))
    );
}

#[test]
fn a_log_without_a_chain_is_never_intact() {
    let (text, seal) = log();
    // A log as v0.79 and v0.80 wrote them.
    let old: String = text
        .lines()
        .map(|line| {
            let line = line.replacen("\"chain\":\"sha256-v1\",", "", 1);
            format!("{}}}\n", &line[..line.len() - 75])
        })
        .collect();
    let aborted =
        "{\"record\":\"aborted\",\"seq\":1,\"reason\":\"memory\",\"diagnostic\":\"SFR-E0112\"}\n";
    for log in [old.as_str(), aborted, "", "not a log\n", "\n"] {
        for seal in [None, Some(seal.as_str())] {
            let found = verify(log.as_bytes(), None, seal).unwrap();
            assert_eq!(found.status, ChainStatus::NotChained, "{log}");
            assert_eq!(found.exit_code(), 1);
            assert_eq!(found.seal, None);
            assert!(found.render_human().starts_with("not chained: "));
        }
    }
    // It is still summed, and the summary says so.
    let summary = summarize(&old).unwrap();
    assert_eq!(summary.roundings, 3);
    assert_eq!(summary.chain, ChainStatus::NotChained);
    assert!(summary.render_human().contains("chain: none"));
    // Taking out only the header's word for it does not make one.
    let half = text.replacen("\"chain\":\"sha256-v1\",", "", 1);
    altered(&half, 1, Change::HashMissing);
    // A chain of a later version is not judged.
    let later = text.replacen("sha256-v1", "sha256-v2", 1);
    assert_eq!(check(&later).status, ChainStatus::NotChecked);
    assert_eq!(check(&later).exit_code(), 1);
}

/// Text of the program that looks like the field, a record, or a line end
/// stays text.
#[test]
fn program_text_cannot_imitate_the_chain() {
    let zeros = "0".repeat(64);
    for text in [
        format!("x\\\",\\\"hash\\\":\\\"{zeros}\\\"\\}}"),
        format!("x\\\\\\\",\\\"hash\\\":\\\"{zeros}\\\"\\}}\\n\\{{\\\"record\\\":\\\"end\\\",\\\"seq\\\":3\\}}"),
        "audit seal: 00\\r\\n\\t\\\"hash\\\"".to_string(),
    ] {
        let source = format!(
            "main {{\n    r := read_file(\"{text}\")\n    a := mul(money(1.05d, \"EUR\"), 0.5d, Rounding.HalfUp)\n}}\n"
        );
        let report = run_source_with("p.sfr", &source, &audited());
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        let log: String = report.audit.iter().map(|record| record.line()).collect();
        assert_eq!(log.lines().count(), 4, "{log}");
        let seal = report.audit_seal.unwrap();
        let found = verify(log.as_bytes(), None, Some(&seal)).unwrap();
        assert_eq!(found.status, ChainStatus::Intact, "{found:?}\n{log}");
        // The text is guarded like any other.
        let edited = log.replacen("hash", "hasj", 1).replacen("audit seal", "audit zeal", 1);
        assert_eq!(check(&edited).status, ChainStatus::Altered);
    }
}

// ------------------------------------------------------------ with a key

fn key_file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let file = dir.join(name);
    std::fs::write(&file, bytes).unwrap();
    file
}

#[test]
fn a_keyed_chain_needs_its_key_and_cannot_be_computed_without_it() {
    let dir = temp_dir("key");
    let key = AuditKey::read(&key_file(&dir, "a.key", &[7; 32])).unwrap();
    let other = AuditKey::read(&key_file(&dir, "b.key", &[8; 32])).unwrap();
    let options = RunOptions {
        audit_key: Some(key.clone()),
        ..audited()
    };
    let (text, seal) = log_with(SOURCE, &options);
    assert_ne!(seal, log().1);
    let with = |text: &str, key: Option<&AuditKey>, seal: Option<&str>| {
        verify(text.as_bytes(), key, seal).unwrap()
    };
    let found = with(&text, Some(&key), Some(&seal));
    assert_eq!(found.status, ChainStatus::Intact, "{found:?}");
    assert_eq!(found.chain.as_deref(), Some("hmac-sha256-v1"));
    // No key, another key.
    assert_eq!(
        with(&text, None, Some(&seal)).status,
        ChainStatus::NotChecked
    );
    let found = with(&text, Some(&other), None);
    assert_eq!((found.status, found.line), (ChainStatus::Altered, Some(1)));
    assert!(found.message.contains("the key is not the one"));
    // The log written again without the key, in each way there is.
    let (plain, _) = log();
    assert_eq!(
        with(&plain, Some(&key), None).status,
        ChainStatus::NotChecked
    );
    let renamed = plain.replacen("sha256-v1", "hmac-sha256-v1", 1);
    assert_eq!(
        with(&renamed, Some(&key), None).status,
        ChainStatus::Altered
    );
    let edited = text.replacen("\"result\":\"", "\"result\":\"9", 1);
    let found = with(&edited, Some(&key), None);
    assert_eq!((found.line, found.change), (Some(2), Some(Change::Edited)));
    // Cut off: the key does not tell, the seal does.
    let cut: String = text
        .lines()
        .take(3)
        .map(|line| format!("{line}\n"))
        .collect();
    assert_eq!(with(&cut, Some(&key), None).status, ChainStatus::Incomplete);
    assert_eq!(
        with(&cut, Some(&key), Some(&seal)).status,
        ChainStatus::Altered
    );
    // The summary, with the key and without.
    let summary = summarize_from(text.as_bytes(), Some(&key)).unwrap();
    assert_eq!(summary.chain, ChainStatus::Intact);
    let summary = summarize(&text).unwrap();
    assert_eq!(summary.chain, ChainStatus::NotChecked);
    assert!(summary.render_human().contains("chain: NOT CHECKED"));
    assert!(summarize_from(edited.as_bytes(), Some(&key)).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

/// The bytes of the format, pinned: two records whose hashes Python's
/// `hashlib` and `hmac` worked out from the definition in `docs/audit.md`,
/// without a key and with one shorter than a block of the hash, as long,
/// and longer.
#[test]
fn the_hashes_are_the_documented_ones() {
    use sarfarc::audit::AuditRecord;
    let dir = temp_dir("vectors");
    let aborted = |seq: u64, reason: &str, id: &str, chain: Option<String>| AuditRecord::Aborted {
        seq,
        reason: reason.into(),
        diagnostic: id.into(),
        chain,
    };
    for (key, first, second) in [
        (
            None,
            "9148b700795676b871980868d695d9dda62b6349c679afbe5ff421de0bed0377",
            "179b24b0ecf35c63fee3e209bc61b36e21e106a18c9ae5b124a3b1edf10f6567",
        ),
        (
            Some(32),
            "00c1ab91b05d72e37b2da674244936c88f6a9370b7da02fdd78cc21085e03b44",
            "afe668952546a6bd7af4c1e801033bfaa6d5a38937c40b863530b5d9adb1a625",
        ),
        (
            Some(64),
            "c58c66a4c2ab684b594af0452c79bc7563dfa178b7ff3c796796a532747523fd",
            "e75ba5e1863109c1e299322ac8f8209d2904a5491e0b47aa83190a6bc8d22440",
        ),
        (
            Some(100),
            "90a36c8a2d7b8d781ca31e833c9da0974bb36ae3c7e85dffd95a992d8c11743d",
            "a455a1540962f78c0373a49bd16780a927f6c1caaae1404cf3c56c32399ac4df",
        ),
    ] {
        let key = key.map(|n| AuditKey::of(&vec![b'k'; n], &dir.join("k")).unwrap());
        let name = sarfarc::chain::Chain::name(key.as_ref());
        let mut chain = sarfarc::chain::Chain::after(None, key.clone());
        let (line, hash) = chain
            .line(&aborted(1, "memory", "SFR-E0112", Some(name.clone())))
            .unwrap();
        assert_eq!(hash, first);
        assert_eq!(
            line,
            format!("{{\"record\":\"aborted\",\"seq\":1,\"reason\":\"memory\",\"diagnostic\":\"SFR-E0112\",\"chain\":\"{name}\",\"hash\":\"{first}\"}}\n")
        );
        chain.wrote(hash);
        let (_, hash) = chain.line(&aborted(2, "lost", "SFR-E0113", None)).unwrap();
        assert_eq!(hash, second);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_key_is_all_of_its_files_bytes_and_a_bad_one_is_refused_without_a_word_of_it() {
    let dir = temp_dir("bad-key");
    let mut seals = std::collections::BTreeSet::new();
    for bytes in [
        vec![b'k'; 32],
        [vec![b'k'; 32], vec![b'\n']].concat(),
        vec![b'k'; 63],
        vec![b'k'; 64],
        vec![b'k'; 65],
        vec![b'k'; 4096],
    ] {
        let key = AuditKey::read(&key_file(&dir, "k", &bytes)).unwrap();
        let options = RunOptions {
            audit_key: Some(key.clone()),
            ..audited()
        };
        let (text, seal) = log_with(SOURCE, &options);
        assert!(seals.insert(seal));
        // Through the pipe of a server's worker it is the same key.
        let piped = AuditKey::from_hex(&key.expose_hex(), &dir.join("k")).unwrap();
        let found = verify(text.as_bytes(), Some(&piped), None).unwrap();
        assert_eq!(found.status, ChainStatus::Intact);
        assert!(!format!("{options:?}").contains("kkkk"));
        assert!(!format!("{options:?}").contains("107, 107"));
    }
    for (bytes, says) in [
        (b"hunter2-hunter2".to_vec(), "it holds 15 bytes"),
        (Vec::new(), "it holds 0 bytes"),
        (vec![b'k'; 4097], "more than 4096 bytes"),
    ] {
        let refused = AuditKey::read(&key_file(&dir, "bad", &bytes)).unwrap_err();
        assert!(refused.contains(says), "{refused}");
        assert!(!refused.contains("hunter2"));
    }
    assert!(AuditKey::read(&dir.join("none")).is_err());
    assert!(AuditKey::read(&dir).is_err());
    assert!(AuditKey::from_hex("0g", &dir.join("k")).is_err());
    assert!(AuditKey::from_hex("012", &dir.join("k")).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

/// Every door through which a program, or what is said about one, could
/// show the key's file: `read_file`, `write_file`, each spelling of the
/// path, an import, a manifest, and a run that has no log at all.
#[test]
fn no_program_reaches_the_file_of_the_key() {
    let dir = temp_dir("key-doors");
    let secret = "KEYKEY-0123456789-0123456789-0123456789";
    let file = key_file(&dir, "audit.key", secret.as_bytes());
    let key = AuditKey::read(&file).unwrap();
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    #[allow(unused_mut)]
    let mut names = vec![file.clone(), dir.join("sub").join("..").join("audit.key")];
    // A second name for the file: Unix only, where links need no right.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&file, dir.join("soft")).unwrap();
        std::fs::hard_link(&file, dir.join("hard")).unwrap();
        names.extend([dir.join("soft"), dir.join("hard")]);
    }
    let grants = RunOptions {
        read: Access::Everywhere,
        write: Access::Everywhere,
        ..RunOptions::default()
    };
    let keyed = RunOptions {
        audit: audited().audit,
        audit_key: Some(key),
        ..grants.clone()
    };
    for name in &names {
        let source = format!(
            "main {{\n    match read_file(\"{path}\") {{\n        Ok(value) {{ echo(\"read {{value}}\") }}\n        Err(error) {{ echo(error) }}\n    }}\n    match write_file(\"{path}\", \"mine\") {{\n        Ok(value) {{ echo(\"wrote\") }}\n        Err(error) {{ echo(error) }}\n    }}\n}}\n",
            path = lit(name)
        );
        for options in [&grants, &keyed] {
            let report = run_source_with("p.sfr", &source, options);
            assert!(report.ok, "{}", render_human(&report.diagnostics));
            let lines: Vec<&str> = report.stdout.lines().collect();
            assert_eq!(lines.len(), 2, "{}", report.stdout);
            assert!(
                lines
                    .iter()
                    .all(|line| line.contains("holds the host's key")),
                "{}",
                report.stdout
            );
            assert!(!serde_json::to_string(&report).unwrap().contains("KEYKEY"));
        }
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap(), secret);
    // An import would show a line of the file in its diagnostic.
    let options = RunOptions {
        imports: Imports::Under(dir.clone()),
        ..RunOptions::default()
    };
    let report = check_source_with("p.sfr", "import \"audit.key\"\n\nmain {\n}\n", &options);
    assert!(!report.ok);
    let shown = render_human(&report.diagnostics);
    assert!(shown.contains("cannot import `audit.key`"), "{shown}");
    assert!(!shown.contains("KEYKEY"), "{shown}");
    // So would a manifest, or a lock.
    #[cfg(unix)]
    {
        let package = dir.join("package");
        std::fs::create_dir_all(&package).unwrap();
        std::os::unix::fs::symlink(&file, package.join("sarfar.toml")).unwrap();
        let options = RunOptions {
            imports: Imports::Under(package),
            ..RunOptions::default()
        };
        let report = check_source_with("p.sfr", "main {\n}\n", &options);
        assert!(!report.ok);
        assert!(!render_human(&report.diagnostics).contains("KEYKEY"));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// The canary corpus, run with a log chained with a key and without: no
/// secret is in a line, a seal, or what the check says of them.
#[test]
fn no_chained_log_shows_a_secret() {
    std::env::set_var(canary::VAR, canary::CANARY);
    let dir = temp_dir("canary");
    let key = AuditKey::read(&key_file(&dir, "k", canary::CANARY.repeat(2).as_bytes())).unwrap();
    let mut seen = 0;
    for program in canary::corpus() {
        for key in [None, Some(key.clone())] {
            let options = RunOptions {
                env: sarfarc::EnvAccess::Names(vec![canary::VAR.into()]),
                audit_key: key.clone(),
                ..audited()
            };
            let mut logs = Vec::new();
            if !program.tests {
                let report = run_source_with(&program.name, &program.source, &options);
                logs.push((report.audit.into_vec(), report.audit_seal.map(|seal| *seal)));
            }
            for (function, arguments) in canary::calls(&program) {
                let report = call_source_with(
                    &program.name,
                    &program.source,
                    &function,
                    &arguments,
                    &options,
                    false,
                );
                logs.push((report.audit, report.audit_seal));
            }
            for (records, seal) in logs {
                if records.is_empty() {
                    continue;
                }
                let text: String = records.iter().map(|record| record.line()).collect();
                let found = verify(text.as_bytes(), key.as_ref(), seal.as_deref()).unwrap();
                assert_eq!(found.exit_code(), 0, "{}: {found:?}", program.name);
                let all = format!("{text}{}{seal:?}", serde_json::to_string(&found).unwrap());
                canary::assert_absent(&all, &format!("the chained log of {}", program.name));
                seen += 1;
            }
        }
    }
    assert!(seen >= 20, "{seen}");
    std::fs::remove_dir_all(dir).unwrap();
}

// ------------------------------------------------------- the header, size

#[test]
fn the_header_says_what_ran_and_what_it_was_given() {
    let dir = temp_dir("header");
    let main = "import \"lib/rates.sfr\"\n\nmain {\n    echo(rate())\n}\n";
    let lib = "rate() -> decimal {\n    return 0.19d\n}\n";
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(dir.join("main.sfr"), main).unwrap();
    std::fs::write(dir.join("lib").join("rates.sfr"), lib).unwrap();
    let path = dir.join("main.sfr").display().to_string();
    let base = audited();
    let header = |options: &RunOptions| {
        let report = run_source_with(&path, main, options);
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        serde_json::to_value(&report.audit[0]).unwrap()
    };
    let plain = header(&base);
    assert_eq!(plain["chain"], "sha256-v1");
    assert_eq!(plain["files"][0]["file"], "main.sfr");
    assert_eq!(plain["files"][0]["bytes"], main.len());
    assert_eq!(plain["files"][1]["file"], "lib/rates.sfr");
    assert_eq!(plain["files"][1]["bytes"], lib.len());
    assert_eq!(plain["limits"]["max_source"], 16 << 20);
    assert!(plain["limits"].get("hard").is_none());
    assert_eq!(
        plain["access"],
        serde_json::json!({"read": null, "write": null, "env": null})
    );
    let given = header(&RunOptions {
        read: Access::Under(vec![dir.join("data"), dir.clone()]),
        write: Access::Everywhere,
        env: sarfarc::EnvAccess::Names(vec!["HOME".into()]),
        max_source: Some(5000),
        ..base.clone()
    });
    assert_eq!(
        given["access"],
        serde_json::json!({"read": ["data", "."], "write": "*", "env": ["HOME"]})
    );
    assert_eq!(given["limits"]["max_source"], 5000);
    // No path of the host is in it.
    let text = given.to_string();
    assert!(
        !text.contains(&*dir.file_name().unwrap().to_string_lossy()),
        "{text}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// A line of any length costs the check a fixed amount of memory, and one
/// byte after another without a line end is not read on for ever.
#[test]
fn a_line_longer_than_any_record_is_refused_after_a_bounded_read() {
    struct Counted<R>(R, std::rc::Rc<std::cell::Cell<usize>>);
    impl<R: Read> Read for Counted<R> {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            let read = self.0.read(out)?;
            self.1.set(self.1.get() + read);
            Ok(read)
        }
    }
    let (text, _) = log();
    let first = format!("{}\n", text.lines().next().unwrap());
    let read = std::rc::Rc::new(std::cell::Cell::new(0));
    // The header, then bytes without end.
    let endless = std::io::Cursor::new(first.into_bytes()).chain(std::io::repeat(b'a'));
    let log = BufReader::new(Counted(endless, read.clone()));
    let found = verify(log, None, None).unwrap();
    assert_eq!(
        (found.status, found.line, found.change),
        (ChainStatus::Altered, Some(2), Some(Change::NotARecord))
    );
    assert!(read.get() < MAX_LINE + (1 << 20), "{}", read.get());
}

/// The file of a log and the same log in a result are the same bytes,
/// though the interpreter writes a file's roundings by a shorter way:
/// with and without a key, whole and at each cap.
#[test]
fn a_log_in_a_file_is_the_log_in_the_result() {
    let dir = temp_dir("same");
    let key = AuditKey::read(&key_file(&dir, "k.key", &[7; 40])).unwrap();
    // A method's name in a log is `Type.method`, which can be long enough
    // to be cut.
    let (kind, method) = ("S".repeat(200), "f".repeat(100));
    let events = r#"struct KIND {
    x: int
}

impl KIND {
    METHOD(self: &KIND) -> int {
        return self.x / 7
    }
}

main {
    third := fn(x: int) -> int { x / 3 }
    mut total := money(0d, "EUR")
    for i in 1..30 {
        total = total + mul(money(1.05d, "EUR"), 0.5d, Rounding.HalfUp)
        total = total - div(money(1d, "EUR"), 3d, Rounding.HalfEven)
        echo("{third(0 - i)} {KIND(x: i).METHOD()} {round_to(1.005d, 2)} {to_fixed(0.1, 3)}")
        echo("{convert(money(1.01d, "USD"), "EUR", 0.93d, Rounding.HalfUp)}")
    }
    echo("{split(total, 7, Leftover.Spread)} {allocate(total, [5, 3, 2])}")
    echo("{0.1 + 0.2} {floor(2.5)} {len(args())}")
}
"#
    .replace("KIND", &kind)
    .replace("METHOD", &method);
    let mut programs = vec![("p.sfr".to_string(), events)];
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    for entry in std::fs::read_dir(examples).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "sfr") {
            let source = std::fs::read_to_string(&path).unwrap();
            programs.push((path.display().to_string(), source));
        }
    }
    let file = dir.join("run.jsonl");
    let mut roundings = 0;
    for (name, source) in &programs {
        for (max_records, max_bytes, key) in [
            (100_000, DEFAULT_AUDIT_BYTES, None),
            (99_999, DEFAULT_AUDIT_BYTES, Some(&key)),
            (11, DEFAULT_AUDIT_BYTES, None),
            (100_000, 4_000, None),
        ] {
            // The examples once each, the program above in every way.
            if name != "p.sfr" && (max_records, max_bytes) != (100_000, DEFAULT_AUDIT_BYTES) {
                continue;
            }
            let run = |to: AuditTo| {
                let options = RunOptions {
                    audit: Some(AuditOptions {
                        to,
                        max_records,
                        max_bytes,
                    }),
                    audit_key: key.cloned(),
                    max_steps: Some(100_000),
                    ..RunOptions::default()
                };
                run_source_with(name, source, &options)
            };
            let report = run(AuditTo::Report);
            let _ = std::fs::remove_file(&file);
            let filed = run(AuditTo::File(file.clone()));
            assert_eq!(report.audit_seal, filed.audit_seal, "{name}");
            assert_eq!(report.stdout, filed.stdout, "{name}");
            // A program that does not check has no log at all.
            let written = std::fs::read_to_string(&file).unwrap_or_default();
            let kept: String = report.audit.iter().map(|record| record.line()).collect();
            assert!(written == kept, "{name}:\n{written}\n{kept}");
            roundings += written.matches("\"record\":\"rounding\"").count();
            if name == "p.sfr" {
                assert!(!written.is_empty(), "{}", render_human(&report.diagnostics));
                let found = verify(written.as_bytes(), key, None).unwrap();
                assert_ne!(found.status, ChainStatus::Altered, "{found:?}");
                if max_records > 11 && max_bytes > 4_000 {
                    assert_eq!(found.status, ChainStatus::Intact, "{found:?}");
                    assert!(written.contains("\"function\":\"<closure>\""));
                    assert!(written.contains("\"function_cut\":{\"bytes\":301"));
                    assert!(written.contains("\"record\":\"conversion\""));
                    assert!(written.contains("\"difference\":\"-1/300\""));
                }
            }
        }
    }
    assert!(roundings > 300, "{roundings}");
    std::fs::remove_dir_all(&dir).unwrap();
}
