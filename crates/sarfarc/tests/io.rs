//! v0.18: input, output, program arguments, and file access behind explicit
//! permissions.

use std::fs;
use std::path::PathBuf;

use sarfarc::{render_human, run_source, run_source_with, Access, Input, RunOptions};

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "sarfar-io-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&path).unwrap();
    sarfarc::paths::canonicalize(&path).unwrap()
}

fn run_with(src: &str, options: &RunOptions) -> String {
    let report = run_source_with("test.sfr", src, options);
    assert!(
        report.ok,
        "expected success, got\n{}",
        render_human(&report.diagnostics)
    );
    report.stdout
}

fn lit(path: &std::path::Path) -> String {
    path.display().to_string().replace('\\', "\\\\")
}

#[test]
fn program_arguments_and_print() {
    let options = RunOptions {
        args: vec!["one".into(), "two words".into()],
        ..RunOptions::default()
    };
    let out = run_with(
        "main {\n    print(\"n=\")\n    print(len(args()))\n    echo(\"\")\n    echo(args())\n}\n",
        &options,
    );
    assert_eq!(out, "n=2\n[\"one\", \"two words\"]\n");
}

#[test]
fn reading_lines_until_the_end_of_input() {
    let options = RunOptions {
        stdin: Input::Text("first\r\nsecond\n\nlast".into()),
        ..RunOptions::default()
    };
    let out = run_with(
        "\
main {
    mut n := 0
    while true {
        match read_line() {
            Some(value) {
                n = n + 1
                echo(\"{n}: [{value}]\")
            }
            None {
                break
            }
        }
    }
}
",
        &options,
    );
    assert_eq!(out, "1: [first]\n2: [second]\n3: []\n4: [last]\n");
}

#[test]
fn files_are_denied_unless_allowed() {
    let dir = temp_dir("deny");
    fs::write(dir.join("in.txt"), "secret").unwrap();
    let src = format!(
        "main {{\n    echo(read_file(\"{}\"))\n    echo(write_file(\"{}\", \"x\"))\n}}\n",
        lit(&dir.join("in.txt")),
        lit(&dir.join("out.txt"))
    );
    let out = run_with(&src, &RunOptions::default());
    assert!(
        out.contains("Result.Err(error: \"permission denied"),
        "{out}"
    );
    assert!(out.contains("--allow-read"), "{out}");
    assert!(out.contains("--allow-write"), "{out}");
    assert!(!dir.join("out.txt").exists());
    // `run_source` is the same as running with no permissions.
    assert!(run_source("test.sfr", &src)
        .stdout
        .contains("permission denied"));
}

#[test]
fn reading_and_writing_inside_an_allowed_directory() {
    let dir = temp_dir("allow");
    fs::write(dir.join("in.txt"), "hello").unwrap();
    let options = RunOptions {
        read: Access::Under(vec![dir.clone()]),
        write: Access::Under(vec![dir.clone()]),
        ..RunOptions::default()
    };
    let src = format!(
        "main {{\n    text := read_file(\"{}\")?\n    echo(write_file(\"{}\", upper(text)))\n    echo(read_file(\"{}\"))\n    echo(read_file(\"{}\").is_err())\n}}\n",
        lit(&dir.join("in.txt")),
        lit(&dir.join("out.txt")),
        lit(&dir.join("out.txt")),
        lit(&dir.join("missing.txt")),
    );
    let out = run_with(&src, &options);
    assert_eq!(
        out,
        "Result.Ok(value: 5)\nResult.Ok(value: \"HELLO\")\ntrue\n"
    );
    assert_eq!(fs::read_to_string(dir.join("out.txt")).unwrap(), "HELLO");
}

#[test]
fn paths_cannot_escape_the_allowed_directory() {
    let outer = temp_dir("escape");
    let inner = outer.join("inner");
    fs::create_dir_all(&inner).unwrap();
    fs::write(outer.join("secret.txt"), "secret").unwrap();
    let options = RunOptions {
        read: Access::Under(vec![inner.clone()]),
        write: Access::Under(vec![inner.clone()]),
        ..RunOptions::default()
    };
    let dotdot = format!("{}/../secret.txt", lit(&inner));
    let mut src = format!(
        "main {{\n    echo(read_file(\"{dotdot}\"))\n    echo(write_file(\"{}/../new.txt\", \"x\"))\n",
        lit(&inner)
    );
    // Unix only: making a symbolic link on Windows needs administrator
    // rights or Developer Mode, and a link there is a file link or a
    // directory link, so `std` has no one call for it.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(outer.join("secret.txt"), inner.join("link.txt")).unwrap();
        src.push_str(&format!(
            "    echo(read_file(\"{}\"))\n",
            lit(&inner.join("link.txt"))
        ));
    }
    src.push_str("}\n");
    let out = run_with(&src, &options);
    assert!(!out.contains("secret\""), "{out}");
    assert_eq!(
        out.matches("permission denied").count(),
        out.lines().count(),
        "{out}"
    );
    assert!(!outer.join("new.txt").exists());
}

#[test]
fn everywhere_access() {
    let dir = temp_dir("all");
    fs::write(dir.join("a.txt"), "A").unwrap();
    let options = RunOptions {
        read: Access::Everywhere,
        ..RunOptions::default()
    };
    let out = run_with(
        &format!(
            "main {{\n    echo(read_file(\"{}\"))\n}}\n",
            lit(&dir.join("a.txt"))
        ),
        &options,
    );
    assert_eq!(out, "Result.Ok(value: \"A\")\n");
}

// Unix only: making a symbolic link on Windows needs administrator
// rights or Developer Mode, and a link there is a file link or a
// directory link, so `std` has no one call for it.
#[cfg(unix)]
#[test]
fn a_dangling_link_cannot_write_outside_the_allowed_directory() {
    // Found in security review: `exists()` is false for a dangling link, so
    // only its parent was checked, and the write followed the link out.
    let base = temp_dir("dangle");
    let allowed = base.join("allow");
    let outside = base.join("outside");
    fs::create_dir_all(&allowed).unwrap();
    fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(outside.join("pwned.txt"), allowed.join("dangle")).unwrap();
    let options = RunOptions {
        write: Access::Under(vec![allowed.clone()]),
        read: Access::Under(vec![allowed.clone()]),
        ..RunOptions::default()
    };
    let out = run_with(
        &format!(
            "main {{\n    echo(write_file(\"{}\", \"x\").is_err())\n    echo(read_file(\"{}\").is_err())\n}}\n",
            lit(&allowed.join("dangle")),
            lit(&allowed)
        ),
        &options,
    );
    assert_eq!(out, "true\ntrue\n");
    assert!(!outside.join("pwned.txt").exists());
}

#[test]
fn relative_paths_start_from_files_dir_when_it_is_set() {
    // v0.54: `sarfar mcp` sets `files_dir` to the call's `root`. Only where a
    // relative path starts changes; the grant is checked on the resolved
    // path, so `..` still cannot leave a granted directory.
    let dir = temp_dir("files-dir");
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(dir.join("data/in.txt"), "inside").unwrap();
    fs::write(dir.join("secret.txt"), "secret").unwrap();
    let src = "main {\n    echo(read_file(\"data/in.txt\"))\n    echo(read_file(\"data/../secret.txt\").is_ok())\n    echo(write_file(\"data/out.txt\", \"hi\"))\n}\n";
    let options = RunOptions {
        read: Access::Under(vec![dir.join("data")]),
        write: Access::Under(vec![dir.join("data")]),
        files_dir: Some(dir.clone()),
        ..RunOptions::default()
    };
    assert_eq!(
        run_with(src, &options),
        "Result.Ok(value: \"inside\")\nfalse\nResult.Ok(value: 2)\n"
    );
    assert_eq!(fs::read_to_string(dir.join("data/out.txt")).unwrap(), "hi");
    // An absolute path is used as it is.
    let absolute = format!(
        "main {{\n    echo(read_file(\"{}\"))\n}}\n",
        lit(&dir.join("data/in.txt"))
    );
    let elsewhere = RunOptions {
        files_dir: Some(dir.join("data")),
        ..options
    };
    assert_eq!(
        run_with(&absolute, &elsewhere),
        "Result.Ok(value: \"inside\")\n"
    );
    let _ = fs::remove_dir_all(dir);
}
