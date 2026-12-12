//! v0.59: packages from the command line. `sarfar run`, `check`, and
//! `test` without a file work on the package around the current directory,
//! `sarfar lock` writes its lockfile, and `sarfar new` makes one.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn sarfar() -> Command {
    Command::new(env!("CARGO_BIN_EXE_sarfar"))
}

fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "sarfar-pkgcli-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&path).unwrap();
    sarfarc::paths::canonicalize(&path).unwrap()
}

fn write(dir: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// `sarfar <args>` with `dir` as the current directory.
fn run_in(dir: &Path, args: &[&str]) -> Output {
    sarfar().current_dir(dir).args(args).output().unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|err| panic!("{err}: {}{}", stdout(output), stderr(output)))
}

fn manifest(name: &str, deps: &[(&str, &str)]) -> String {
    let mut text = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n");
    if !deps.is_empty() {
        text.push_str("\n[dependencies]\n");
        for (dep, path) in deps {
            text.push_str(&format!("{dep} = {{ path = \"{path}\" }}\n"));
        }
    }
    text
}

const SHAPES: &str = "pub struct Disk {\n    r: int\n}\n\npub area(d: &Disk) -> int {\n    return 3 * d.r * d.r\n}\n";

/// `app` and `geo` side by side in a new directory; `app` depends on `geo`.
fn app_and_geo(label: &str) -> PathBuf {
    let dir = temp_dir(label);
    write(
        &dir,
        &[
            ("geo/sarfar.toml", &manifest("geo", &[])),
            ("geo/shapes.sfr", SHAPES),
            ("app/sarfar.toml", &manifest("app", &[("geo", "../geo")])),
            (
                "app/main.sfr",
                "import \"geo:shapes.sfr\" as shapes\n\nmain {\n    d := shapes.Disk(r: 2)\n    echo(shapes.area(&d))\n}\n",
            ),
        ],
    );
    dir
}

#[test]
fn the_packages_example_runs_checks_and_its_lock_is_current() {
    // A copy, so nothing is written into the repository.
    let dir = temp_dir("example");
    copy_dir(&workspace().join("examples/packages"), &dir);
    let app = dir.join("app");
    let ran = run_in(&app, &["run"]);
    assert!(ran.status.success(), "{}", stderr(&ran));
    assert_eq!(stdout(&ran), "kitchen: 12 m2\nhall: 4 m2\ntotal: 16 m2\n");
    // The committed lock matches `geo` as it is: no note.
    assert_eq!(stderr(&ran), "");
    let locked = run_in(&app, &["lock"]);
    assert_eq!(
        stdout(&locked),
        "`sarfar.lock` is up to date: 1 dependency\n"
    );
    assert_eq!(
        fs::read_to_string(app.join("sarfar.lock")).unwrap(),
        fs::read_to_string(workspace().join("examples/packages/app/sarfar.lock")).unwrap()
    );
    // `rooms.sfr` has no `main`: a library of the package, not SFR-E0013.
    let checked = run_in(&app, &["check"]);
    assert!(checked.status.success(), "{}", stderr(&checked));
    assert_eq!(stdout(&checked), "");
    assert_eq!(stderr(&checked), "");
    // Named on its own, it is checked as the program, as before.
    let alone = run_in(&app, &["check", "rooms.sfr"]);
    assert_eq!(alone.status.code(), Some(1));
    assert!(stderr(&alone).contains("SFR-E0013"), "{}", stderr(&alone));
    // The package is found from a directory inside it.
    fs::create_dir_all(app.join("notes")).unwrap();
    let below = run_in(&app.join("notes"), &["run"]);
    assert!(below.status.success(), "{}", stderr(&below));
    assert_eq!(stdout(&below), stdout(&ran));
    // The example files are canonical.
    for file in [
        "app/main.sfr",
        "app/rooms.sfr",
        "geo/shapes.sfr",
        "geo/units.sfr",
    ] {
        let fmt = sarfar()
            .args(["fmt", "--check"])
            .arg(workspace().join("examples/packages").join(file))
            .output()
            .unwrap();
        assert!(fmt.status.success(), "{file}: {}", stderr(&fmt));
    }
    // `geo` is a library package: `sarfar run` there says what is missing.
    let geo = run_in(&dir.join("geo"), &["run"]);
    assert_eq!(geo.status.code(), Some(3));
    let message = stderr(&geo);
    assert!(message.contains("SFR-E0024"), "{message}");
    assert!(message.contains("main.sfr"), "{message}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn the_unknown_dependency_example_is_sfr_e0084() {
    let output = sarfar()
        .args(["check", "--output", "json"])
        .arg(workspace().join("examples/errors/unknown-dependency/main.sfr"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report = json(&output);
    let diagnostics = report["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 1, "{report}");
    let d = &diagnostics[0];
    assert_eq!(d["id"], "SFR-E0084");
    assert_eq!(d["category"], "package");
    assert_eq!(
        d["span"]["start"],
        serde_json::json!({"line": 3, "column": 1})
    );
    let fix = d["suggested_fix"].as_str().unwrap();
    assert!(fix.contains("declares `geo`"), "{fix}");
    assert!(fix.contains("geom = { path = \"../geom\" }"), "{fix}");
    // A file named alone writes no lock.
    assert!(!workspace()
        .join("examples/errors/unknown-dependency/sarfar.lock")
        .exists());
}

#[test]
fn without_a_file_outside_a_package_commands_are_the_usage_error_they_were() {
    let dir = temp_dir("outside");
    for args in [
        &["run"][..],
        &["check"],
        &["test"],
        &["check", "--output", "json"],
    ] {
        let output = run_in(&dir, args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        let message = stderr(&output);
        assert!(message.contains("error: missing source"), "{message}");
        assert!(message.contains("sarfar.toml"), "{message}");
    }
    let lock = run_in(&dir, &["lock"]);
    assert_eq!(lock.status.code(), Some(2));
    assert!(
        stderr(&lock).contains("works inside a package"),
        "{}",
        stderr(&lock)
    );
    let extra = run_in(&dir, &["lock", "now"]);
    assert_eq!(extra.status.code(), Some(2));
    assert!(
        fs::read_dir(&dir).unwrap().next().is_none(),
        "nothing written"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn the_lock_is_written_when_missing_and_a_change_is_a_note_until_sarfar_lock() {
    let dir = app_and_geo("lock");
    let app = dir.join("app");
    let lock = app.join("sarfar.lock");
    // Missing: `check` writes it and says so.
    let checked = run_in(&app, &["check"]);
    assert!(checked.status.success(), "{}", stderr(&checked));
    assert_eq!(
        stderr(&checked),
        "note: wrote `sarfar.lock`, locking 1 dependency\n"
    );
    let hash = sarfarc::package::package_hash(&dir.join("geo"));
    let text = fs::read_to_string(&lock).unwrap();
    assert!(
        text.ends_with(&format!(
            "version = 1\n\n[packages]\ngeo = {{ version = \"0.1.0\", path = \"../geo\", hash = \"{hash}\" }}\n"
        )),
        "{text}"
    );
    // Current: nothing to say, in either output.
    let ran = run_in(&app, &["run", "--output", "json"]);
    let report = json(&ran);
    assert_eq!(report["stdout"], "12\n");
    assert!(report.get("lock").is_none(), "{report}");

    // `geo` changes: a note, and the lock stays as it was.
    fs::write(dir.join("geo/shapes.sfr"), SHAPES.replace("3 *", "4 *")).unwrap();
    let ran = run_in(&app, &["run"]);
    assert!(ran.status.success());
    assert_eq!(stdout(&ran), "16\n");
    assert_eq!(
        stderr(&ran),
        "note: a dependency changed since `sarfar.lock` was written: `geo`: its files changed; run `sarfar lock` to accept the change, which writes it again\n"
    );
    assert_eq!(fs::read_to_string(&lock).unwrap(), text);
    let report = json(&run_in(&app, &["check", "--output", "json"]));
    assert_eq!(report["ok"], true);
    assert_eq!(report["lock"]["status"], "stale", "{report}");
    assert_eq!(report["lock"]["file"], "sarfar.lock");
    assert!(report["lock"]["message"]
        .as_str()
        .unwrap()
        .contains("`geo`: its files changed"));
    let tests = json(&run_in(&app, &["test", "--output", "json"]));
    assert_eq!(tests["lock"]["status"], "stale", "{tests}");
    // Run with a file named, a command does not look at the lock.
    let named = run_in(&app, &["run", "main.sfr"]);
    assert_eq!(stderr(&named), "");

    // `sarfar lock` accepts the change.
    let locked = run_in(&app, &["lock"]);
    assert!(locked.status.success());
    assert_eq!(
        stdout(&locked),
        "updated `sarfar.lock`: 1 dependency\n  `geo`: its files changed\n"
    );
    let ran = run_in(&app, &["run"]);
    assert_eq!(stderr(&ran), "");
    // From a directory below, the lock is named from there.
    fs::create_dir_all(app.join("sub")).unwrap();
    fs::remove_file(&lock).unwrap();
    let below = run_in(&app.join("sub"), &["run", "--output", "json"]);
    let report = json(&below);
    assert_eq!(report["lock"]["status"], "written", "{report}");
    assert_eq!(
        report["lock"]["file"],
        Path::new("..").join("sarfar.lock").display().to_string()
    );
    assert!(lock.is_file());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_file_named_inside_a_package_writes_no_lock() {
    let dir = app_and_geo("named");
    let app = dir.join("app");
    for args in [
        &["run", "main.sfr"][..],
        &["check", "main.sfr"],
        &["test", "main.sfr"],
    ] {
        let output = run_in(&app, args);
        assert!(output.status.success(), "{args:?}: {}", stderr(&output));
        assert_eq!(stderr(&output), "", "{args:?}");
    }
    assert!(!app.join("sarfar.lock").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn sarfar_test_in_a_package_runs_its_test_files_but_not_a_package_inside_it() {
    let dir = temp_dir("tests");
    write(
        &dir,
        &[
            ("sarfar.toml", &manifest("app", &[])),
            (
                "lib.sfr",
                "pub double(n: int) -> int {\n    return n * 2\n}\n",
            ),
            (
                "a_test.sfr",
                "import \"lib.sfr\"\n\ntest \"doubles\" {\n    assert_eq(double(2), 4)\n}\n",
            ),
            (
                "checks/b_test.sfr",
                "import \"../lib.sfr\"\n\ntest \"zero\" {\n    assert_eq(double(0), 0)\n}\n",
            ),
            ("vendor/geo/sarfar.toml", &manifest("geo", &[])),
            (
                "vendor/geo/t.sfr",
                "test \"not this one\" {\n    assert(false)\n}\n",
            ),
        ],
    );
    let a = "a_test.sfr".to_string();
    let b = Path::new("checks").join("b_test.sfr").display().to_string();
    let output = run_in(&dir, &["test"]);
    assert!(output.status.success(), "{}", stdout(&output));
    assert_eq!(
        stdout(&output),
        format!("running 2 tests in 2 files\n\n{a}\ntest doubles ... ok\n\n{b}\ntest zero ... ok\n\ntest result: ok. 2 passed; 0 failed; 0 filtered out\n")
    );
    // No dependency, nothing to lock (v0.63): no file, and no note.
    assert_eq!(stderr(&output), "");
    assert!(!dir.join("sarfar.lock").exists());
    let listed = run_in(&dir, &["test", "--list"]);
    assert_eq!(stdout(&listed), format!("{a}: doubles\n{b}: zero\n"));
    // From below, the paths start from there.
    let below = run_in(&dir.join("checks"), &["test", "--list"]);
    let up = |file: &str| Path::new("..").join(file).display().to_string();
    assert_eq!(
        stdout(&below),
        format!("{}: doubles\n{}: zero\n", up("a_test.sfr"), up(&b))
    );
    // A directory named on the command line is walked as before, the
    // package inside it included.
    let named = run_in(&dir, &["test", "."]);
    assert_eq!(named.status.code(), Some(1));
    assert!(
        stdout(&named).contains("not this one"),
        "{}",
        stdout(&named)
    );
    // `sarfar check` checks every file, `lib.sfr` as a library.
    let checked = run_in(&dir, &["check"]);
    assert!(checked.status.success(), "{}", stderr(&checked));
    // A broken file is reported once, by its path from here, even when
    // other files import it.
    write(
        &dir,
        &[(
            "lib.sfr",
            "pub double(n: int) -> int {\n    return \"x\"\n}\n",
        )],
    );
    let report = json(&run_in(&dir, &["check", "--output", "json"]));
    let diagnostics = report["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 1, "{report}");
    assert_eq!(diagnostics[0]["id"], "SFR-E0008");
    assert!(
        diagnostics[0]["file"]
            .as_str()
            .unwrap()
            .ends_with("lib.sfr"),
        "{report}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn manifest_errors_are_sfr_e0083_and_dependency_errors_sfr_e0084_from_the_cli() {
    let dir = temp_dir("manifest");
    write(
        &dir,
        &[
            (
                "sarfar.toml",
                "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
            ),
            ("main.sfr", "main {\n    echo(1)\n}\n"),
        ],
    );
    for args in [&["check"][..], &["run"], &["test"], &["check", "main.sfr"]] {
        let mut args = args.to_vec();
        args.extend(["--output", "json"]);
        let output = run_in(&dir, &args);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        let report = json(&output);
        let d = &report["diagnostics"][0];
        assert_eq!(d["id"], "SFR-E0083", "{report}");
        assert_eq!(d["file"], "sarfar.toml", "{report}");
        assert_eq!(d["span"]["start"]["line"], 4);
        assert_eq!(d["snippet"], "edition = \"2021\"");
    }
    let lock = run_in(&dir, &["lock"]);
    assert_eq!(lock.status.code(), Some(1));
    assert!(
        stderr(&lock).contains("error[SFR-E0083]"),
        "{}",
        stderr(&lock)
    );
    assert!(!dir.join("sarfar.lock").exists());
    // A dependency that is not there.
    write(
        &dir,
        &[("sarfar.toml", &manifest("app", &[("geo", "../geo")]))],
    );
    let output = run_in(&dir, &["run"]);
    assert_eq!(output.status.code(), Some(1));
    let message = stderr(&output);
    assert!(message.contains("error[SFR-E0084]"), "{message}");
    assert!(message.contains("--> sarfar.toml:6:16"), "{message}");
    assert!(message.contains("`../geo`, does not exist"), "{message}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_read_outside_a_list_grant_names_the_grant_not_a_missing_flag() {
    // v0.59 fix: with `--allow-read=DIR`, a path outside DIR was refused
    // as if no grant had been given.
    let dir = temp_dir("grant");
    write(&dir, &[("data/in.txt", "in"), ("other/x.txt", "x")]);
    let data = dir.join("data");
    let source = format!(
        "main {{\n    echo(read_file(\"{}\"))\n}}\n",
        dir.join("other")
            .join("x.txt")
            .display()
            .to_string()
            .replace('\\', "\\\\")
    );
    fs::write(dir.join("main.sfr"), source).unwrap();
    let output = sarfar()
        .arg("run")
        .arg(format!("--allow-read={}", data.display()))
        .arg(dir.join("main.sfr"))
        .output()
        .unwrap();
    let out = stdout(&output);
    assert!(
        out.contains(&format!(
            "is outside the directories granted with `--allow-read` (`{}`)",
            // `echo` of a `Result` shows its string escaped, so `\` is doubled.
            data.display().to_string().replace('\\', "\\\\")
        )),
        "{out}"
    );
    assert!(out.contains("`--allow-read=DIR`"), "{out}");
    assert!(!out.contains("needs `--allow-read`"), "{out}");
    // Without any grant, the message is the one it was.
    let output = sarfar()
        .arg("run")
        .arg(dir.join("main.sfr"))
        .output()
        .unwrap();
    assert!(
        stdout(&output).contains("needs `--allow-read`"),
        "{}",
        stdout(&output)
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn sarfar_new_makes_a_package_that_runs_without_a_file() {
    let dir = temp_dir("new");
    let created = run_in(&dir, &["new", "demo"]);
    assert!(created.status.success(), "{}", stderr(&created));
    let demo = dir.join("demo");
    let ran = run_in(&demo, &["run"]);
    assert!(ran.status.success(), "{}", stderr(&ran));
    assert_eq!(stdout(&ran), "Hello from demo\n");
    // No dependency, nothing to lock (v0.63).
    assert_eq!(stderr(&ran), "");
    assert!(!demo.join("sarfar.lock").exists());
    // The help names the new forms.
    let help = stdout(&sarfar().arg("--help").output().unwrap());
    assert!(help.contains("    lock "), "{help}");
    assert!(help.contains("run [<file>]"), "{help}");
    let _ = fs::remove_dir_all(dir);
}

// ------------------------------------------------- v0.63: when the lock is written

#[test]
fn a_missing_lock_is_written_only_when_the_command_succeeds_and_there_is_a_dependency() {
    let dir = app_and_geo("lock-when");
    let app = dir.join("app");
    let lock = app.join("sarfar.lock");
    let missing = |command: &str| {
        format!("note: `sarfar.lock` is missing, so the dependencies are not locked; it is written when {command}, or by `sarfar lock`\n")
    };
    // A check that fails writes nothing, and says the lock is missing.
    write(
        &app,
        &[(
            "broken.sfr",
            "import \"geo:shapes.sfr\" as shapes\n\nf() -> int {\n    return \"x\"\n}\n",
        )],
    );
    let checked = run_in(&app, &["check"]);
    assert_eq!(checked.status.code(), Some(1));
    let message = stderr(&checked);
    assert!(
        message.starts_with(&missing("the check passes")),
        "{message}"
    );
    assert!(message.contains("SFR-E0008"), "{message}");
    assert!(!lock.exists());
    let report = json(&run_in(&app, &["check", "--output", "json"]));
    assert_eq!(report["lock"]["status"], "missing", "{report}");
    assert!(!lock.exists());
    // So does a program that does not check or fails as it runs, and a
    // test run that fails or that has no test file to run.
    fs::write(
        app.join("main.sfr"),
        "import \"geo:shapes.sfr\" as shapes\n\nmain {\n    panic(\"no\")\n}\n",
    )
    .unwrap();
    let ran = run_in(&app, &["run"]);
    assert_ne!(ran.status.code(), Some(0));
    assert!(
        stderr(&ran).starts_with(&missing("the program runs without an error")),
        "{}",
        stderr(&ran)
    );
    let tested = run_in(&app, &["test"]);
    assert!(tested.status.success(), "{}", stdout(&tested));
    assert_eq!(stderr(&tested), missing("the tests pass"));
    write(
        &app,
        &[(
            "a_test.sfr",
            "import \"geo:shapes.sfr\" as shapes\n\ntest \"area\" {\n    d := shapes.Disk(r: 1)\n    assert_eq(shapes.area(&d), 4)\n}\n",
        )],
    );
    let tested = run_in(&app, &["test"]);
    assert_eq!(tested.status.code(), Some(1));
    assert_eq!(stderr(&tested), missing("the tests pass"));
    let listed = run_in(&app, &["test", "--list"]);
    assert!(listed.status.success());
    assert!(!lock.exists());
    // Passing tests write it, after they ran.
    fs::write(
        app.join("a_test.sfr"),
        "import \"geo:shapes.sfr\" as shapes\n\ntest \"area\" {\n    d := shapes.Disk(r: 1)\n    assert_eq(shapes.area(&d), 3)\n}\n",
    )
    .unwrap();
    let tested = run_in(&app, &["test"]);
    assert!(tested.status.success(), "{}", stdout(&tested));
    assert_eq!(
        stderr(&tested),
        "note: wrote `sarfar.lock`, locking 1 dependency\n"
    );
    assert!(lock.is_file());
    // A check that passes writes it.
    fs::remove_file(&lock).unwrap();
    fs::remove_file(app.join("broken.sfr")).unwrap();
    let checked = run_in(&app, &["check"]);
    assert!(checked.status.success(), "{}", stderr(&checked));
    assert_eq!(
        stderr(&checked),
        "note: wrote `sarfar.lock`, locking 1 dependency\n"
    );
    assert!(lock.is_file());
    // A run that succeeds writes it, after the program's output.
    fs::remove_file(&lock).unwrap();
    fs::write(
        app.join("main.sfr"),
        "import \"geo:shapes.sfr\" as shapes\n\nmain {\n    d := shapes.Disk(r: 1)\n    echo(shapes.area(&d))\n}\n",
    )
    .unwrap();
    let report = json(&run_in(&app, &["run", "--output", "json"]));
    assert_eq!(report["stdout"], "3\n");
    assert_eq!(report["lock"]["status"], "written", "{report}");
    assert!(lock.is_file());

    // A package with no dependency has nothing to lock: no file, no note.
    let geo = dir.join("geo");
    write(
        &geo,
        &[
            ("main.sfr", "main {\n    echo(1)\n}\n"),
            ("t_test.sfr", "test \"one\" {\n    assert(true)\n}\n"),
        ],
    );
    for args in [
        &["check"][..],
        &["run"],
        &["test"],
        &["check", "--output", "json"],
    ] {
        let output = run_in(&geo, args);
        assert!(output.status.success(), "{args:?}: {}", stderr(&output));
        assert_eq!(stderr(&output), "", "{args:?}");
        assert!(!stdout(&output).contains("\"lock\""), "{args:?}");
    }
    assert!(!geo.join("sarfar.lock").exists());
    // `sarfar lock` still writes one when asked.
    let locked = run_in(&geo, &["lock"]);
    assert!(locked.status.success());
    assert_eq!(stdout(&locked), "wrote `sarfar.lock`: 0 dependencies\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn the_example_packages_leave_no_lock_behind() {
    // The examples as they sit in the repository, copied with their
    // layout: `unknown-dependency` reaches `geo` by `../../packages/geo`.
    let dir = temp_dir("examples-lock");
    copy_dir(
        &workspace().join("examples").join("packages"),
        &dir.join("packages"),
    );
    copy_dir(
        &workspace()
            .join("examples")
            .join("errors")
            .join("unknown-dependency"),
        &dir.join("errors").join("unknown-dependency"),
    );
    let geo = dir.join("packages").join("geo");
    let broken = dir.join("errors").join("unknown-dependency");
    for (place, args) in [
        (&geo, &["check"][..]),
        (&geo, &["run"]),
        (&geo, &["test"]),
        (&broken, &["check"]),
        (&broken, &["run"]),
        (&broken, &["test"]),
    ] {
        let _ = run_in(place, args);
        assert!(
            !place.join("sarfar.lock").exists(),
            "{args:?} in {}",
            place.display()
        );
    }
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn sarfar_lock_rewrites_a_current_lock_whose_comments_are_older() {
    // Added at integration with v0.63, which changed when `check`, `run`,
    // and `test` write a missing lock and so the header that says so. A
    // lock of the same dependencies with an older header is still current
    // for `check`, and `sarfar lock` writes it in the form it writes now.
    let dir = app_and_geo("lock-header");
    let app = dir.join("app");
    let lock = app.join("sarfar.lock");
    let entries = sarfarc::package::lock_entries(
        &sarfarc::package::Graph::load(&app.join("sarfar.toml"), "sarfar.toml", None).unwrap(),
    );
    let now = sarfarc::package::render_lock(&entries);
    let old = now.replace(
        "# Written by `sarfar lock`, and by `sarfar check`, `run`, and `test` when it is missing and they succeed.\n",
        "# Written by `sarfar check`, `run`, and `test` when it is missing, and by `sarfar lock`.\n",
    );
    assert_ne!(old, now);
    fs::write(&lock, &old).unwrap();
    let checked = run_in(&app, &["check"]);
    assert!(checked.status.success(), "{}", stderr(&checked));
    assert_eq!(stderr(&checked), "");
    assert_eq!(fs::read_to_string(&lock).unwrap(), old);
    let locked = run_in(&app, &["lock"]);
    assert!(locked.status.success(), "{}", stderr(&locked));
    assert_eq!(
        stdout(&locked),
        "`sarfar.lock` is up to date: 1 dependency\n"
    );
    assert_eq!(fs::read_to_string(&lock).unwrap(), now);
    let _ = fs::remove_dir_all(dir);
}
