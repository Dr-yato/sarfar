//! The limits, strict mode, and the audit log (v0.79) on a call of an
//! `@entry` function (v0.78): a call takes every limit a run takes, its
//! decode of the arguments and encode of the result count against them,
//! a limit met while decoding is the program's stop (`failed`, exit 1),
//! not a refusal of the caller's arguments (`refused`, exit 5), and its
//! audit log records the function and hashes of the arguments and the
//! result, never their text.

#[path = "support/canary.rs"]
mod canary;

use sarfarc::entry::CallStatus;
use sarfarc::{
    call_source_with, check_source_with, render_human, AuditOptions, AuditTo, RunOptions,
    DEFAULT_AUDIT_BYTES,
};

const ENTRIES: &str = "@entry\ntally(xs: [int]) -> int {\n    return len(xs)\n}\n\n@entry\nbig(n: int) -> string {\n    return repeated(\"x\", n)\n}\n\n@entry\nspin(n: int) -> int {\n    mut i := 0\n    while i < n {\n        i = i + 1\n    }\n    return i\n}\n";

fn ids(report: &sarfarc::entry::CallReport) -> Vec<&str> {
    report.diagnostics.iter().map(|d| d.id.as_str()).collect()
}

fn audited(options: RunOptions) -> RunOptions {
    RunOptions {
        audit: Some(AuditOptions {
            to: AuditTo::Report,
            max_records: 100_000,
            max_bytes: DEFAULT_AUDIT_BYTES,
        }),
        ..options
    }
}

#[test]
fn a_call_stops_at_its_step_limit_as_a_run_does() {
    let options = RunOptions {
        max_steps: Some(1_000),
        ..RunOptions::default()
    };
    let report = call_source_with(
        "e.sfr",
        ENTRIES,
        "spin",
        r#"{"n": 1000000}"#,
        &options,
        false,
    );
    assert_eq!(ids(&report), ["SFR-E0064"]);
    assert_eq!(report.status, CallStatus::Failed);
    assert_eq!(report.exit_code(), 1);
    // The fix names the command that was run.
    let fix = report.diagnostics[0].suggested_fix.as_deref().unwrap();
    assert!(fix.contains("sarfar call --max-steps 2000"), "{fix}");
    let report = call_source_with("e.sfr", ENTRIES, "spin", r#"{"n": 10}"#, &options, false);
    assert_eq!(report.result.as_deref(), Some("10"));
}

#[test]
fn arguments_too_large_for_the_memory_limit_stop_the_call_not_refuse_it() {
    let options = RunOptions {
        max_memory: Some(1 << 20),
        max_steps: Some(100_000_000),
        ..RunOptions::default()
    };
    // 60 MB of arguments under 1 MiB: stopped when the text is taken in,
    // before anything is decoded.
    let mut big = String::with_capacity(60 << 20);
    big.push_str("{\"xs\": [");
    while big.len() < 60 << 20 {
        big.push_str("1,");
    }
    big.push_str("1]}");
    let report = call_source_with("e.sfr", ENTRIES, "tally", &big, &options, false);
    assert_eq!(
        ids(&report),
        ["SFR-E0109"],
        "{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.status, CallStatus::Failed);
    assert_eq!(report.exit_code(), 1);
    // 300 KB of text fits, the 100,000 values it decodes into do not:
    // stopped at the decode.
    let mut mid = String::from("{\"xs\": [");
    mid.push_str(&vec!["1"; 100_000].join(","));
    mid.push_str("]}");
    let report = call_source_with("e.sfr", ENTRIES, "tally", &mid, &options, false);
    assert_eq!(
        ids(&report),
        ["SFR-E0109"],
        "{}",
        render_human(&report.diagnostics)
    );
    assert!(
        report.diagnostics[0].message.contains("from_json"),
        "{}",
        report.diagnostics[0].message
    );
    assert_eq!(report.status, CallStatus::Failed);
    // With room, the same arguments are a call that returns.
    let roomy = RunOptions {
        max_memory: Some(256 << 20),
        ..options
    };
    let report = call_source_with("e.sfr", ENTRIES, "tally", &mid, &roomy, false);
    assert_eq!(report.result.as_deref(), Some("100000"));
}

#[test]
fn encoding_the_result_counts_against_the_memory_limit() {
    let options = RunOptions {
        max_memory: Some(3 << 19),
        max_steps: Some(100_000_000),
        ..RunOptions::default()
    };
    // The text fits once; its JSON copy does not.
    let report = call_source_with(
        "e.sfr",
        ENTRIES,
        "big",
        r#"{"n": 1000000}"#,
        &options,
        false,
    );
    assert_eq!(
        ids(&report),
        ["SFR-E0109"],
        "{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.status, CallStatus::Failed);
    let report = call_source_with("e.sfr", ENTRIES, "big", r#"{"n": 1000}"#, &options, false);
    assert!(report.ok);
}

#[test]
fn a_call_takes_the_source_limit_and_strict_mode() {
    let options = RunOptions {
        max_source: Some(64),
        ..RunOptions::default()
    };
    let report = call_source_with("e.sfr", ENTRIES, "spin", r#"{"n": 1}"#, &options, false);
    assert_eq!(ids(&report), ["SFR-E0046"]);
    assert_eq!(report.status, CallStatus::DoesNotCheck);
    // Strict: an undeclared capability refuses the program before the call.
    let src = "@entry\nhome() -> string {\n    return env(\"HOME\").unwrap_or(\"\")\n}\n";
    let strict = RunOptions {
        strict: true,
        ..RunOptions::default()
    };
    let report = call_source_with("h.sfr", src, "home", "{}", &strict, false);
    assert_eq!(ids(&report), ["SFR-E0075"]);
    // Strict defaults apply: 100,000,000 steps.
    let report = call_source_with(
        "e.sfr",
        ENTRIES,
        "spin",
        r#"{"n": 200000000}"#,
        &strict,
        false,
    );
    assert_eq!(ids(&report), ["SFR-E0064"]);
    assert!(report.diagnostics[0].message.contains("100000000"));
}

#[test]
fn the_audit_log_of_a_call_hashes_its_arguments_and_result() {
    let args = r#"{"xs": [1, 2, 3]}"#;
    let report = call_source_with(
        "e.sfr",
        ENTRIES,
        "tally",
        args,
        &audited(RunOptions::default()),
        false,
    );
    assert!(report.ok);
    let log: Vec<serde_json::Value> = report
        .audit
        .iter()
        .map(|r| serde_json::to_value(r).unwrap())
        .collect();
    let header = &log[0];
    assert_eq!(header["call"]["function"], "tally");
    assert_eq!(header["call"]["arguments"]["bytes"], args.len());
    assert_eq!(
        header["call"]["arguments"]["sha256"],
        sarfarc::audit::TextHash::of(args).sha256
    );
    assert_eq!(
        header["call"]["arguments"]["sha256"]
            .as_str()
            .unwrap()
            .len(),
        64
    );
    let end = log.last().unwrap();
    assert_eq!(end["record"], "end");
    assert_eq!(end["result"]["bytes"], 1);
    let text = serde_json::to_string(&report.audit).unwrap();
    assert!(!text.contains("[1, 2, 3]"), "{text}");
    // A run's log has neither.
    let run = sarfarc::run_source_with(
        "m.sfr",
        "main {\n    echo(1)\n}\n",
        &audited(RunOptions::default()),
    );
    let first = serde_json::to_value(&run.audit[0]).unwrap();
    assert!(first.get("call").is_none());
}

#[test]
fn an_audited_call_never_records_a_secret_argument() {
    let options = audited(RunOptions::default());
    let mut calls = 0;
    for program in canary::corpus() {
        for (function, arguments) in canary::calls(&program) {
            let path = program.path.display().to_string();
            let report = call_source_with(
                &path,
                &program.source,
                &function,
                &arguments,
                &options,
                false,
            );
            let seen = format!(
                "{report:?}\n{}\n{}",
                render_human(&report.diagnostics),
                serde_json::to_string(&report).unwrap()
            );
            canary::assert_absent(
                &seen,
                &format!("an audited call of {} {function}", program.name),
            );
            assert!(!report.audit.is_empty(), "{} {function}", program.name);
            calls += 1;
        }
    }
    assert!(calls >= 10, "the corpus has calls of entries");
}

#[test]
fn the_strict_review_lists_every_entry_as_a_door() {
    let src = "@entry\nvat(net: money[EUR], rate: decimal) -> money[EUR]\n    requires rate >= 0d\n{\n    return mul(net, rate, Rounding.HalfUp)\n}\n\n@entry\nnothing_back(n: int) {\n    echo(n)\n}\n";
    let options = RunOptions {
        strict: true,
        ..RunOptions::default()
    };
    let report = check_source_with("v.sfr", src, &options);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let review = serde_json::to_value(report.review.as_ref().unwrap()).unwrap();
    let entries = review["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["name"], "vat");
    assert_eq!(entries[0]["parameters"][0]["type"], "money[EUR]");
    assert_eq!(entries[0]["parameters"][1]["name"], "rate");
    assert_eq!(entries[0]["result"], "money[EUR]");
    assert_eq!(entries[0]["clauses"][0]["text"], "requires rate >= 0d");
    assert_eq!(entries[1]["result"], serde_json::Value::Null);
    let human = report.review.as_ref().unwrap().render_human();
    assert!(
        human.contains("entry `vat(net: money[EUR], rate: decimal) -> money[EUR]`"),
        "{human}"
    );
}

#[test]
fn read_input_is_counted_like_read_file() {
    let src = "main {\n    t := read_input().unwrap_or(\"\")\n    echo(len(t))\n}\n";
    let input = "x".repeat(4 << 20);
    let options = RunOptions {
        stdin: sarfarc::Input::Text(input.clone()),
        max_memory: Some(1 << 20),
        ..RunOptions::default()
    };
    let report = sarfarc::run_source_with("r.sfr", src, &options);
    let ids: Vec<&str> = report.diagnostics.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, ["SFR-E0109"], "{}", render_human(&report.diagnostics));
    assert!(report.diagnostics[0].message.contains("read_input"));
    let roomy = RunOptions {
        stdin: sarfarc::Input::Text(input),
        max_memory: Some(64 << 20),
        ..RunOptions::default()
    };
    let report = sarfarc::run_source_with("r.sfr", src, &roomy);
    assert_eq!(report.stdout, format!("{}\n", 4 << 20));
    // Under strict mode it needs `@allow(stdin)`.
    let strict = RunOptions {
        strict: true,
        ..RunOptions::default()
    };
    let report = check_source_with("r.sfr", src, &strict);
    assert_eq!(report.diagnostics[0].id, "SFR-E0075");
}
