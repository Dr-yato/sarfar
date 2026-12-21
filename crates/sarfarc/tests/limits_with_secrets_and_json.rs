//! Limits, strict mode, and the audit log together with secret values and
//! typed JSON: the memory model counts a secret and a decoded value like
//! any other, JSON stays charged in steps and memory, diagnostics cut at
//! their bound keep the `<secret>` mark, the audit log and the review
//! never hold a secret's content and record every `reveal` and `mask`,
//! the review lists the JSON conversions and `@allow(reveal)`, and strict
//! mode and `@allow(reveal)` agree.

#[path = "support/canary.rs"]
mod canary;

use serde_json::Value;

use sarfarc::{
    check_source_with, render_human, run_source_with, AuditOptions, AuditTo, EnvAccess, Report,
    RunOptions, DEFAULT_AUDIT_BYTES,
};

fn ids(report: &Report) -> Vec<&str> {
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

fn records(report: &Report) -> Vec<Value> {
    report
        .audit
        .iter()
        .map(|r| serde_json::to_value(r).unwrap())
        .collect()
}

fn canary_env() -> RunOptions {
    std::env::set_var(canary::VAR, canary::CANARY);
    RunOptions {
        env: EnvAccess::Names(vec![canary::VAR.into()]),
        ..RunOptions::default()
    }
}

#[test]
fn secrets_are_counted_like_any_value() {
    let src = "main {\n    mut keep := [secret(\"x\")]\n    while true {\n        push(&mut keep, secret(\"abcdefgh\"))\n    }\n}\n";
    let options = RunOptions {
        max_memory: Some(1 << 20),
        max_steps: Some(50_000_000),
        ..RunOptions::default()
    };
    let report = run_source_with("s.sfr", src, &options);
    assert_eq!(
        ids(&report),
        ["SFR-E0109"],
        "{}",
        render_human(&report.diagnostics)
    );
}

/// A document of `n` numbers.
fn document(n: usize) -> String {
    let numbers: Vec<String> = (0..n).map(|i| i.to_string()).collect();
    format!("[{}]", numbers.join(","))
}

#[test]
fn json_is_charged_in_steps_and_counted_in_memory_at_the_call() {
    let src = |n: usize| {
        format!(
            "main {{\n    text := \"{}\"\n    xs: Result[[int], string] := from_json(text)\n    echo(len(xs.expect(\"a list\")))\n}}\n",
            document(n)
        )
    };
    // 200,000 numbers become 200,000 values of 64 bytes: over 4 MiB.
    let big = src(200_000);
    let memory = RunOptions {
        max_memory: Some(4 << 20),
        ..RunOptions::default()
    };
    let report = run_source_with("j.sfr", &big, &memory);
    assert_eq!(
        ids(&report),
        ["SFR-E0109"],
        "{}",
        render_human(&report.diagnostics)
    );
    let d = &report.diagnostics[0];
    assert_eq!(d.span.start.line, 3);
    assert!(d.message.contains("`from_json`"), "{}", d.message);
    let steps = RunOptions {
        max_steps: Some(10_000),
        ..RunOptions::default()
    };
    let report = run_source_with("j.sfr", &big, &steps);
    assert_eq!(ids(&report), ["SFR-E0064"]);
    assert_eq!(report.diagnostics[0].span.start.line, 3);
    // With room, the same document decodes.
    let roomy = RunOptions {
        max_memory: Some(256 << 20),
        max_steps: Some(100_000_000),
        ..RunOptions::default()
    };
    let report = run_source_with("j.sfr", &big, &roomy);
    assert_eq!(
        report.stdout,
        "200000\n",
        "{}",
        render_human(&report.diagnostics)
    );
    // Encoding: the text `to_json` builds counts too.
    let encode =
        "main {\n    xs := to_array(0..200000)\n    t := to_json(xs)\n    echo(len(t))\n}\n";
    let report = run_source_with(
        "e.sfr",
        encode,
        &RunOptions {
            max_memory: Some(14 << 20),
            ..RunOptions::default()
        },
    );
    assert_eq!(
        ids(&report),
        ["SFR-E0109"],
        "{}",
        render_human(&report.diagnostics)
    );
}

#[test]
fn a_cut_diagnostic_keeps_the_secret_mark_and_never_the_secret() {
    // A failed `assert_eq` of a struct with a secret and a long text: the
    // message is cut, the mark stays, the content never shows.
    let src = format!(
        "@allow(env: \"{var}\")\n\nstruct Row {{\n    key: secret[string],\n    note: string\n}}\n\nkey() -> secret[string] {{\n    return env_secret(\"{var}\").expect(\"set\")\n}}\n\nmain {{\n    a := Row(key: key(), note: repeated(\"n\", 100000))\n    b := Row(key: key(), note: \"m\")\n    assert_eq(a, b)\n}}\n",
        var = canary::VAR
    );
    let report = run_source_with("d.sfr", &src, &canary_env());
    assert!(!report.ok);
    let human = render_human(&report.diagnostics);
    let json = serde_json::to_string(&report).unwrap();
    assert!(human.contains("<secret>"), "{human}");
    assert!(human.len() < 20_000, "{}", human.len());
    canary::assert_absent(&human, "a cut diagnostic");
    canary::assert_absent(&json, "a cut diagnostic as JSON");
}

#[test]
fn the_audit_log_records_reveal_and_mask_and_never_a_secret() {
    let src = format!(
        "@allow(env: \"{var}\")\n@allow(reveal)\n\nkey() -> secret[string] {{\n    return env_secret(\"{var}\").expect(\"set\")\n}}\n\nmain {{\n    echo(mask(key(), 4))\n    shown := reveal(key())\n    echo(len(shown) > 0)\n}}\n",
        var = canary::VAR
    );
    let report = run_source_with("a.sfr", &src, &audited(canary_env()));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let all = records(&report);
    let secret: Vec<&Value> = all.iter().filter(|r| r["record"] == "secret").collect();
    assert_eq!(secret.len(), 2, "{all:?}");
    assert_eq!(secret[0]["builtin"], "mask");
    assert_eq!(secret[0]["line"], 9);
    assert_eq!(secret[1]["builtin"], "reveal");
    assert_eq!(secret[1]["line"], 10);
    assert_eq!(secret[1]["function"], "main");
    canary::assert_absent(&serde_json::to_string(&all).unwrap(), "the audit log");
    // The environment record names the variable, never its value.
    let env = all.iter().find(|r| r["record"] == "capability").unwrap();
    assert_eq!(env["target"], canary::VAR);
}

#[test]
fn the_review_lists_json_conversions_and_reveal_declarations() {
    let src = "@allow(reveal)\n\nstruct Line {\n    net: money,\n    account: secret[string]\n}\n\nmain {\n    l := Line.from_json(\"\\{\\}\").expect(\"a line\")\n    echo(to_json(l.net))\n    echo(to_json_numbers(l.net))\n    echo(len(reveal(l.account)))\n}\n";
    let options = RunOptions {
        strict: true,
        ..RunOptions::default()
    };
    let report = check_source_with("r.sfr", src, &options);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let review = serde_json::to_value(report.review.as_ref().unwrap()).unwrap();
    let doors: Vec<(u64, String, String, String)> = review["doorways"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["line"].as_u64().unwrap(),
                d["direction"].as_str().unwrap().to_string(),
                d["builtin"].as_str().unwrap().to_string(),
                d["value"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    for (line, direction, builtin) in [
        (9, "enters", "from_json"),
        (10, "leaves", "to_json"),
        (11, "leaves", "to_json_numbers"),
    ] {
        assert!(
            doors.contains(&(line, direction.into(), builtin.into(), "json, exact".into())),
            "{builtin}: {doors:?}"
        );
    }
    let kinds: Vec<&str> = review["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["reveal"]);
}

#[test]
fn strict_mode_and_allow_reveal_agree() {
    let body = format!(
        "key() -> secret[string] {{\n    return env_secret(\"{var}\").expect(\"set\")\n}}\n\nmain {{\n    echo(len(reveal(key())) > 0)\n}}\n",
        var = canary::VAR
    );
    let env = format!("@allow(env: \"{}\")\n", canary::VAR);
    let strict = RunOptions {
        strict: true,
        ..canary_env()
    };
    // Declared both ways: runs, strict or not.
    let both = format!("{env}@allow(reveal)\n\n{body}");
    for options in [&strict, &canary_env()] {
        let report = run_source_with("s.sfr", &both, options);
        assert_eq!(
            report.stdout,
            "true\n",
            "{}",
            render_human(&report.diagnostics)
        );
    }
    // Without `@allow(reveal)`: SFR-E0118, strict or not.
    let no_reveal = format!("{env}\n{body}");
    for options in [&strict, &canary_env()] {
        let report = run_source_with("s.sfr", &no_reveal, options);
        assert!(ids(&report).contains(&"SFR-E0118"), "{:?}", ids(&report));
    }
    // Strict mode also wants the `env` declaration; `reveal` alone does
    // not stand in for it.
    let no_env = format!("@allow(reveal)\n\n{body}");
    let report = run_source_with("s.sfr", &no_env, &strict);
    assert_eq!(
        ids(&report),
        ["SFR-E0075"],
        "{}",
        render_human(&report.diagnostics)
    );
}

/// The canary corpus through an audited run and a strict check and run:
/// neither the log nor the review ever holds the secret, whatever the
/// program does, `reveal` included (what `reveal` gives goes to output,
/// which the corpus's own scans cover).
#[test]
fn no_audit_log_or_review_shows_the_canary() {
    let options = canary_env();
    for program in canary::corpus() {
        let path = program.path.to_str().unwrap();
        // Strict mode wants `@allow(env)` in every file that reads the
        // environment; the corpus declares it where it reads it.
        let strict = RunOptions {
            strict: true,
            ..options.clone()
        };
        let checked = check_source_with(path, &program.source, &strict);
        let review = serde_json::to_string(&checked).unwrap();
        canary::assert_absent(&review, &format!("the strict check of {}", program.name));
        if program.tests {
            continue;
        }
        for run in [audited(options.clone()), audited(strict.clone())] {
            let report = run_source_with(path, &program.source, &run);
            let log = serde_json::to_string(&report.audit).unwrap();
            canary::assert_absent(&log, &format!("the audit log of {}", program.name));
            let diagnostics = render_human(&report.diagnostics);
            canary::assert_absent(
                &diagnostics,
                &format!("the diagnostics of {}", program.name),
            );
            if !program.reveals {
                canary::assert_absent(&report.stdout, &program.name);
            }
        }
    }
}
