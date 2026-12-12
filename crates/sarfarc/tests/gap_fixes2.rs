//! v0.63: known gaps left after v0.59, fixed. `SFR-E0079` points at the
//! `dyn` type, not at the binding; a `dyn` of a trait that is not `pub`
//! is `SFR-E0077` alone, with no conversion error after it; the gutter of
//! human diagnostics has one width; and a check that `for x in &xs { x = 1 }`
//! is one clear error whose fix runs.

use std::fs;
use std::path::{Path, PathBuf};

use sarfarc::diagnostics::ErrorId;
use sarfarc::span::{Pos, Span};
use sarfarc::{check_source, render_human, run_source, Diagnostic, Report};

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-gaps63-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    // macOS keeps temporary directories behind a link.
    sarfarc::paths::canonicalize(&dir).unwrap()
}

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    path
}

fn ids(report: &Report) -> Vec<&str> {
    report.diagnostics.iter().map(|d| d.id.as_str()).collect()
}

/// The one diagnostic of `src`, which must be `id`.
fn only(src: &str, id: &str) -> Diagnostic {
    let report = check_source("test.sfr", src);
    assert_eq!(
        ids(&report),
        [id],
        "{src}\n{}",
        render_human(&report.diagnostics)
    );
    report.diagnostics[0].clone()
}

/// The 1-based column of the first `needle` on 1-based line `line`.
fn column_of(src: &str, line: u32, needle: &str) -> u32 {
    let text = src.lines().nth(line as usize - 1).unwrap();
    text[..text.find(needle).unwrap()].chars().count() as u32 + 1
}

// ------------------------------------------------- SFR-E0079 at the `dyn` type

const SAME: &str = "\
trait Same {
    id(self: &Self) -> int
    same(self: &Self, other: &Self) -> bool
}

struct A {
    n: int
}

impl Same for A {
    id(self: &A) -> int {
        return self.n
    }

    same(self: &A, other: &A) -> bool {
        return self.n == other.n
    }
}

LINE
";

#[test]
fn sfr_e0079_points_at_the_dyn_type_not_at_the_binding() {
    for (line, written) in [
        (
            "main {\n    xs: [dyn Same] := []\n    echo(len(xs))\n}",
            "dyn Same",
        ),
        (
            "main {\n    x: dyn Same := A(n: 1)\n    echo(x.id())\n}",
            "dyn Same",
        ),
        (
            "main {\n    x: [[dyn Same]] := []\n    echo(len(x))\n}",
            "dyn Same",
        ),
        // A parameter, and a field: the type inside them.
        (
            "show(xs: &[dyn Same]) -> int {\n    return 1\n}\n\nmain {\n    echo(1)\n}",
            "dyn Same",
        ),
        (
            "struct Box {\n    item: dyn Same\n}\n\nmain {\n    echo(1)\n}",
            "dyn Same",
        ),
    ] {
        let src = SAME.replace("LINE", line);
        let d = only(&src, "SFR-E0079");
        let row = src.lines().position(|l| l.contains(written)).unwrap() as u32 + 1;
        let start = column_of(&src, row, written);
        assert_eq!(
            d.span,
            Span::new(
                Pos::new(row, start),
                Pos::new(row, start + written.chars().count() as u32)
            ),
            "{line}"
        );
        // The caret is under `dyn Same`.
        let human = render_human(&[d]);
        let caret = format!("{}{}\n", " ".repeat(start as usize - 1), "^".repeat(8));
        assert!(human.contains(&caret), "{human}");
    }
}

// ------------------------------------------- SFR-E0077, then no SFR-E0008

#[test]
fn a_dyn_of_a_trait_that_is_not_pub_is_one_error_with_no_conversion_error_after_it() {
    let dir = temp_dir("hidden");
    write(
        &dir,
        "geo.sfr",
        "trait Hidden {\n    n(self: &Self) -> int\n}\n\npub trait Shown {\n    n(self: &Self) -> int\n}\n\n// The module itself uses its trait as `dyn`.\npub count(xs: &[dyn Hidden]) -> int {\n    return len(xs)\n}\n",
    );
    let main = "import \"geo.sfr\" as geo\n\nstruct Dot {\n    n: int\n}\n\nmain {\n    h: dyn geo.Hidden := Dot(n: 1)\n    echo(1)\n}\n";
    for (text, written) in [
        (main.to_string(), "Hidden"),
        (
            main.replace("h: dyn geo.Hidden", "h: [dyn geo.Hidden]")
                .replace("Dot(n: 1)", "[Dot(n: 1)]"),
            "Hidden",
        ),
    ] {
        let path = write(&dir, "main.sfr", &text);
        let report = check_source(path.to_str().unwrap(), &text);
        assert_eq!(
            ids(&report),
            ["SFR-E0077"],
            "{}",
            render_human(&report.diagnostics)
        );
        let d = &report.diagnostics[0];
        assert_eq!(d.span.start.line, 8);
        assert_eq!(d.span.start.column, column_of(&text, 8, written));
        assert!(
            !render_human(&report.diagnostics).contains("impl geo.Hidden for Dot"),
            "{}",
            render_human(&report.diagnostics)
        );
    }
    // A `pub` trait that `Dot` does not implement is still SFR-E0008, with
    // its fix: only the trait in error stops the conversion check.
    let text = main.replace("geo.Hidden", "geo.Shown");
    let path = write(&dir, "main.sfr", &text);
    let report = check_source(path.to_str().unwrap(), &text);
    assert_eq!(ids(&report), ["SFR-E0008"]);
    assert!(render_human(&report.diagnostics).contains("impl geo.Shown for Dot"));
    let _ = fs::remove_dir_all(dir);
}

// ------------------------------------------------- one gutter width

fn diagnostic_on(line: u32, source: &str) -> Diagnostic {
    let mut d = Diagnostic::new(
        "t.sfr",
        source,
        ErrorId::UndefinedName,
        Span::new(Pos::new(line, 5), Pos::new(line, 9)),
        "undefined name `nope`",
        Some("Bind it first.".into()),
    );
    d.expected_type = Some("int".into());
    d
}

#[test]
fn the_gutter_has_one_width_the_width_of_the_line_number() {
    let source: String = (1..=120).map(|_| "    nope\n").collect();
    for (line, gutter) in [(1, " "), (9, " "), (10, "  "), (99, "  "), (100, "   ")] {
        let human = render_human(&[diagnostic_on(line, &source)]);
        let expected = format!(
            "error[SFR-E0006]: undefined name `nope`\n  --> t.sfr:{line}:5\n{gutter} |\n{line} |     nope\n{gutter} |     ^^^^\n{gutter} |\n{gutter} = expected type: int\n{gutter} = suggested fix: Bind it first.\n{gutter} = docs: docs/diagnostics.md#sfr-e0006\n"
        );
        assert_eq!(human, expected, "line {line}");
    }
    // Without a snippet (a file that cannot be read), the width of the
    // line in the `-->` line.
    let human = render_human(&[sarfarc::io_diagnostic("gone.sfr", "no such file")]);
    assert!(
        human.ends_with("  --> gone.sfr:1:1\n  |\n  = suggested fix: Check that the path exists and is a readable UTF-8 text file ending in .sfr.\n  = docs: docs/diagnostics.md#sfr-e0024\n"),
        "{human}"
    );
}

// ------------------------------------------------- `for x in &xs { x = 1 }`

#[test]
fn assigning_to_a_shared_loop_borrow_is_one_error_whose_fix_runs() {
    let src =
        "main {\n    xs := [1, 2]\n    for x in &xs {\n        x = 1\n    }\n    echo(xs)\n}\n";
    let d = only(src, "SFR-E0033");
    assert_eq!(d.span.start, Pos::new(4, 9));
    let fix = d.suggested_fix.unwrap();
    assert!(fix.contains("`for x in &mut xs`"), "{fix}");
    assert!(fix.contains("declare `xs` with `mut`"), "{fix}");
    // Done as it says, it runs and changes the elements.
    let fixed = src
        .replace("xs := [1, 2]", "mut xs := [1, 2]")
        .replace("&xs", "&mut xs");
    let report = run_source("test.sfr", &fixed);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "[1, 1]\n");
}
