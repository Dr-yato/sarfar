//! v0.79: strict mode. Under `RunOptions::strict` every use of a
//! capability needs an `@allow(...)` in its own file, `args()` and
//! `read_line()` included (`@allow(args)`, `@allow(stdin)`), and
//! `check_source_with` reports, in one `review` object, what a reviewer
//! needs before running agent-written code.

use sarfarc::{check_source_with, render_human, run_source_with, Report, RunOptions};

fn strict() -> RunOptions {
    RunOptions {
        strict: true,
        ..RunOptions::default()
    }
}

fn ids(report: &Report) -> Vec<&str> {
    report.diagnostics.iter().map(|d| d.id.as_str()).collect()
}

/// Each capability built-in, the call that uses it, and the declaration
/// strict mode asks for.
const CALLS: [(&str, &str); 5] = [
    ("args()", "@allow(args)"),
    ("read_line()", "@allow(stdin)"),
    ("read_file(\"data/x.txt\")", "@allow(read)"),
    ("write_file(\"out.txt\", \"x\")", "@allow(write)"),
    ("env(\"HOME\")", "@allow(env)"),
];

#[test]
fn every_capability_needs_a_declaration_under_strict_and_the_fix_compiles() {
    for (call, declaration) in CALLS {
        let src = format!("main {{\n    x := {call}\n    echo(\"{{x}}\")\n}}\n");
        // Without strict, a program that declares nothing is checked as before.
        let plain = check_source_with("p.sfr", &src, &RunOptions::default());
        assert!(plain.ok, "{call}: {}", render_human(&plain.diagnostics));
        let refused = check_source_with("p.sfr", &src, &strict());
        assert_eq!(ids(&refused), ["SFR-E0075"], "{call}");
        let diag = &refused.diagnostics[0];
        assert_eq!(diag.span.start.line, 2, "{call}");
        let fix = diag.suggested_fix.as_deref().unwrap();
        assert!(fix.contains(&format!("`{declaration}`")), "{call}: {fix}");
        assert!(fix.contains("--strict"), "{call}: {fix}");
        // Pasting the declaration the fix names makes it check.
        let fixed = format!("{declaration}\n\n{src}");
        let report = check_source_with("p.sfr", &fixed, &strict());
        assert!(report.ok, "{call}: {}", render_human(&report.diagnostics));
    }
}

#[test]
fn args_and_stdin_need_no_declaration_without_strict_even_when_others_are_declared() {
    let src = "@allow(env: \"HOME\")\n\nmain {\n    h := env(\"HOME\")\n    a := args()\n    l := read_line()\n    echo(\"{len(a)}\")\n}\n";
    let report = check_source_with("p.sfr", src, &RunOptions::default());
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let refused = check_source_with("p.sfr", src, &strict());
    assert_eq!(ids(&refused), ["SFR-E0075", "SFR-E0075"]);
}

#[test]
fn args_and_stdin_declarations_follow_the_v0_52_rules() {
    // Unused, in any mode.
    let unused = "@allow(args)\n\nmain {\n    echo(1)\n}\n";
    for options in [RunOptions::default(), strict()] {
        let report = check_source_with("p.sfr", unused, &options);
        assert_eq!(ids(&report), ["SFR-E0075"]);
        assert!(report.diagnostics[0].message.contains("not used"));
    }
    // They take no value.
    let valued = "@allow(stdin: \"x\")\n\nmain {\n    l := read_line()\n}\n";
    let report = check_source_with("p.sfr", valued, &strict());
    assert_eq!(ids(&report), ["SFR-E0075"]);
    assert!(
        report.diagnostics[0]
            .suggested_fix
            .as_deref()
            .unwrap()
            .contains("`@allow(stdin)`"),
        "{:?}",
        report.diagnostics[0]
    );
    // Twice is redundant.
    let twice = "@allow(args)\n@allow(args)\n\nmain {\n    a := args()\n}\n";
    assert_eq!(
        ids(&check_source_with("p.sfr", twice, &strict())),
        ["SFR-E0075"]
    );
    // They are listed like the others, with no directory or name.
    let listed = check_source_with(
        "p.sfr",
        "@allow(args)\n\nmain {\n    a := args()\n}\n",
        &strict(),
    );
    assert!(listed.ok);
    assert_eq!(listed.capabilities.len(), 1);
    assert_eq!(listed.capabilities[0].kind, "args");
    assert_eq!(listed.capabilities[0].dir, None);
}

#[test]
fn a_strict_run_is_refused_before_anything_runs() {
    let src = "main {\n    echo(\"started\")\n    a := args()\n}\n";
    let report = run_source_with("p.sfr", src, &strict());
    assert_eq!(report.stdout, "");
    assert_eq!(ids(&report), ["SFR-E0075"]);
}

#[test]
fn an_imported_file_must_declare_too_and_the_file_you_run_covers_it() {
    let dir = std::env::temp_dir().join(format!("sarfar-strict-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lib.sfr"),
        "pub first_arg() -> string {\n    a := args()\n    return a[0]\n}\n",
    )
    .unwrap();
    let main = dir.join("main.sfr");
    let src = "import \"lib.sfr\"\n\nmain {\n    echo(first_arg())\n}\n";
    let path = main.display().to_string();
    let report = check_source_with(&path, src, &strict());
    assert_eq!(ids(&report), ["SFR-E0075"]);
    assert!(report.diagnostics[0].file.ends_with("lib.sfr"));
    std::fs::write(
        dir.join("lib.sfr"),
        "@allow(args)\n\npub first_arg() -> string {\n    a := args()\n    return a[0]\n}\n",
    )
    .unwrap();
    let report = check_source_with(&path, src, &strict());
    assert_eq!(ids(&report), ["SFR-E0075"]);
    assert!(report.diagnostics[0].file.ends_with("lib.sfr"));
    assert!(
        report.diagnostics[0].message.contains("not covered"),
        "{}",
        report.diagnostics[0].message
    );
    assert!(report.diagnostics[0]
        .suggested_fix
        .as_deref()
        .unwrap()
        .contains("`@allow(args)`"));
    let covered = format!("@allow(args)\n\n{src}");
    let report = check_source_with(&path, &covered, &strict());
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    std::fs::remove_dir_all(&dir).unwrap();
}

const REVIEWED: &str = r#"@allow(read: "data/")

struct Ledger {
    debit: money,
    credit: money
    invariant debit >= money(0d, "EUR")
}

vat(net: money) -> money
    requires net >= money(0d, "EUR")
    ensures result >= money(0d, "EUR")
{
    return mul(net, 0.19d, Rounding.HalfUp)
}

main {
    text := read_file("data/net.txt")
    parts := split(money(10.00d, "EUR"), 3, Leftover.Spread)
    d := add_months(date(2026, 1, 31), 1, MonthEnd.Clamp)
    n := day_count(date(2026, 1, 1), d, DayCount.Actual)
    raw := amount(vat(money(10.00d, "EUR")))
    also := parts[0].amount()
    echo("{raw} {also} {n}")
}
"#;

#[test]
fn a_strict_check_reports_everything_a_reviewer_needs_in_one_object() {
    let report = check_source_with("review.sfr", REVIEWED, &strict());
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let json = serde_json::to_value(&report).unwrap();
    let review = &json["review"];
    assert_eq!(review["strict"], true);
    // Declared capabilities.
    assert_eq!(review["capabilities"][0]["kind"], "read");
    assert_eq!(review["capabilities"][0]["dir"], "data/");
    // Contracts: the function's clauses and the struct's invariant.
    let contracts = review["contracts"].as_array().unwrap();
    assert_eq!(contracts.len(), 2, "{review:#}");
    assert_eq!(contracts[0]["kind"], "struct");
    assert_eq!(contracts[0]["name"], "Ledger");
    assert_eq!(contracts[0]["file"], "review.sfr");
    assert_eq!(contracts[0]["line"], 3);
    assert_eq!(
        contracts[0]["clauses"][0],
        serde_json::json!({"kind": "invariant", "text": "invariant debit >= money(0d, \"EUR\")", "line": 6})
    );
    assert_eq!(contracts[1]["kind"], "function");
    assert_eq!(contracts[1]["name"], "vat");
    assert_eq!(contracts[1]["clauses"].as_array().unwrap().len(), 2);
    assert_eq!(contracts[1]["clauses"][1]["kind"], "ensures");
    // Every convention chosen, with where and which variant.
    let choices = review["choices"].as_array().unwrap();
    let seen: Vec<(String, String, u64, String)> = choices
        .iter()
        .map(|c| {
            (
                c["enum"].as_str().unwrap().to_string(),
                c["variant"].as_str().unwrap().to_string(),
                c["line"].as_u64().unwrap(),
                c["function"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("Rounding".into(), "HalfUp".into(), 13, "vat".into()),
            ("Leftover".into(), "Spread".into(), 18, "main".into()),
            ("MonthEnd".into(), "Clamp".into(), 19, "main".into()),
            ("DayCount".into(), "Actual".into(), 20, "main".into()),
        ]
    );
    // Every place money is unwrapped, the method form included.
    let unwraps = review["unwraps"].as_array().unwrap();
    let lines: Vec<u64> = unwraps
        .iter()
        .map(|u| u["line"].as_u64().unwrap())
        .collect();
    assert_eq!(lines, [21, 22]);
    assert_eq!(unwraps[0]["builtin"], "amount");
    assert_eq!(unwraps[0]["function"], "main");
    // The limits a strict run with these options applies.
    assert_eq!(review["limits"]["max_steps"], 100_000_000);
    assert_eq!(review["limits"]["max_memory"], 256 * 1024 * 1024);
    assert_eq!(review["limits"]["max_output"], 16 * 1024 * 1024);
    // The human view comes from the same struct.
    let human = report.review.as_ref().unwrap().render_human();
    assert!(human.contains("review.sfr:13:"), "{human}");
    assert!(human.contains("Rounding.HalfUp"), "{human}");
    assert!(human.contains("amount"), "{human}");
}

#[test]
fn the_review_schema_is_stable() {
    let report = check_source_with("review.sfr", REVIEWED, &strict());
    let json = serde_json::to_value(&report).unwrap();
    let review = json["review"].as_object().unwrap();
    let keys: Vec<&str> = review.keys().map(String::as_str).collect();
    let mut sorted = keys.clone();
    sorted.sort();
    assert_eq!(
        sorted,
        [
            "capabilities",
            "choices",
            "contracts",
            "doorways",
            "entries",
            "limits",
            "strict",
            "unwraps"
        ]
    );
    let limits: Vec<&String> = review["limits"].as_object().unwrap().keys().collect();
    // `max_source` since the second review of v0.79.
    assert_eq!(limits.len(), 6);
    for key in [
        "max_steps",
        "max_memory",
        "max_output",
        "max_source",
        "audit_max_records",
        "audit_max_bytes",
    ] {
        assert!(review["limits"].get(key).is_some(), "{key}");
    }
    for c in review["choices"].as_array().unwrap() {
        let mut k: Vec<&String> = c.as_object().unwrap().keys().collect();
        k.sort();
        assert_eq!(
            k,
            ["column", "enum", "file", "function", "line", "named", "variant"]
        );
    }
    for u in review["unwraps"].as_array().unwrap() {
        let mut k: Vec<&String> = u.as_object().unwrap().keys().collect();
        k.sort();
        assert_eq!(k, ["builtin", "column", "file", "function", "line"]);
    }
    for d in review["doorways"].as_array().unwrap() {
        let mut k: Vec<&String> = d.as_object().unwrap().keys().collect();
        k.sort();
        // `value` since the second review of v0.79.
        assert_eq!(
            k,
            [
                "builtin",
                "column",
                "direction",
                "file",
                "function",
                "line",
                "value"
            ]
        );
    }
    // Without strict there is no review.
    let plain = check_source_with("review.sfr", REVIEWED, &RunOptions::default());
    assert!(serde_json::to_value(&plain)
        .unwrap()
        .get("review")
        .is_none());
}

#[test]
fn a_program_that_does_not_check_gets_no_review() {
    // A review is only given for a program that checks: one that does
    // not check has diagnostics to fix first.
    let report = check_source_with("bad.sfr", "main {\n    echo(nope)\n}\n", &strict());
    assert!(!report.ok);
    assert!(report.review.is_none());
}

#[test]
fn editors_hover_complete_and_format_the_new_declarations() {
    let source =
        "@allow(args)\n@allow(stdin)\n\nmain {\n    echo(args())\n    echo(read_line())\n}\n";
    let (_, text) = sarfarc::allow_at("e.sfr", source, 1, 3).unwrap();
    assert!(text.contains("`args`"), "{text}");
    assert!(text.contains("--strict"), "{text}");
    let (_, text) = sarfarc::allow_at("e.sfr", source, 2, 3).unwrap();
    assert!(text.contains("`read_line`"), "{text}");
    assert!(text.contains("standard input"), "{text}");
    let labels: Vec<String> = sarfarc::completions_at("e.sfr", "@allow(st\n", 1, 10)
        .into_iter()
        .map(|c| c.label)
        .collect();
    assert_eq!(labels, ["stdin"]);
    assert_eq!(sarfarc::format_source("e.sfr", source).unwrap(), source);
}
