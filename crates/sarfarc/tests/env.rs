//! v0.67: environment variables behind a capability. `env(name)` reads one
//! variable as an `Option[string]`, only when the person who runs the
//! program grants it (`--allow-env`, `--allow-env=NAME,...`, or the
//! `allow_env` argument of `sarfar mcp`). `@allow(env)` and
//! `@allow(env: "NAME")` declare it, checked against the code (`SFR-E0075`)
//! and the grant (`SFR-E0076`) exactly like `@allow(read...)`.
//!
//! Tests never read a variable the machine happens to have: the ones they
//! read are set here, with names no machine has, or are expected unset.

use sarfarc::{
    allow_at, check_source, completions_at, format_source, render_human, run_source_with,
    same_env_name, signature_help_at, test_source_with, type_at, EnvAccess, Interface, Report,
    RunOptions,
};

/// A variable this test binary sets for itself, with a value only these
/// tests know. Each test that needs one uses its own name, so tests running
/// at the same time never touch the same variable.
fn set(name: &str, value: &str) {
    std::env::set_var(name, value);
}

const UNSET: &str = "SARFAR_V067_SURELY_UNSET_VARIABLE";

fn ids(report: &Report) -> Vec<&str> {
    report.diagnostics.iter().map(|d| d.id.as_str()).collect()
}

fn names(list: &[&str]) -> EnvAccess {
    EnvAccess::Names(list.iter().map(|n| n.to_string()).collect())
}

fn with_env(env: EnvAccess) -> RunOptions {
    RunOptions {
        env,
        ..RunOptions::default()
    }
}

fn run(source: &str, options: &RunOptions) -> Report {
    run_source_with("env.sfr", source, options)
}

fn reads(name: &str) -> String {
    format!("main {{\n    echo(\"started\")\n    echo(env(\"{name}\"))\n}}\n")
}

// ------------------------------------------------------------------ types

#[test]
fn env_takes_a_string_and_gives_an_optional_string() {
    let fine = "main {\n    value := env(\"HOME\")\n    echo(value.unwrap_or(\"none\"))\n}\n";
    assert!(check_source("t.sfr", fine).ok);
    let (_, ty) = type_at("t.sfr", fine, 3, 10).unwrap();
    assert_eq!(ty, "Option[string]");
    let wrong = "main {\n    x: int := env(\"HOME\")\n    echo(x)\n}\n";
    assert_eq!(ids(&check_source("t.sfr", wrong)), ["SFR-E0008"]);
    let number = "main {\n    echo(env(1))\n}\n";
    assert_eq!(ids(&check_source("t.sfr", number)), ["SFR-E0008"]);
    let none = "main {\n    echo(env())\n}\n";
    assert_eq!(ids(&check_source("t.sfr", none)), ["SFR-E0009"]);
    // `?` and `match` work on it like on any `Option`.
    let tried = "home() -> Option[string] {\n    h := env(\"HOME\")?\n    return Option.Some(value: h)\n}\n\nmain {\n    match env(\"HOME\") {\n        Some(value) {\n            echo(value)\n        }\n        None {\n            echo(home())\n        }\n    }\n}\n";
    assert!(check_source("t.sfr", tried).ok);
}

#[test]
fn the_name_is_read_not_moved() {
    let source = "main {\n    name := \"HOME\"\n    first := env(name)\n    echo(name)\n    echo(first)\n}\n";
    assert!(check_source("t.sfr", source).ok);
}

#[test]
fn a_function_of_your_own_cannot_be_named_env() {
    // Until v0.73 a program's own `env` took the name, and needed no
    // grant. Since v0.74 the name is reserved for the built-in
    // (SFR-E0007), so `env(...)` always reads the environment and always
    // needs its capability. A local of that name is still a local.
    let source =
        "@allow(read)\n\nenv(name: string) -> int {\n    return len(name)\n}\n\nmain {\n    echo(env(\"abc\"))\n    echo(read_file(\"x\").is_err())\n}\n";
    let report = check_source("t.sfr", source);
    assert_eq!(ids(&report), ["SFR-E0007"]);
    assert_eq!(
        report.diagnostics[0].message,
        "`env` is a built-in function, and a program cannot declare a function of that name"
    );
    let ran = run(
        source,
        &RunOptions {
            read: sarfarc::Access::Everywhere,
            ..RunOptions::default()
        },
    );
    assert_eq!(ids(&ran), ["SFR-E0007"]);
    assert_eq!(ran.stdout, "");
    let source = "@allow(read)\n\nmain {\n    env := 3\n    echo(env)\n    echo(read_file(\"x\").is_err())\n}\n";
    let ran = run(
        source,
        &RunOptions {
            read: sarfarc::Access::Everywhere,
            ..RunOptions::default()
        },
    );
    assert_eq!(ran.stdout, "3\ntrue\n");
}

// ------------------------------------------------------------ the run

#[test]
fn a_granted_variable_is_read_and_an_unset_one_is_none() {
    set("SARFAR_V067_GREETING", "hello from the test");
    for grant in [EnvAccess::All, names(&["SARFAR_V067_GREETING", UNSET])] {
        let report = run(&reads("SARFAR_V067_GREETING"), &with_env(grant.clone()));
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        assert_eq!(
            report.stdout,
            "started\nOption.Some(value: \"hello from the test\")\n"
        );
        let report = run(&reads(UNSET), &with_env(grant));
        assert_eq!(report.stdout, "started\nOption.None\n");
    }
}

#[test]
fn without_a_grant_the_call_stops_the_program_and_names_the_flag() {
    set("SARFAR_V067_SECRET", "do not leak");
    // An empty list grants nothing, like no flag.
    for grant in [EnvAccess::Denied, names(&[])] {
        let report = run(&reads("SARFAR_V067_SECRET"), &with_env(grant));
        assert_eq!(ids(&report), ["SFR-E0094"]);
        // The output before the call is kept; the value never appears.
        assert_eq!(report.stdout, "started\n");
        let d = &report.diagnostics[0];
        assert_eq!(d.category, sarfarc::Category::Capability);
        assert_eq!(d.span.start.line, 3);
        assert!(d.message.contains("permission denied"), "{}", d.message);
        assert!(d.message.contains("`SARFAR_V067_SECRET`"), "{}", d.message);
        assert!(d.message.contains("`--allow-env`"), "{}", d.message);
        assert!(!d.message.contains("do not leak"));
        let fix = d.suggested_fix.as_deref().unwrap();
        assert!(fix.contains("`--allow-env=SARFAR_V067_SECRET`"), "{fix}");
        assert!(!fix.contains("allow_env"), "{fix}");
    }
    // Other grants do not count.
    let files = RunOptions {
        read: sarfarc::Access::Everywhere,
        write: sarfarc::Access::Everywhere,
        ..RunOptions::default()
    };
    assert_eq!(
        ids(&run(&reads("SARFAR_V067_SECRET"), &files)),
        ["SFR-E0094"]
    );
}

#[test]
fn under_mcp_the_refusal_names_the_tool_argument() {
    let options = RunOptions {
        interface: Interface::Mcp,
        ..RunOptions::default()
    };
    let report = run(&reads(UNSET), &options);
    assert_eq!(ids(&report), ["SFR-E0094"]);
    let d = &report.diagnostics[0];
    assert!(d.message.contains("`allow_env`"), "{}", d.message);
    assert!(!d.message.contains("--allow"), "{}", d.message);
    let fix = d.suggested_fix.as_deref().unwrap();
    assert!(
        fix.contains(&format!("\"allow_env\": [\"{UNSET}\"]")),
        "{fix}"
    );
    assert!(!fix.contains("--allow"), "{fix}");
}

#[test]
fn a_list_grant_reaches_only_its_names() {
    set("SARFAR_V067_LISTED", "listed");
    set("SARFAR_V067_UNLISTED", "unlisted");
    let options = with_env(names(&["SARFAR_V067_LISTED", "SARFAR_V067_OTHER"]));
    let report = run(&reads("SARFAR_V067_LISTED"), &options);
    assert!(report.stdout.contains("\"listed\""), "{}", report.stdout);
    let report = run(&reads("SARFAR_V067_UNLISTED"), &options);
    assert_eq!(ids(&report), ["SFR-E0094"]);
    let d = &report.diagnostics[0];
    // A grant was given, so the message names what it covers.
    assert!(
        d.message
            .contains("(`SARFAR_V067_LISTED`, `SARFAR_V067_OTHER`)"),
        "{}",
        d.message
    );
    assert!(!report.stdout.contains("unlisted"));
    let fix = d.suggested_fix.as_deref().unwrap();
    assert!(
        fix.contains("--allow-env=SARFAR_V067_LISTED,SARFAR_V067_OTHER,SARFAR_V067_UNLISTED"),
        "{fix}"
    );
    let mcp = RunOptions {
        interface: Interface::Mcp,
        ..options
    };
    let report = run(&reads("SARFAR_V067_UNLISTED"), &mcp);
    let fix = report.diagnostics[0].suggested_fix.as_deref().unwrap();
    assert!(
        fix.contains(
            "\"allow_env\": [\"SARFAR_V067_LISTED\", \"SARFAR_V067_OTHER\", \"SARFAR_V067_UNLISTED\"]"
        ),
        "{fix}"
    );
}

#[test]
fn a_name_no_platform_allows_is_an_invalid_argument() {
    // Checked before the grant: it can name no variable at all.
    for name in ["", "A=B"] {
        for grant in [EnvAccess::All, EnvAccess::Denied] {
            let report = run(&reads(name), &with_env(grant));
            assert_eq!(ids(&report), ["SFR-E0047"], "{name:?}");
            assert_eq!(report.stdout, "started\n");
        }
    }
}

#[test]
fn tests_read_the_environment_through_the_same_grant() {
    set("SARFAR_V067_IN_TEST", "in a test");
    let source = format!(
        "test \"granted\" {{\n    assert_eq(env(\"SARFAR_V067_IN_TEST\").unwrap_or(\"\"), \"in a test\")\n}}\n\ntest \"unset\" {{\n    assert(env(\"{UNSET}\").is_none())\n}}\n"
    );
    let report = test_source_with("t.sfr", &source, &with_env(EnvAccess::All), None);
    assert!(report.ok, "{report:?}");
    assert_eq!(report.passed, 2);
    let report = test_source_with("t.sfr", &source, &RunOptions::default(), None);
    assert_eq!(report.failed, 2);
    assert_eq!(report.tests[0].diagnostics[0].id, "SFR-E0094");
}

#[test]
fn names_compare_as_the_platform_compares_them() {
    // Windows looks variables up without regard to case; other systems
    // match them exactly. Both rules are checked on every host.
    assert!(same_env_name("HOME", "HOME", false));
    assert!(!same_env_name("Home", "HOME", false));
    assert!(same_env_name("Path", "PATH", true));
    assert!(!same_env_name("PATH", "PATHS", true));
    let grant = names(&["SARFAR_V067_CASE"]);
    assert!(grant.allows("SARFAR_V067_CASE"));
    assert_eq!(grant.allows("sarfar_v067_case"), cfg!(windows));
    assert!(EnvAccess::All.allows("anything"));
    assert!(!EnvAccess::Denied.allows("anything"));
}

// ------------------------------------------------------- declarations

#[test]
fn declarations_parse_format_and_hover() {
    let source = "@ allow ( env : \"SARFAR_V067_A\" )\n@allow(\n    env\n)\n\nmain {\n    echo(env(\"SARFAR_V067_A\"))\n}\n";
    let formatted = format_source("f.sfr", source).unwrap();
    assert_eq!(
        formatted,
        "@allow(env: \"SARFAR_V067_A\")\n@allow(env)\n\nmain {\n    echo(env(\"SARFAR_V067_A\"))\n}\n"
    );
    assert_eq!(format_source("f.sfr", &formatted).unwrap(), formatted);
    let (_, text) = allow_at("f.sfr", &formatted, 1, 3).unwrap();
    assert!(text.contains("`env`"), "{text}");
    assert!(text.contains("`SARFAR_V067_A`"), "{text}");
    assert!(text.contains("--allow-env"), "{text}");
    assert!(text.contains("allow_env"), "{text}");
    let (_, text) = allow_at("f.sfr", &formatted, 2, 3).unwrap();
    assert!(text.contains("any variable"), "{text}");
    // A wrong kind names the three there are.
    let report = check_source("bad.sfr", "@allow(net)\n\nmain {\n    echo(1)\n}\n");
    assert_eq!(ids(&report), ["SFR-E0005"]);
    assert!(
        report.diagnostics[0].message.contains("`env`"),
        "{}",
        report.diagnostics[0].message
    );
}

#[test]
fn completion_offers_env_inside_allow() {
    let labels = |source: &str, line: u32, column: u32| -> Vec<String> {
        completions_at("c.sfr", source, line, column)
            .into_iter()
            .map(|c| c.label)
            .collect()
    };
    assert_eq!(
        labels("@allow(\n", 1, 8),
        ["read", "write", "env", "db_read", "db_write", "args", "stdin", "reveal"]
    );
    assert_eq!(labels("@allow(en\n", 1, 10), ["env"]);
    // And the built-in where an expression goes, with its signature.
    let source = "main {\n    x := en\n}\n";
    let found = completions_at("c.sfr", source, 2, 12);
    assert!(found.iter().any(|c| c.label == "env"), "{found:?}");
    let call = "main {\n    echo(env(\"HOME\"))\n}\n";
    let help = signature_help_at("c.sfr", call, 2, 15).expect("help");
    assert_eq!(help.label, "env(name: string) -> Option[string]");
}

#[test]
fn every_call_needs_a_declaration_once_a_program_declares() {
    let undeclared =
        "@allow(read)\n\nmain {\n    echo(read_file(\"a\"))\n    echo(env(\"X\"))\n}\n";
    let report = check_source("t.sfr", undeclared);
    assert_eq!(ids(&report), ["SFR-E0075"]);
    let d = &report.diagnostics[0];
    assert_eq!(d.span.start.line, 5);
    assert!(
        d.message
            .contains("calls `env` without declaring `@allow(env)`"),
        "{}",
        d.message
    );
    let fix = d.suggested_fix.as_deref().unwrap();
    assert!(fix.contains("`@allow(env: \"NAME\")`"), "{fix}");
    assert!(!fix.contains("dir"), "{fix}");
    // In a closure, a method, and a test too.
    let hidden = "@allow(env: \"X\")\n\nstruct S {\n    n: int\n}\n\nimpl S {\n    get(self: &S) -> bool {\n        return env(\"Y\").is_some()\n    }\n}\n\ntest \"t\" {\n    f := fn() { env(\"Z\") }\n    assert(f().is_none())\n}\n\nmain {\n    echo(env(\"X\"))\n}\n";
    assert!(check_source("t.sfr", hidden).ok);
    let none = hidden.replace("@allow(env: \"X\")\n\n", "@allow(read)\n\n");
    let report = check_source("t.sfr", &none);
    // The three calls, and `@allow(read)`, which nothing uses.
    assert_eq!(
        ids(&report),
        ["SFR-E0075", "SFR-E0075", "SFR-E0075", "SFR-E0075"]
    );
    // Without any declaration nothing is checked, as before.
    assert!(check_source("t.sfr", "main {\n    echo(env(\"X\"))\n}\n").ok);
}

#[test]
fn unused_redundant_and_malformed_declarations_are_errors() {
    let message = |source: &str| -> Vec<String> {
        check_source("t.sfr", source)
            .diagnostics
            .iter()
            .map(|d| {
                assert_eq!(d.id, "SFR-E0075", "{d:?}");
                d.message.clone()
            })
            .collect()
    };
    let unused = message("@allow(env: \"X\")\n\nmain {\n    echo(1)\n}\n");
    assert_eq!(unused.len(), 1);
    assert!(
        unused[0].contains("nothing in this file calls `env`"),
        "{unused:?}"
    );
    let twice =
        message("@allow(env: \"X\")\n@allow(env: \"X\")\n\nmain {\n    echo(env(\"X\"))\n}\n");
    assert!(twice[0].contains("declared twice"), "{twice:?}");
    let covered = message("@allow(env)\n@allow(env: \"X\")\n\nmain {\n    echo(env(\"X\"))\n}\n");
    assert!(
        covered[0].contains("already covered by `@allow(env)`"),
        "{covered:?}"
    );
    // Two different names are two declarations, not one too many.
    assert!(
        message("@allow(env: \"X\")\n@allow(env: \"Y\")\n\nmain {\n    echo(env(\"X\"))\n}\n")
            .is_empty()
    );
    // A name, not a path: `/`, `.`, and `..` are only odd names.
    assert!(message("@allow(env: \"a/../b\")\n\nmain {\n    echo(env(\"X\"))\n}\n").is_empty());
    let empty = message("@allow(env: \"\")\n\nmain {\n    echo(env(\"X\"))\n}\n");
    assert!(empty[0].contains("is empty"), "{empty:?}");
    let equals = message("@allow(env: \"A=B\")\n\nmain {\n    echo(env(\"X\"))\n}\n");
    assert!(
        equals[0].contains("not the name of an environment variable"),
        "{equals:?}"
    );
}

#[test]
fn the_declarations_are_listed_as_capabilities() {
    let source = "@allow(env: \"SARFAR_V067_A\")\n@allow(read)\n\nmain {\n    echo(env(\"SARFAR_V067_A\"))\n    echo(read_file(\"x\"))\n}\n";
    let report = check_source("t.sfr", source);
    assert!(report.ok);
    let caps = &report.capabilities;
    assert_eq!(caps.len(), 2);
    assert_eq!(caps[0].kind, "env");
    assert_eq!(caps[0].name.as_deref(), Some("SARFAR_V067_A"));
    assert_eq!(caps[0].dir, None);
    assert_eq!(caps[0].path, None);
    assert_eq!(caps[1].kind, "read");
    assert_eq!(caps[1].name, None);
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["capabilities"][0]["name"], "SARFAR_V067_A");
    // A read or write declaration has no `name`: its JSON is as before.
    assert!(json["capabilities"][1].get("name").is_none());
    let bare = check_source("t.sfr", "@allow(env)\n\nmain {\n    echo(env(\"X\"))\n}\n");
    assert_eq!(bare.capabilities[0].name, None);
}

#[test]
fn a_declared_name_must_be_granted_before_the_program_starts() {
    let source = "@allow(env: \"SARFAR_V067_A\")\n\nmain {\n    echo(\"started\")\n    echo(env(\"SARFAR_V067_A\").is_some())\n}\n";
    for grant in [EnvAccess::Denied, names(&["SARFAR_V067_B"])] {
        let report = run(source, &with_env(grant.clone()));
        assert_eq!(ids(&report), ["SFR-E0076"]);
        assert_eq!(report.stdout, "");
        let d = &report.diagnostics[0];
        assert!(d.message.contains("did not start"), "{}", d.message);
        let fix = d.suggested_fix.as_deref().unwrap();
        assert!(fix.contains("`--allow-env=SARFAR_V067_A`"), "{fix}");
        let mcp = RunOptions {
            env: grant,
            interface: Interface::Mcp,
            ..RunOptions::default()
        };
        let fix = run(source, &mcp).diagnostics[0]
            .suggested_fix
            .clone()
            .unwrap();
        assert!(
            fix.contains("`\"allow_env\": [\"SARFAR_V067_A\"]`"),
            "{fix}"
        );
    }
    for grant in [EnvAccess::All, names(&["SARFAR_V067_B", "SARFAR_V067_A"])] {
        let report = run(source, &with_env(grant));
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        assert_eq!(report.stdout, "started\nfalse\n");
    }
}

#[test]
fn a_wider_grant_is_narrowed_to_the_declared_names() {
    set("SARFAR_V067_WIDE", "declared");
    set("SARFAR_V067_UNDECLARED", "kept from the program");
    let source = "@allow(env: \"SARFAR_V067_WIDE\")\n\nmain {\n    echo(env(\"SARFAR_V067_WIDE\"))\n    echo(env(args()[0]))\n}\n";
    for grant in [
        EnvAccess::All,
        names(&["SARFAR_V067_WIDE", "SARFAR_V067_UNDECLARED"]),
    ] {
        let mut options = with_env(grant);
        options.args = vec!["SARFAR_V067_UNDECLARED".to_string()];
        let report = run(source, &options);
        assert_eq!(ids(&report), ["SFR-E0094"]);
        assert_eq!(report.stdout, "Option.Some(value: \"declared\")\n");
        let d = &report.diagnostics[0];
        assert!(
            d.message
                .contains("this program declares (`@allow(env: \"SARFAR_V067_WIDE\")`)"),
            "{}",
            d.message
        );
        let fix = d.suggested_fix.as_deref().unwrap();
        assert!(
            fix.contains("`@allow(env: \"SARFAR_V067_UNDECLARED\")`"),
            "{fix}"
        );
    }
}

#[test]
fn a_bare_declaration_takes_the_grant_as_given() {
    set("SARFAR_V067_BARE", "bare");
    let source = "@allow(env)\n\nmain {\n    echo(env(args()[0]))\n}\n";
    let report = run(source, &RunOptions::default());
    assert_eq!(ids(&report), ["SFR-E0076"]);
    let fix = report.diagnostics[0].suggested_fix.as_deref().unwrap();
    assert!(fix.contains("`--allow-env`"), "{fix}");
    assert!(fix.contains("`--allow-env=NAME`"), "{fix}");
    let mut options = with_env(names(&["SARFAR_V067_BARE"]));
    options.args = vec!["SARFAR_V067_BARE".to_string()];
    assert_eq!(
        run(source, &options).stdout,
        "Option.Some(value: \"bare\")\n"
    );
    options.args = vec![UNSET.to_string()];
    assert_eq!(ids(&run(source, &options)), ["SFR-E0094"]);
    options.env = EnvAccess::All;
    assert_eq!(run(source, &options).stdout, "Option.None\n");
}

#[test]
fn missing_grants_of_several_kinds_are_listed_together() {
    let source = "@allow(read: \".\")\n@allow(env: \"SARFAR_V067_A\")\n@allow(env: \"SARFAR_V067_B\")\n\nmain {\n    echo(read_file(\"x\").is_err())\n    echo(env(\"SARFAR_V067_A\"))\n    echo(env(\"SARFAR_V067_B\"))\n}\n";
    let dir = std::env::temp_dir();
    let path = dir.join("sarfar-v067-env-main.sfr").display().to_string();
    let report = run_source_with(&path, source, &RunOptions::default());
    assert_eq!(ids(&report), ["SFR-E0076", "SFR-E0076", "SFR-E0076"]);
    let fix = report.diagnostics[1].suggested_fix.as_deref().unwrap();
    assert!(
        fix.contains("--allow-env=SARFAR_V067_A,SARFAR_V067_B"),
        "{fix}"
    );
    let mcp = RunOptions {
        interface: Interface::Mcp,
        ..RunOptions::default()
    };
    let report = run_source_with(&path, source, &mcp);
    let fix = report.diagnostics[1].suggested_fix.as_deref().unwrap();
    assert!(
        fix.contains("\"allow_env\": [\"SARFAR_V067_A\", \"SARFAR_V067_B\"]"),
        "{fix}"
    );
}

#[test]
fn imported_declarations_must_be_covered_by_the_file_you_run() {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-v067-env-imports-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lib.sfr"),
        "@allow(env: \"SARFAR_V067_LIB\")\n\nlib_value() -> bool {\n    return env(\"SARFAR_V067_LIB\").is_some()\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("bare.sfr"),
        "@allow(env)\n\nany_value(name: string) -> bool {\n    return env(name).is_some()\n}\n",
    )
    .unwrap();
    let main = dir.join("main.sfr").display().to_string();
    let check = |source: &str| check_source(&main, source);
    // Not covered: the file you run declares something else.
    let report = check("import \"lib.sfr\"\n@allow(env: \"SARFAR_V067_OTHER\")\n\nmain {\n    echo(lib_value())\n    echo(env(\"SARFAR_V067_OTHER\"))\n}\n");
    assert_eq!(ids(&report), ["SFR-E0075"]);
    assert!(
        report.diagnostics[0]
            .message
            .contains("is not covered by the file you run"),
        "{}",
        report.diagnostics[0].message
    );
    let fix = report.diagnostics[0].suggested_fix.as_deref().unwrap();
    assert!(fix.contains("`@allow(env)`"), "{fix}");
    assert!(!fix.contains("directory"), "{fix}");
    // Covered by the same name, or by a bare declaration.
    for cover in ["@allow(env: \"SARFAR_V067_LIB\")", "@allow(env)"] {
        let source = format!("import \"lib.sfr\"\n{cover}\n\nmain {{\n    echo(lib_value())\n}}\n");
        let report = check(&source);
        assert!(report.ok, "{cover}: {}", render_human(&report.diagnostics));
    }
    // A library's bare declaration leaves the names to the program.
    let report = check("import \"bare.sfr\"\n@allow(env: \"SARFAR_V067_LIB\")\n\nmain {\n    echo(any_value(\"SARFAR_V067_LIB\"))\n}\n");
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    // And the library reads only what the file you run declares.
    set("SARFAR_V067_LIB", "lib");
    let source = "import \"bare.sfr\"\n@allow(env: \"SARFAR_V067_LIB\")\n\nmain {\n    echo(any_value(\"SARFAR_V067_LIB\"))\n    echo(any_value(\"SARFAR_V067_ELSE\"))\n}\n";
    let report = run_source_with(&main, source, &with_env(EnvAccess::All));
    assert_eq!(report.stdout, "true\n");
    assert_eq!(ids(&report), ["SFR-E0094"]);
}

#[test]
fn a_refusal_stops_the_program_even_inside_a_function() {
    // The refusal is not a value a program could ignore and go on with.
    let source = format!("look() -> bool {{\n    return env(\"{UNSET}\").is_none()\n}}\n\nmain {{\n    echo(look())\n    echo(\"after\")\n}}\n");
    let report = run(&source, &RunOptions::default());
    assert_eq!(ids(&report), ["SFR-E0094"]);
    assert_eq!(report.stdout, "");
    assert_eq!(report.diagnostics[0].span.start.line, 2);
}

#[test]
fn navigation_steps_over_env_declarations_and_the_built_in() {
    use sarfarc::{definition_at, prepare_rename_at, references_at, rename_at};
    let source = "@allow(env)\n\nenv_or(name: string) -> string {\n    return env(name).unwrap_or(\"\")\n}\n\nmain {\n    echo(env_or(\"X\"))\n}\n";
    assert!(check_source("n.sfr", source).ok);
    // `env` in the declaration is not a name, and the built-in has no
    // declaration to go to or rename.
    assert!(definition_at("n.sfr", source, 1, 8).is_none());
    assert!(prepare_rename_at("n.sfr", source, 1, 8).is_err());
    assert!(definition_at("n.sfr", source, 4, 12).is_none());
    assert!(prepare_rename_at("n.sfr", source, 4, 12).is_err());
    // A function whose name starts with `env` is an ordinary function.
    let refs = references_at("n.sfr", source, 8, 10, true, &[]);
    let lines: Vec<u32> = refs.iter().map(|r| r.span.start.line).collect();
    assert_eq!(lines, [3, 8]);
    let edits = rename_at("n.sfr", source, 8, 10, "variable", &[]).unwrap();
    assert_eq!(edits.len(), 2);
    assert!(edits.iter().all(|e| e.span.start.line != 1), "{edits:?}");
}
