//! v0.79: the audit log. The interpreter, not the program, writes one
//! record per money-relevant event, in order, as JSON Lines; each rounding
//! records its exact unrounded value and its difference, checked here
//! against values worked out by hand.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use sarfarc::audit::summarize;
use sarfarc::{
    render_human, run_source_with, Access, AuditOptions, AuditTo, EnvAccess, Report, RunOptions,
    DEFAULT_AUDIT_BYTES, DEFAULT_AUDIT_RECORDS, VERSION,
};

fn audited(max_records: u64) -> RunOptions {
    RunOptions {
        audit: Some(AuditOptions {
            to: AuditTo::Report,
            max_records,
            max_bytes: DEFAULT_AUDIT_BYTES,
        }),
        ..RunOptions::default()
    }
}

fn records(report: &Report) -> Vec<Value> {
    report
        .audit
        .iter()
        .map(|r| serde_json::to_value(r).unwrap())
        .collect()
}

/// `record` without its hash, which `chain.rs` is about.
fn bare(record: &Value) -> Value {
    let mut record = record.clone();
    let hash = record.as_object_mut().unwrap().remove("hash");
    assert_eq!(hash.unwrap().as_str().unwrap().len(), 64);
    record
}

fn of_kind<'a>(records: &'a [Value], kind: &str) -> Vec<&'a Value> {
    records.iter().filter(|r| r["record"] == kind).collect()
}

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "sarfar-audit-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&path).unwrap();
    sarfarc::paths::canonicalize(&path).unwrap()
}

fn lit(path: &Path) -> String {
    path.display().to_string().replace('\\', "\\\\")
}

/// One call per line, from line 3: the built-in, the rule, whether the
/// call named it, the currency, the exact value, the result, and the
/// result minus the exact value, each worked out by hand.
/// A call, its built-in, its rule, whether it names it, its currency, and
/// the exact value, result, and difference.
type Rounded = (
    &'static str,
    &'static str,
    &'static str,
    bool,
    Option<&'static str>,
    &'static str,
    &'static str,
    &'static str,
);

const ROUNDINGS: [Rounded; 14] = [
    (
        "mul(money(19.99d, \"EUR\"), 0.19d, Rounding.HalfUp)",
        "mul",
        "HalfUp",
        true,
        Some("EUR"),
        "3.7981",
        "3.80",
        "0.0019",
    ),
    (
        "div(money(10.00d, \"EUR\"), 3d, Rounding.HalfEven)",
        "div",
        "HalfEven",
        true,
        Some("EUR"),
        "10/3",
        "3.33",
        "-1/300",
    ),
    (
        "prorate(money(100.00d, \"EUR\"), 15, 31, Rounding.Down)",
        "prorate",
        "Down",
        true,
        Some("EUR"),
        "1500/31",
        "48.38",
        "-11/1550",
    ),
    (
        "money(2.345d, \"EUR\", Rounding.HalfEven)",
        "money",
        "HalfEven",
        true,
        Some("EUR"),
        "2.345",
        "2.34",
        "-0.005",
    ),
    (
        "round_to(money(13.49d, \"EUR\"), 0, Rounding.HalfUp)",
        "round_to",
        "HalfUp",
        true,
        Some("EUR"),
        "13.49",
        "13.00",
        "-0.49",
    ),
    (
        "round_to(2.675d, 2)",
        "round_to",
        "HalfUp",
        false,
        None,
        "2.675",
        "2.68",
        "0.005",
    ),
    (
        "round_to(2.665d, 2, Rounding.HalfEven)",
        "round_to",
        "HalfEven",
        true,
        None,
        "2.665",
        "2.66",
        "-0.005",
    ),
    (
        "to_int(7.5d, Rounding.HalfEven)",
        "to_int",
        "HalfEven",
        true,
        None,
        "7.5",
        "8",
        "0.5",
    ),
    (
        "to_int(-7.9d)",
        "to_int",
        "Down",
        false,
        None,
        "-7.9",
        "-7",
        "0.9",
    ),
    (
        "div(1d, 3d, 4, Rounding.HalfUp)",
        "div",
        "HalfUp",
        true,
        None,
        "1/3",
        "0.3333",
        "-1/30000",
    ),
    (
        "mul(1.25d, 1.25d, 2, Rounding.HalfEven)",
        "mul",
        "HalfEven",
        true,
        None,
        "1.5625",
        "1.56",
        "-0.0025",
    ),
    (
        "ratio(money(1.00d, \"EUR\"), money(3.00d, \"EUR\"), 4, Rounding.HalfUp)",
        "ratio",
        "HalfUp",
        true,
        None,
        "1/3",
        "0.3333",
        "-1/30000",
    ),
    (
        "to_fixed(2.5d, 0, Rounding.HalfEven)",
        "to_fixed",
        "HalfEven",
        true,
        None,
        "2.5",
        "2",
        "-0.5",
    ),
    (
        "to_fixed(-0.125d, 2)",
        "to_fixed",
        "HalfUp",
        false,
        None,
        "-0.125",
        "-0.13",
        "-0.005",
    ),
];

#[test]
fn every_rounding_is_recorded_with_its_exact_value_and_difference() {
    let mut src = String::from("main {\n    echo(\"start\")\n");
    for (i, (call, ..)) in ROUNDINGS.iter().enumerate() {
        src.push_str(&format!("    r{i} := {call}\n"));
    }
    src.push_str("}\n");
    let report = run_source_with("round.sfr", &src, &audited(DEFAULT_AUDIT_RECORDS));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let all = records(&report);
    let roundings = of_kind(&all, "rounding");
    assert_eq!(roundings.len(), ROUNDINGS.len(), "{all:#?}");
    for (i, (record, expected)) in roundings.iter().zip(ROUNDINGS).enumerate() {
        let (call, builtin, rule, named, currency, exact, result, difference) = expected;
        assert_eq!(
            bare(record),
            json!({
                "record": "rounding",
                "seq": i as u64 + 2,
                "file": "round.sfr",
                "line": i as u64 + 3,
                "function": "main",
                "builtin": builtin,
                "rule": rule,
                "named": named,
                "currency": currency,
                "exact": exact,
                "result": result,
                "difference": difference,
            }),
            "{call}"
        );
    }
}

#[test]
fn conversions_splits_and_allocations_are_recorded() {
    let src = "main {\n    usd := money(100.00d, \"USD\")\n    yen := convert(usd, \"JPY\", 151.237d, Rounding.HalfUp)\n    eur := convert_div(usd, \"EUR\", 1.0850d, Rounding.HalfUp)\n    parts := split(money(100.00d, \"EUR\"), 3, Leftover.Last)\n    shares := allocate(money(10.00d, \"EUR\"), [1, 2])\n    echo(\"{yen} {eur} {parts[2]} {shares[1]}\")\n}\n";
    let report = run_source_with("fx.sfr", src, &audited(DEFAULT_AUDIT_RECORDS));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "JPY 15124 EUR 92.17 EUR 33.34 EUR 6.67\n");
    let all = records(&report);
    let conversions = of_kind(&all, "conversion");
    assert_eq!(
        bare(conversions[0]),
        json!({
            "record": "conversion", "seq": 2, "file": "fx.sfr", "line": 3, "function": "main",
            "builtin": "convert", "rule": "HalfUp", "from": "USD", "to": "JPY",
            "amount": "100.00", "rate": "151.237",
            "exact": "15123.7", "result": "15124", "difference": "0.3"
        })
    );
    // 100 / 1.085 = 20000/217; 92.17 - 20000/217 = 89/21700.
    assert_eq!(conversions[1]["exact"], "20000/217");
    assert_eq!(conversions[1]["result"], "92.17");
    assert_eq!(conversions[1]["difference"], "89/21700");
    assert_eq!(conversions[1]["builtin"], "convert_div");
    let split = of_kind(&all, "split")[0];
    assert_eq!(
        bare(split),
        json!({
            "record": "split", "seq": 4, "file": "fx.sfr", "line": 5, "function": "main",
            "currency": "EUR", "amount": "100.00", "parts": 3, "rule": "Last",
            "result": ["33.33", "33.33", "33.34"]
        })
    );
    let allocate = of_kind(&all, "allocate")[0];
    assert_eq!(
        bare(allocate),
        json!({
            "record": "allocate", "seq": 5, "file": "fx.sfr", "line": 6, "function": "main",
            "currency": "EUR", "amount": "10.00", "weights": ["1", "2"],
            "rule": "largest remainder", "result": ["3.33", "6.67"]
        })
    );
}

#[test]
fn the_log_starts_with_a_header_and_ends_with_the_totals() {
    let src =
        "main {\n    x := mul(money(1.00d, \"EUR\"), 0.5d, Rounding.HalfUp)\n    echo(x)\n}\n";
    let options = RunOptions {
        max_steps: Some(1000),
        ..audited(10)
    };
    let report = run_source_with("t.sfr", src, &options);
    let all = records(&report);
    let header = &all[0];
    assert_eq!(header["record"], "header");
    assert_eq!(header["seq"], 1);
    assert_eq!(header["sarfar"], VERSION);
    assert_eq!(header["files"][0]["file"], "t.sfr");
    let hash = header["files"][0]["sha256"].as_str().unwrap();
    assert_eq!(hash.len(), 64);
    assert_eq!(header["limits"]["max_steps"], 1000);
    assert_eq!(header["limits"]["max_memory"], Value::Null);
    assert_eq!(header["limits"]["max_records"], 10);
    assert_eq!(header["strict"], false);
    let end = all.last().unwrap();
    assert_eq!(end["record"], "end");
    assert_eq!(end["status"], "finished");
    assert_eq!(end["diagnostic"], Value::Null);
    assert_eq!(end["records"], 3);
    assert_eq!(end["dropped"], 0);
    assert!(end["steps"].as_u64().unwrap() > 0);
    assert!(end["memory_peak"].as_u64().unwrap() > 0);
    // A different source gives a different hash.
    let other = run_source_with("t.sfr", &src.replace("0.5d", "0.25d"), &options);
    assert_ne!(records(&other)[0]["files"][0]["sha256"], hash);
}

#[test]
fn contracts_record_each_failure_and_a_count_of_passes_per_clause() {
    let src = "half(n: int) -> int\n    requires n >= 0\n    ensures result * 2 <= n\n{\n    return n / 2\n}\n\nmain {\n    echo(half(4))\n    echo(half(5))\n    echo(half(-1))\n}\n";
    let report = run_source_with("c.sfr", src, &audited(100));
    assert_eq!(report.diagnostics[0].id, "SFR-E0105");
    let all = records(&report);
    let failed = of_kind(&all, "contract_failed");
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0]["kind"], "requires");
    assert_eq!(failed[0]["owner"], "half");
    assert_eq!(failed[0]["clause"], "requires n >= 0");
    assert_eq!(failed[0]["line"], 11);
    assert_eq!(failed[0]["clause_line"], 2);
    let passed = of_kind(&all, "contract_passed");
    let counts: Vec<(String, u64)> = passed
        .iter()
        .map(|p| {
            (
                p["clause"].as_str().unwrap().to_string(),
                p["passed"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        counts,
        [
            ("requires n >= 0".to_string(), 2),
            ("ensures result * 2 <= n".to_string(), 2)
        ]
    );
    let end = all.last().unwrap();
    assert_eq!(end["status"], "stopped");
    assert_eq!(end["diagnostic"], "SFR-E0105");
}

#[test]
fn capability_uses_are_recorded_by_name_never_by_value() {
    let dir = temp_dir("caps");
    std::fs::write(dir.join("in.txt"), "hello").unwrap();
    let src = format!(
        "main {{\n    t := read_file(\"{}\")\n    n := read_file(\"/nowhere/x\")\n    a := args()\n    h := env(\"SARFAR_AUDIT_SECRET\")\n}}\n",
        lit(&dir.join("in.txt"))
    );
    std::env::set_var("SARFAR_AUDIT_SECRET", "hunter2");
    let options = RunOptions {
        read: Access::Under(vec![dir.clone()]),
        env: EnvAccess::Names(vec!["SARFAR_AUDIT_SECRET".into()]),
        args: vec!["one".into()],
        ..audited(100)
    };
    let report = run_source_with("cap.sfr", &src, &options);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let all = records(&report);
    let caps = of_kind(&all, "capability");
    let seen: Vec<(String, Value, bool)> = caps
        .iter()
        .map(|c| {
            (
                c["kind"].as_str().unwrap().to_string(),
                c["target"].clone(),
                c["allowed"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            (
                "read".into(),
                json!(dir.join("in.txt").display().to_string()),
                true
            ),
            ("read".into(), json!("/nowhere/x"), false),
            ("args".into(), Value::Null, true),
            ("env".into(), json!("SARFAR_AUDIT_SECRET"), true),
        ]
    );
    let text = serde_json::to_string(&all).unwrap();
    assert!(
        !text.contains("hunter2"),
        "an environment value reached the log"
    );
    assert!(!text.contains("hello"), "file contents reached the log");
    // A refused `env` is recorded before it stops the program.
    let refused = run_source_with(
        "cap.sfr",
        "main {\n    h := env(\"HOME\")\n}\n",
        &audited(100),
    );
    let all = records(&refused);
    let cap = of_kind(&all, "capability")[0];
    assert_eq!(cap["allowed"], false);
    assert_eq!(all.last().unwrap()["diagnostic"], "SFR-E0094");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_record_cap_ends_with_a_truncation_record_and_the_run_goes_on() {
    let src = "main {\n    mut i := 0\n    while i < 5 {\n        x := mul(money(1.00d, \"EUR\"), 0.5d, Rounding.HalfUp)\n        i = i + 1\n    }\n    echo(\"done\")\n}\n";
    // Five roundings fit a cap of five.
    let report = run_source_with("cap.sfr", src, &audited(5));
    let all = records(&report);
    assert!(of_kind(&all, "truncated").is_empty());
    assert_eq!(of_kind(&all, "rounding").len(), 5);
    // At four, the fifth is dropped and counted.
    let report = run_source_with("cap.sfr", src, &audited(4));
    assert!(report.ok);
    assert_eq!(report.stdout, "done\n");
    let all = records(&report);
    assert_eq!(of_kind(&all, "rounding").len(), 4);
    let truncated = of_kind(&all, "truncated");
    assert_eq!(truncated.len(), 1);
    assert_eq!(truncated[0]["max_records"], 4);
    assert_eq!(all[all.len() - 2]["record"], "truncated");
    let end = all.last().unwrap();
    assert_eq!(end["dropped"], 1);
    assert_eq!(end["status"], "finished");
    // Under strict mode, an incomplete log stops the program instead.
    let strict = RunOptions {
        strict: true,
        ..audited(4)
    };
    let report = run_source_with("cap.sfr", src, &strict);
    assert_eq!(report.diagnostics[0].id, "SFR-E0111");
    assert_eq!(report.diagnostics[0].span.start.line, 4);
    assert_eq!(report.stdout, "");
}

#[test]
fn the_log_file_is_byte_identical_across_runs() {
    let dir = temp_dir("same");
    let src = "main {\n    parts := split(money(100.00d, \"EUR\"), 3, Leftover.Spread)\n    x := div(parts[0], 7d, Rounding.HalfUp)\n    echo(x)\n}\n";
    let mut texts = Vec::new();
    for name in ["a.jsonl", "b.jsonl"] {
        let options = RunOptions {
            audit: Some(AuditOptions {
                to: AuditTo::File(dir.join(name)),
                max_records: 100,
                max_bytes: DEFAULT_AUDIT_BYTES,
            }),
            ..RunOptions::default()
        };
        let report = run_source_with("same.sfr", src, &options);
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        // Written to the file, not into the report.
        assert!(report.audit.is_empty());
        texts.push(std::fs::read(dir.join(name)).unwrap());
    }
    assert_eq!(texts[0], texts[1]);
    let text = String::from_utf8(texts[0].clone()).unwrap();
    assert!(text.ends_with('\n'));
    for line in text.lines() {
        let value: Value = serde_json::from_str(line).unwrap();
        assert!(value["record"].is_string());
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_program_can_never_read_or_overwrite_its_audit_log() {
    let dir = temp_dir("guard");
    let log = dir.join("audit.jsonl");
    let sub = dir.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let options = RunOptions {
        read: Access::Everywhere,
        write: Access::Under(vec![dir.clone()]),
        audit: Some(AuditOptions {
            to: AuditTo::File(log.clone()),
            max_records: 100,
            max_bytes: DEFAULT_AUDIT_BYTES,
        }),
        ..RunOptions::default()
    };
    // The plain path, through `..`, and (on Unix) through a link: each is
    // refused although the grants cover it.
    // Only Unix adds the link.
    #[allow(unused_mut)]
    let mut paths = vec![lit(&log), lit(&sub.join("..").join("audit.jsonl"))];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&log, dir.join("link.jsonl")).unwrap();
        paths.push(lit(&dir.join("link.jsonl")));
    }
    for path in paths {
        let src = format!(
            "main {{\n    r := read_file(\"{path}\")\n    match r {{\n        Ok(value) {{ echo(\"read\") }}\n        Err(error) {{ echo(error) }}\n    }}\n    w := write_file(\"{path}\", \"forged\")\n    match w {{\n        Ok(value) {{ echo(\"wrote\") }}\n        Err(error) {{ echo(error) }}\n    }}\n}}\n"
        );
        let report = run_source_with("guard.sfr", &src, &options);
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        let lines: Vec<&str> = report.stdout.lines().collect();
        assert_eq!(lines.len(), 2, "{}", report.stdout);
        for line in lines {
            assert!(line.contains("audit log"), "{path}: {line}");
        }
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(!text.contains("forged"));
        assert!(text.starts_with("{\"record\":\"header\""), "{text}");
        assert!(text.contains("\"allowed\":false"));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_log_that_cannot_be_written_stops_the_program_before_it_runs() {
    let dir = temp_dir("nolog");
    let options = RunOptions {
        audit: Some(AuditOptions {
            to: AuditTo::File(dir.join("missing").join("audit.jsonl")),
            max_records: 100,
            max_bytes: DEFAULT_AUDIT_BYTES,
        }),
        ..RunOptions::default()
    };
    let report = run_source_with("x.sfr", "main {\n    echo(\"ran\")\n}\n", &options);
    assert!(!report.ok);
    assert_eq!(report.stdout, "");
    assert_eq!(report.diagnostics[0].id, "SFR-E0024");
    assert!(report.diagnostics[0].message.contains("audit log"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_summary_adds_up_rounding_differences_per_currency() {
    let src = "main {\n    a := mul(money(19.99d, \"EUR\"), 0.19d, Rounding.HalfUp)\n    b := div(money(10.00d, \"EUR\"), 3d, Rounding.HalfEven)\n    c := mul(money(5.55d, \"USD\"), 0.5d, Rounding.HalfUp)\n    d := round_to(2.675d, 2)\n    e := convert(money(100.00d, \"USD\"), \"JPY\", 151.237d, Rounding.HalfUp)\n}\n";
    let report = run_source_with("s.sfr", src, &audited(100));
    let text: String = report
        .audit
        .iter()
        .map(|r| serde_json::to_string(r).unwrap() + "\n")
        .collect();
    let summary = summarize(&text).unwrap();
    let json = serde_json::to_value(&summary).unwrap();
    assert_eq!(json["records"], 7);
    assert_eq!(json["roundings"], 5);
    // EUR: 0.0019 - 1/300 = (5.7 - 10)/3000 = -43/30000.
    // USD: 2.775 -> 2.78, +0.005. JPY: +0.3. No currency: +0.005.
    let by_currency = json["by_currency"].as_array().unwrap();
    let sums: Vec<(Value, String, u64)> = by_currency
        .iter()
        .map(|c| {
            (
                c["currency"].clone(),
                c["sum_of_differences"].as_str().unwrap().to_string(),
                c["roundings"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        sums,
        [
            // v0.79: a fraction that does not end is added cut at 40
            // places, and the sum says it is not exact.
            (
                json!("EUR"),
                "-0.0014333333333333333333333333333333333333".to_string(),
                2
            ),
            (json!("JPY"), "0.3".to_string(), 1),
            (json!("USD"), "0.005".to_string(), 1),
            (Value::Null, "0.005".to_string(), 1),
        ]
    );
    let exact: Vec<bool> = by_currency
        .iter()
        .map(|c| c["exact"].as_bool().unwrap())
        .collect();
    assert_eq!(exact, [false, true, true, true]);
    let by_rule = json["by_rule"].as_array().unwrap();
    assert_eq!(by_rule[0]["rule"], "HalfEven");
    assert_eq!(by_rule[0]["roundings"], 1);
    assert_eq!(by_rule[1]["rule"], "HalfUp");
    assert_eq!(by_rule[1]["roundings"], 4);
    // The largest single difference by size: JPY 0.3.
    assert_eq!(json["largest"]["difference"], "0.3");
    assert_eq!(json["largest"]["currency"], "JPY");
    assert_eq!(json["largest"]["line"], 6);
    let human = summary.render_human();
    assert!(human.contains("EUR"), "{human}");
    assert!(
        human.contains("-0.00143333333333333333333333333333333333 over 2 roundings")
            || human.contains("-0.0014333333333333333333333333333333333333 over 2 roundings"),
        "{human}"
    );
    assert!(human.contains("not exact"), "{human}");
    // A line that is not a record is an error with its line number.
    let first = text.lines().next().unwrap();
    let err = summarize(&format!("{first}\nnot json\n")).unwrap_err();
    assert!(err.contains("line 2"), "{err}");
}
