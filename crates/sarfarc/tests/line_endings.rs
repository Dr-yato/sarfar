//! v0.47: `\n`, `\r\n`, and a lone `\r` each end a line, in the lexer and
//! everywhere a position is computed from the text: diagnostics' lines,
//! columns, and snippets, the formatter, and navigation (definition,
//! completion, references, rename).

use sarfarc::lines::{lines, LineIndex};
use sarfarc::{
    check_source, completions_at, definition_at, format_source, prepare_rename_at, references_at,
    rename_at, render_human, type_at, Pos,
};

/// The four ways a file may end its lines: Unix, Windows, classic Mac OS,
/// and all three mixed in one file.
fn endings(lf: &str) -> Vec<(&'static str, String)> {
    let mut mixed = String::new();
    for (i, line) in lf.split_inclusive('\n').enumerate() {
        let body = line.strip_suffix('\n').unwrap_or(line);
        mixed.push_str(body);
        if line.ends_with('\n') {
            mixed.push_str(["\r", "\r\n", "\n"][i % 3]);
        }
    }
    vec![
        ("LF", lf.to_string()),
        ("CRLF", lf.replace('\n', "\r\n")),
        ("CR", lf.replace('\n', "\r")),
        ("mixed", mixed),
    ]
}

/// Line and column (1-based, in Unicode scalars) of the first `needle` in
/// `lf`, moved `offset` scalars into it. The same in every line ending.
fn pos_of(lf: &str, needle: &str, offset: u32) -> (u32, u32) {
    let index = lf.find(needle).unwrap_or_else(|| panic!("`{needle}`"));
    let before = &lf[..index];
    let line = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() as u32 + 1;
    (line, column + offset)
}

const BROKEN: &str = "main {\n    s := \"😀\"\n    echo(\"😀\" + 1)\n}\n";

#[test]
fn diagnostics_have_the_same_line_column_and_snippet_in_every_line_ending() {
    for (name, src) in endings(BROKEN) {
        let report = check_source("main.sfr", &src);
        assert_eq!(report.diagnostics.len(), 1, "{name}: {report:?}");
        let d = &report.diagnostics[0];
        assert_eq!(d.id, "SFR-E0008", "{name}");
        // `1` is the 16th scalar of line 3; the emoji is one scalar.
        assert_eq!(d.span.start, Pos::new(3, 16), "{name}");
        assert_eq!(d.snippet, "    echo(\"😀\" + 1)", "{name}");
        let human = render_human(&report.diagnostics);
        assert!(human.contains("--> main.sfr:3:16"), "{name}: {human}");
        assert!(
            human.contains("3 |     echo(\"😀\" + 1)\n"),
            "{name}: {human}"
        );
    }
}

#[test]
fn a_diagnostic_in_an_imported_file_with_lone_cr_lines_shows_its_own_line() {
    let dir = std::env::temp_dir().join(format!("sarfar-cr-import-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lib.sfr"),
        "// lib\rbad() -> int {\r    return \"😀\"\r}\r",
    )
    .unwrap();
    let main = dir.join("main.sfr");
    let src = "import \"lib.sfr\"\rmain {\r    echo(bad())\r}\r";
    let report = check_source(main.to_str().unwrap(), src);
    let d = &report.diagnostics[0];
    assert!(d.file.ends_with("lib.sfr"), "{d:?}");
    assert_eq!(d.span.start.line, 3, "{d:?}");
    assert_eq!(d.snippet, "    return \"😀\"", "{d:?}");
    let _ = std::fs::remove_dir_all(dir);
}

const PROGRAM: &str = "struct P {\n    v: int\n}\n\nmain {\n    x := P(v: 1)\n    t := (\"😀\", x.v)\n    echo(t.1)\n}\n";

#[test]
fn definition_hover_and_completion_work_in_every_line_ending() {
    for (name, src) in endings(PROGRAM) {
        // `v` of `x.v`, after the emoji.
        let (line, column) = pos_of(PROGRAM, "x.v", 2);
        let found = definition_at("main.sfr", &src, line, column)
            .unwrap_or_else(|| panic!("{name}: no definition"));
        assert_eq!(found.span.start, Pos::new(2, 5), "{name}");
        let (line, column) = pos_of(PROGRAM, "t.1", 0);
        let (_, ty) = type_at("main.sfr", &src, line, column).expect(name);
        assert_eq!(ty, "(string, int)", "{name}");
        // Just after the dot of `x.v`: the members of `P`.
        let (line, column) = pos_of(PROGRAM, "x.v", 2);
        let labels: Vec<String> = completions_at("main.sfr", &src, line, column)
            .into_iter()
            .map(|c| c.label)
            .collect();
        assert_eq!(labels, ["v"], "{name}");
    }
}

#[test]
fn completion_after_a_bare_dot_works_with_lone_cr_lines() {
    // `x.` alone does not parse: completion inserts a name after the dot,
    // on the right line.
    let lf = "struct P {\n    v: int\n}\n\nmain {\n    x := P(v: 1)\n    echo(\"😀\" + x.)\n}\n";
    for (name, src) in endings(lf) {
        let (line, column) = pos_of(lf, "x.)", 2);
        let labels: Vec<String> = completions_at("main.sfr", &src, line, column)
            .into_iter()
            .map(|c| c.label)
            .collect();
        assert_eq!(labels, ["v"], "{name}");
    }
}

#[test]
fn references_and_rename_work_in_every_line_ending() {
    for (name, src) in endings(PROGRAM) {
        let (line, column) = pos_of(PROGRAM, "x.v", 2);
        let mut found: Vec<Pos> = references_at("main.sfr", &src, line, column, true, &[])
            .into_iter()
            .map(|loc| loc.span.start)
            .collect();
        found.sort_by_key(|p| (p.line, p.column));
        let want: Vec<Pos> = ["v: int", "v: 1", "x.v"]
            .iter()
            .map(|needle| {
                let (l, c) = pos_of(PROGRAM, needle, if *needle == "x.v" { 2 } else { 0 });
                Pos::new(l, c)
            })
            .collect();
        assert_eq!(found, want, "{name}");
        let (span, word) = prepare_rename_at("main.sfr", &src, line, column).expect(name);
        assert_eq!(
            (span.start, word.as_str()),
            (Pos::new(7, 18), "v"),
            "{name}"
        );
        let edits = rename_at("main.sfr", &src, line, column, "value", &[])
            .unwrap_or_else(|why| panic!("{name}: {why}"));
        let mut starts: Vec<Pos> = edits.iter().map(|e| e.span.start).collect();
        starts.sort_by_key(|p| (p.line, p.column));
        assert_eq!(starts, want, "{name}");
    }
}

#[test]
fn a_rename_that_changes_meaning_is_refused_in_lone_cr_files_too() {
    // Renaming the parameter `a` to `b` would make `b()` in `f` mean the
    // parameter: refused, which needs the rename made in memory on the
    // right lines.
    let lf = "f(a: int) -> int {\n    return a + b()\n}\n\nb() -> int {\n    return 1\n}\n\nmain {\n    echo(f(2))\n}\n";
    let src = lf.replace('\n', "\r");
    let (line, column) = pos_of(lf, "a + b", 0);
    let why = rename_at("main.sfr", &src, line, column, "b", &[]).unwrap_err();
    assert!(why.contains("line 2"), "{why}");
    let edits = rename_at("main.sfr", &src, line, column, "first", &[]).unwrap();
    assert_eq!(edits.len(), 2);
}

#[test]
fn the_formatter_keeps_blank_lines_and_comments_in_lone_cr_files() {
    let lf = "// top\nf() -> int {\n    return 1\n}\n\n\n// main\nmain {\n    echo(f())  // trailing\n}\n";
    let want = format_source("main.sfr", lf).unwrap();
    assert!(want.contains("}\n\n// main\nmain {\n"), "{want}");
    assert!(want.contains("// trailing"), "{want}");
    for (name, src) in endings(lf) {
        assert_eq!(format_source("main.sfr", &src).unwrap(), want, "{name}");
    }
}

#[test]
fn the_line_index_counts_every_kind_of_line_break() {
    let text = "a\rb\r\nc\nd😀e";
    let index = LineIndex::new(text);
    assert_eq!(index.len(), 4);
    assert_eq!(
        (1..=4).map(|n| index.line(n).unwrap()).collect::<Vec<_>>(),
        ["a", "b", "c", "d😀e"]
    );
    assert_eq!(index.line(0), None);
    assert_eq!(index.line(5), None);
    // A final line break starts one more, empty, line.
    let index = LineIndex::new("a\r");
    assert_eq!((index.len(), index.line(2)), (2, Some("")));
    // `\r\r` is two breaks; `\r\n` is one.
    assert_eq!(LineIndex::new("a\r\rb").len(), 3);
    assert_eq!(LineIndex::new("a\r\nb").len(), 2);
    // Byte offsets of 1-based scalar columns, clamped to the end of the line.
    let index = LineIndex::new(text);
    assert_eq!(index.offset(Pos::new(4, 2)), Some(text.find('😀').unwrap()));
    assert_eq!(index.offset(Pos::new(4, 3)), Some(text.len() - 1));
    assert_eq!(index.offset(Pos::new(4, 4)), Some(text.len()));
    assert_eq!(index.offset(Pos::new(1, 9)), Some(1));
    assert_eq!(index.offset(Pos::new(5, 1)), None);
    // UTF-16 positions, 0-based, both ways.
    assert_eq!(index.to_utf16(Pos::new(4, 3)), (3, 3));
    assert_eq!(index.from_utf16(3, 3), Pos::new(4, 3));
    assert_eq!(index.from_utf16(1, 0), Pos::new(2, 1));
    // `lines` is `str::lines` with lone `\r` as a break too.
    assert_eq!(lines("a\rb\r\nc\n").collect::<Vec<_>>(), ["a", "b", "c"]);
    assert_eq!(lines("a\r\r").collect::<Vec<_>>(), ["a", ""]);
    assert_eq!(lines("").count(), 0);
}
