//! A text over several lines, `"""` (v0.92), and an expression that goes on
//! in the next line after an operator.

use sarfarc::{check_source_with, format_source, run_source, RunOptions};

fn printed(source: &str) -> String {
    let report = run_source("t.sfr", source);
    assert!(
        report.ok,
        "{source}\n{}",
        sarfarc::render_human(&report.diagnostics)
    );
    report.stdout
}

/// What the text written as `text` in the middle of a call is, as SARFAR
/// shows it, before and after the formatter had it, twice.
fn value(text: &str) -> String {
    let source =
        format!("same(a: string, b: int) -> [string] {{\n    return [a]\n}}\n\nmain {{\n    x := \"in\"\n    echo(same({text}, 1))\n}}\n");
    let first = printed(&source);
    let formatted = format_source("t.sfr", &source).unwrap();
    assert_eq!(printed(&formatted), first, "{formatted}");
    assert_eq!(
        format_source("t.sfr", &formatted).unwrap(),
        formatted,
        "formatted twice"
    );
    assert!(
        !formatted.lines().any(|l| l.trim().is_empty() && l != ""),
        "spaces on an empty line:\n{formatted}"
    );
    first
        .trim_end()
        .strip_prefix('[')
        .and_then(|t| t.strip_suffix(']'))
        .unwrap()
        .to_string()
}

#[test]
fn the_shared_indentation_is_not_part_of_the_text() {
    for (text, is) in [
        // The closing quotes alone on their line, and after the last one.
        ("\"\"\"\n    a\n    b\n    \"\"\"", r#""a\nb""#),
        ("\"\"\"\n    a\n    b\"\"\"", r#""a\nb""#),
        // What is indented more keeps the difference; the closing quotes
        // count when they stand alone.
        (
            "\"\"\"\n      a\n    b\n     c\n    \"\"\"",
            r#""  a\nb\n c""#,
        ),
        ("\"\"\"\n    a\n    b\n  \"\"\"", r#""  a\n  b""#),
        ("\"\"\"\n  a\n    b\n      \"\"\"", r#""a\n  b""#),
        // Empty lines, with and without spaces, and one at each end.
        (
            "\"\"\"\n\n    a\n  \n\n    b\n\n    \"\"\"",
            r#""\na\n\n\nb\n""#,
        ),
        ("\"\"\"\n\"\"\"", r#""""#),
        ("\"\"\"\n    \"\"\"", r#""""#),
        ("\"\"\"  \n  a\n  \"\"\"", r#""a""#),
        // Quotes, escapes, and what is not a comment.
        (
            "\"\"\"\n  \"a\" \"\"b\"\" // c \\\"\\\"\\\" d\n  \"\"\"",
            r#""\"a\" \"\"b\"\" // c \"\"\" d""#,
        ),
        (
            "\"\"\"\n  a\\n   \\n\\tb \\\\ \\{x\\}\n  \"\"\"",
            r#""a\n   \n\tb \\ {x}""#,
        ),
        // Values, also at the start of a line, and a text in a value.
        (
            "\"\"\"\n    {x} and\n      {x}{x}\n    \"\"\"",
            r#""in and\n  inin""#,
        ),
        (
            "\"\"\"\n    <{join([\"\"\"\n  p\n   q\n  \"\"\", x], \"-\")}>\n    \"\"\"",
            r#""<p\n q-in>""#,
        ),
        // Spaces at the end of a line are part of it.
        ("\"\"\"\n  a  \n  b\n  \"\"\"", r#""a  \nb""#),
        // The line breaks of Windows are line breaks.
        ("\"\"\"\r\n    a\r\n      b\r\n    \"\"\"", r#""a\n  b""#),
    ] {
        assert_eq!(value(text), is, "{text}");
    }
}

#[test]
fn it_is_a_text_like_any_other() {
    let source = r#"const HELP := """
    usage: x
      -v
    """

struct Page {
    text: string := """
        empty
        """
}

shown(p: &Page) -> string {
    return p.text
}

main {
    echo(HELP)
    p := Page()
    echo(shown(&p))
    f := fn(a: string) {
        b := """
            closure

            {a}
            """
        b + "!"
    }
    echo(f("x"))
    y := if len(HELP) > 3 {
        """
        long
        """
    } else {
        "short"
    }
    match y {
        """
        long
        """ { echo("matched") }
        else { echo("no") }
    }
}
"#;
    let shown = "usage: x\n  -v\nempty\nclosure\n\nx!\nmatched\n";
    assert_eq!(printed(source), shown);
    let formatted = format_source("t.sfr", source).unwrap();
    assert_eq!(printed(&formatted), shown);
    assert_eq!(format_source("t.sfr", &formatted).unwrap(), formatted);
}

/// Texts of random characters come through the lexer as an independent
/// reading of the rule says, and through the formatter as they were.
#[test]
fn random_texts_are_read_by_the_rule_and_kept_by_the_formatter() {
    let mut seed = 92u64;
    let mut random = |n: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n
    };
    for _ in 0..400 {
        let pieces = [
            " ", " ", " ", "  ", "a", "é", "\"", "\n", "\n", "\\\\", "\\\"", "\\{", "\\n",
        ];
        let body: String = (0..random(24))
            .map(|_| pieces[random(pieces.len())])
            .collect();
        if body.contains("\"\"\"") || body.ends_with('"') {
            continue;
        }
        // The rule once more, over lines of characters.
        let lines: Vec<&str> = body.split('\n').collect();
        let last = lines.len() - 1;
        let lead = |line: &str| line.len() - line.trim_start_matches(' ').len();
        let blank = |line: &str| line.trim_matches(' ').is_empty();
        let shared = lines
            .iter()
            .enumerate()
            .filter(|(at, line)| *at == last || !blank(line))
            .map(|(_, line)| lead(line))
            .min()
            .unwrap();
        let kept = if blank(lines[last]) { last } else { last + 1 };
        let written = lines[..kept]
            .iter()
            .map(|line| if blank(line) { "" } else { &line[shared..] })
            .collect::<Vec<_>>()
            .join("\n");
        // Its characters, and then as SARFAR shows a text.
        let mut chars = written.chars();
        let mut expected = String::new();
        while let Some(ch) = chars.next() {
            let ch = match ch {
                '\\' => match chars.next().unwrap() {
                    'n' => '\n',
                    other => other,
                },
                ch => ch,
            };
            match ch {
                '\n' => expected.push_str("\\n"),
                '"' | '\\' => expected.extend(['\\', ch]),
                ch => expected.push(ch),
            }
        }
        assert_eq!(
            value(&format!("\"\"\"\n{body}\"\"\"")),
            format!("\"{expected}\""),
            "{body:?}"
        );
    }
}

#[test]
fn what_is_no_such_text_says_so_once() {
    let ids = |source: &str| -> Vec<(String, u32)> {
        check_source_with("t.sfr", source, &RunOptions::default())
            .diagnostics
            .iter()
            .map(|d| (d.id.clone(), d.span.start.line))
            .collect()
    };
    let one = |id: &str, line: u32| vec![(id.to_string(), line)];
    // The text begins on the line of the quotes.
    assert_eq!(
        ids("main {\n    x := \"\"\"a\n    b\n    \"\"\"\n    echo(x)\n}\n"),
        one("SFR-E0138", 2)
    );
    assert_eq!(
        ids("main {\n    echo(\"\"\"a\"\"\")\n}\n"),
        one("SFR-E0138", 2)
    );
    // No end.
    assert_eq!(
        ids("main {\n    x := \"\"\"\n    a\n}\n"),
        one("SFR-E0002", 2)
    );
    // A place in it is the place in the file.
    assert_eq!(
        ids("main {\n    echo(\"\"\"\n        a\n        {nope}\n        \"\"\")\n}\n"),
        one("SFR-E0006", 4)
    );
    // It names no file, test, or directory.
    for source in [
        "import \"\"\"\n    a.sfr\n    \"\"\"\nmain {\n}\n",
        "@allow(read: \"\"\"\n    a\n    \"\"\")\nmain {\n}\n",
    ] {
        assert!(!ids(source).is_empty(), "{source}");
    }
}

#[test]
fn an_expression_goes_on_after_an_operator() {
    let source = "ok(a: int) -> bool\n    requires a > 0 &&\n        a < 10\n{\n    return a == 1 ||\n        // or\n\n        a >= 5 && a !=\n        7\n}\n\nmain {\n    x := 1 +\n        2 *\n        3 -\n        4\n    echo(x)\n    echo(ok(7))\n    if x > 1 &&\n        x < 9 {\n        echo(\"yes\")\n    }\n}\n";
    assert_eq!(printed(source), "3\nfalse\nyes\n");
    let formatted = format_source("t.sfr", source).unwrap();
    assert!(
        formatted.contains("    x := 1 + 2 * 3 - 4\n"),
        "{formatted}"
    );
    assert_eq!(printed(&formatted), "3\nfalse\nyes\n");
    // Before one it does not, and the fix says where to put it.
    let report = check_source_with(
        "t.sfr",
        "main {\n    x := 1\n        + 2\n    echo(x)\n}\n",
        &RunOptions::default(),
    );
    let first = &report.diagnostics[0];
    assert_eq!((first.id.as_str(), first.span.start.line), ("SFR-E0005", 3));
    assert!(
        first
            .suggested_fix
            .as_ref()
            .unwrap()
            .contains("at the end of the line before"),
        "{first:?}"
    );
}
