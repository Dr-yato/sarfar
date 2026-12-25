//! A program that is checked once and called many times, from the text it
//! had then: `load_service` and `call_when_asked`, what `sarfar serve` is
//! made of.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sarfarc::entry::{CallReport, CallStatus};
use sarfarc::sources::Snapshot;
use sarfarc::{
    call_source_with, call_when_asked, load_service, Access, Asked, AuditOptions, AuditTo,
    CallName, RunOptions,
};

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-service-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, name: &str, text: &str) -> String {
    let file = dir.join(name);
    fs::write(&file, text).unwrap();
    file.to_str().unwrap().to_string()
}

fn load(file: &str, options: &RunOptions) -> Snapshot {
    let source = fs::read_to_string(file).unwrap();
    load_service(file, &source, options).unwrap().snapshot
}

/// A call from the snapshot, made ready for `likely` first.
fn call(snapshot: &Snapshot, likely: Option<&str>, function: &str, arguments: &str) -> CallReport {
    let asked = Asked {
        function: function.to_string(),
        arguments: arguments.to_string(),
        audit: None,
        name: None,
    };
    call_when_asked(
        Arc::new(snapshot.clone()),
        likely,
        &RunOptions::default(),
        false,
        || Some(Ok(asked)),
    )
    .unwrap()
}

/// Every form of import, a diamond, a cycle, and a file two directories
/// name differently: a call from the snapshot is the call from the files,
/// also in what its diagnostics say, and goes on being that when the files
/// are gone.
#[test]
fn a_call_from_a_snapshot_is_the_call_from_the_files() {
    let dir = temp_dir("imports");
    fs::create_dir_all(dir.join("sub")).unwrap();
    write(
        &dir,
        "base.sfr",
        "pub struct P {\n    x: int\n}\n\npub base(n: int) -> int {\n    return 10 / n\n}\n",
    );
    write(
        &dir.join("sub"),
        "left.sfr",
        "import \"../base.sfr\"\n\npub left(n: int) -> int {\n    return base(n) + 1\n}\n",
    );
    write(
        &dir.join("sub"),
        "base.sfr",
        "import \"left.sfr\"\n\npub other() -> int {\n    return 7\n}\n",
    );
    let main = write(
        &dir,
        "main.sfr",
        "import \"sub/left.sfr\"\nimport \"base.sfr\" (P as Q)\nimport \"sub/base.sfr\" as o\n\n@entry\nadd(p: Q, n: int) -> int {\n    return p.x + left(n) + o.other()\n}\n\n@entry\nseven() -> int {\n    return o.other()\n}\n",
    );
    let options = RunOptions::default();
    let source = fs::read_to_string(&main).unwrap();
    let service = load_service(&main, &source, &options).unwrap();
    let names: Vec<&str> = service.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["add", "seven"]);
    // It goes to another process as text.
    let text = serde_json::to_string(&service.snapshot).unwrap();
    let snapshot: Snapshot = serde_json::from_str(&text).unwrap();
    assert_eq!(snapshot, service.snapshot);
    let cases = [
        ("add", r#"{"p": {"x": 1}, "n": 5}"#),
        // Stops in an imported file.
        ("add", r#"{"p": {"x": 1}, "n": 0}"#),
        ("add", r#"{"p": {"y": 1}, "n": 0}"#),
        ("seven", "{}"),
        ("left", "{}"),
        ("nope", "{}"),
        ("seven", "{"),
    ];
    let from_files: Vec<CallReport> = cases
        .iter()
        .map(|(function, arguments)| {
            call_source_with(&main, &source, function, arguments, &options, false)
        })
        .collect();
    assert_eq!(from_files[0].result.as_deref(), Some("11"));
    assert!(from_files[1].diagnostics[0].file.ends_with("base.sfr"));
    for gone in [false, true] {
        if gone {
            fs::remove_dir_all(&dir).unwrap();
        }
        for ((function, arguments), expected) in cases.iter().zip(&from_files) {
            for likely in [None, Some("add"), Some("seven"), Some("nope")] {
                let found = call(&snapshot, likely, function, arguments);
                assert_eq!(&found, expected, "{function} {arguments} {likely:?}");
            }
        }
    }
}

#[test]
fn nothing_runs_when_nothing_is_asked() {
    let dir = temp_dir("unasked");
    let main = write(
        &dir,
        "main.sfr",
        "@entry\none() -> int {\n    return 1\n}\n",
    );
    let snapshot = Arc::new(load(&main, &RunOptions::default()));
    let options = RunOptions::default();
    let report = call_when_asked(snapshot.clone(), Some("one"), &options, false, || None);
    assert_eq!(report, None);
    // What the one who asks says in place of a call is the answer.
    let refused = CallReport::cannot_be_read("one", Vec::new());
    let report = call_when_asked(snapshot, None, &options, false, || {
        Some(Err(refused.clone()))
    });
    assert_eq!(report, Some(refused));
}

#[test]
fn a_program_that_could_not_be_called_is_not_loaded() {
    let dir = temp_dir("refused");
    let ids = |text: &str, options: &RunOptions| {
        let file = write(&dir, "a.sfr", text);
        load_service(&file, text, options)
            .unwrap_err()
            .iter()
            .map(|d| d.id.clone())
            .collect::<Vec<_>>()
    };
    let read =
        "@allow(read)\n\n@entry\nf() -> Result[string, string] {\n    return read_file(\"x\")\n}\n";
    let plain = RunOptions::default();
    assert_eq!(
        ids("f() -> int {\n    return 1\n}\n", &plain),
        ["SFR-E0121"]
    );
    assert_eq!(ids(read, &plain), ["SFR-E0076"]);
    let undeclared = read.replace("@allow(read)\n\n", "");
    let strict = RunOptions {
        strict: true,
        ..RunOptions::default()
    };
    assert_eq!(ids(&undeclared, &strict), ["SFR-E0075"]);
    let granted = RunOptions {
        read: Access::Everywhere,
        ..strict
    };
    assert!(load_service("a.sfr", read, &granted).is_ok());
}

/// The log of a call names the files as they were served, and what the
/// client called its request.
#[test]
fn the_log_of_a_call_holds_the_hash_of_the_text_that_was_called() {
    let dir = temp_dir("log");
    let text = "@entry\none() -> int {\n    return 1\n}\n";
    let main = write(&dir, "main.sfr", text);
    let snapshot = load(&main, &RunOptions::default());
    write(&dir, "main.sfr", "something else");
    let asked = Asked {
        function: "one".to_string(),
        arguments: "{}".to_string(),
        audit: Some(AuditOptions {
            to: AuditTo::Report,
            max_records: 10,
            max_bytes: 10_000,
        }),
        name: Some(CallName {
            id: "c-1".to_string(),
            request: Some("inv-7".to_string()),
        }),
    };
    let report = call_when_asked(
        Arc::new(snapshot),
        Some("one"),
        &RunOptions::default(),
        false,
        || Some(Ok(asked)),
    )
    .unwrap();
    assert_eq!(report.status, CallStatus::Returned);
    let header = serde_json::to_value(&report.audit[0].record).unwrap();
    assert_eq!(header["call"]["id"], "c-1");
    assert_eq!(header["call"]["request"], "inv-7");
    assert_eq!(header["files"][0]["bytes"], text.len());
    assert_eq!(
        header["files"][0]["sha256"],
        sarfarc::audit::TextHash::of(text).sha256
    );
}

/// A call of `one`, in the file `main.sfr` of `dir`, with its log in `file`.
fn logged_call(dir: &Path, arguments: &str, file: &Path) -> CallReport {
    let text = "@entry\none(n: int) -> int\n    requires n > 0\n{\n    return 10 / (n - 1)\n}\n";
    let main = write(dir, "main.sfr", text);
    let snapshot = load(&main, &RunOptions::default());
    let asked = Asked {
        function: "one".to_string(),
        arguments: arguments.to_string(),
        audit: Some(AuditOptions {
            to: AuditTo::File(file.to_path_buf()),
            max_records: 10,
            max_bytes: 10_000,
        }),
        name: Some(CallName {
            id: "c-1".to_string(),
            request: None,
        }),
    };
    call_when_asked(
        Arc::new(snapshot),
        Some("one"),
        &RunOptions::default(),
        false,
        || Some(Ok(asked)),
    )
    .unwrap()
}

/// Two servers that share a directory, or a clock set back, could give two
/// calls one name: the log that is there stays, and the call is not made.
#[test]
fn a_log_that_is_there_is_not_written_over() {
    let dir = temp_dir("there");
    let log = dir.join("c-1.jsonl");
    fs::write(&log, "the log of another call").unwrap();
    let report = logged_call(&dir, r#"{"n": 2}"#, &log);
    assert_eq!(report.status, CallStatus::CannotBeRead);
    assert_eq!(report.diagnostics[0].id, "SFR-E0024");
    assert_eq!(fs::read_to_string(&log).unwrap(), "the log of another call");
    let report = logged_call(&dir, r#"{"n": 2}"#, &dir.join("c-2.jsonl"));
    assert_eq!(report.status, CallStatus::Returned);
}

/// The last record of a log and the report say the same of how the call
/// ended: also when the arguments were refused.
#[test]
fn the_log_ends_with_the_diagnostic_of_the_report() {
    let dir = temp_dir("end");
    for (index, (arguments, id)) in [
        (r#"{"n": 2}"#, None),
        (r#"{"n": "x"}"#, Some("SFR-E0122")),
        ("{", Some("SFR-E0122")),
        (r#"{"n": 0}"#, Some("SFR-E0122")),
        (r#"{"n": 1}"#, Some("SFR-E0019")),
    ]
    .into_iter()
    .enumerate()
    {
        let log = dir.join(format!("{index}.jsonl"));
        let report = logged_call(&dir, arguments, &log);
        let reported = report.diagnostics.first().map(|d| d.id.as_str());
        assert_eq!(reported, id, "{arguments}");
        let text = fs::read_to_string(&log).unwrap();
        let end: serde_json::Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
        assert_eq!(end["record"], "end");
        assert_eq!(end["diagnostic"].as_str(), id, "{arguments}");
    }
}

/// A program that was made ready while a directory it was granted was
/// missing is made ready again for its call.
#[test]
fn what_was_missing_before_the_call_may_be_there_for_it() {
    let dir = temp_dir("back");
    let data = dir.join("data");
    fs::create_dir(&data).unwrap();
    let main = write(
        &dir,
        "main.sfr",
        "@allow(read: \"data\")\n\n@entry\none() -> Result[string, string] {\n    return read_file(\"none\")\n}\n",
    );
    let options = RunOptions {
        read: Access::Everywhere,
        ..RunOptions::default()
    };
    let snapshot = Arc::new(load(&main, &options));
    let call = |back: bool| {
        fs::remove_dir(&data).unwrap();
        let report = call_when_asked(snapshot.clone(), Some("one"), &options, false, || {
            if back {
                fs::create_dir(&data).unwrap();
            }
            Some(Ok(Asked {
                function: "one".to_string(),
                arguments: "{}".to_string(),
                audit: None,
                name: None,
            }))
        });
        report.unwrap().status
    };
    assert_eq!(call(true), CallStatus::ReturnedErr);
    assert_eq!(call(false), CallStatus::DoesNotStart);
}
