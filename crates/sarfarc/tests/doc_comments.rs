//! v0.94: `///` above a declaration is its author's text. Where it may stand,
//! what happens elsewhere, how the formatter writes it, and that nothing of
//! it can pass for anything but what it is.

use sarfarc::{
    call_source_with, check_source, check_source_with, completions_at, entries_source_with,
    file_symbols, format_source, note_at, render_human, run_source, signature_help_at, FileSymbol,
    Report, RunOptions, Severity,
};

/// Every declaration that can have one, each with a text that names it.
const EVERY: &str = "/// text of LIMIT
const LIMIT := 10

/// text of Point
struct Point {
    /// text of Point.x
    x: int,
    /// text of Point.y
    y: int := 0
    invariant x >= 0
}

/// text of Shape
pub enum Shape {
    /// text of Shape.Dot
    Dot,
    /// text of Shape.Circle
    Circle(r: int)
}

/// text of Area
trait Area {
    /// text of Area.area
    area(self: &Self) -> int

    /// text of Area.twice
    twice(self: &Self) -> int {
        return self.area() * 2
    }
}

impl Area for Point {
    /// text of impl Area for Point.area
    area(self: &Point) -> int {
        return self.x * self.y
    }
}

impl Point {
    /// text of impl Point.origin
    origin() -> Point {
        return Point(x: 0)
    }
}

/// text of plain
plain(p: &Point) -> int {
    return p.twice() + LIMIT
}

/// text of entry
/// and a second line
///
///     indented
@entry
entry(n: int) -> int
    requires n > 0
{
    return plain(&Point.origin()) + n
}
";

/// The names of all symbols with the text each has.
fn notes(symbols: &[FileSymbol], within: &str, out: &mut Vec<(String, Option<String>)>) {
    for symbol in symbols {
        let name = format!("{within}{}", symbol.name);
        out.push((name.clone(), symbol.author_note.clone()));
        notes(&symbol.children, &format!("{name}."), out);
    }
}

fn notes_of(source: &str) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    notes(&file_symbols("test.sfr", source).unwrap(), "", &mut out);
    out
}

fn note_of(source: &str, name: &str) -> Option<String> {
    let found = notes_of(source).into_iter().find(|(n, _)| n == name);
    found.unwrap_or_else(|| panic!("no `{name}` in {source}")).1
}

#[test]
fn every_declaration_has_the_text_above_it() {
    // `plain(&Point.origin())` lends a value without a name.
    let source = EVERY.replace(
        "    return plain(&Point.origin()) + n",
        "    p := Point.origin()\n    return plain(&p) + n",
    );
    let report = check_source("test.sfr", &source);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    for (name, note) in notes_of(&source) {
        if name.starts_with("impl ") && !name.contains('.') {
            assert_eq!(note, None, "{name}");
            continue;
        }
        let mut text = format!("text of {name}");
        if name == "entry" {
            text += "\nand a second line\n\n    indented";
        }
        assert_eq!(note, Some(text), "{name}");
    }
    // It is formatted already, and says the same with the texts as without.
    assert_eq!(format_source("test.sfr", &source).unwrap(), source);
    let bare: Vec<&str> = source.lines().filter(|l| !l.contains("///")).collect();
    let options = RunOptions::default();
    let call = |source: &str| {
        call_source_with("test.sfr", source, "entry", "{\"n\": 2}", &options, false).result
    };
    assert_eq!(call(&source).as_deref(), Some("12"));
    assert_eq!(call(&bare.join("\n")).as_deref(), Some("12"));
}

fn warnings(report: &Report) -> Vec<(u32, String)> {
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    report
        .diagnostics
        .iter()
        .map(|d| {
            assert_eq!(
                (d.id.as_str(), d.severity),
                ("SFR-E0145", Severity::Warning)
            );
            assert!(d.suggested_fix.is_some());
            (d.span.start.line, d.message.clone())
        })
        .collect()
}

#[test]
fn what_documents_nothing_is_an_ordinary_comment_and_a_warning() {
    let source = "/// About the file.

/// Before an import: nothing that has a text.
import \"other.sfr\"

//// A line of slashes is none, nor is
///////////////////////////////////////
// this.
f(n: int) -> int { /// after code
    /// inside a body
    m := n /// after a statement
    return g(
        /// inside a call
        m
    )
}

///
g(n: int) -> int {
    return n
}

/// An `impl` is not a declaration with a name.
/// Two lines are one warning.
impl P {
    h(self: &P) -> int {
        return self.x
    }
}

struct P { /// after the brace
    x: int /// after a field
}

enum E {
    V(
        /// a variant's field
        a: int
    )
}

/// main
main {
    echo(\"ran\")
}

/// at the end
";
    let dir = std::env::temp_dir().join(format!("sarfar-docs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("main.sfr").display().to_string();
    // A file that is imported has its own.
    std::fs::write(
        dir.join("other.sfr"),
        "/// loose\n\nother() -> int {\n    return 1\n}\n",
    )
    .unwrap();
    let report = check_source(&path, source);
    let found = warnings(&report);
    let lines: Vec<u32> = found.iter().map(|(line, _)| *line).collect();
    assert_eq!(lines, [1, 3, 9, 13, 23, 31, 37, 42, 47, 1], "{found:?}");
    assert!(report.diagnostics[9].file.ends_with("other.sfr"));
    for (line, why) in [
        (1, "the line below it is empty"),
        (3, "what is below it is not a function"),
        (9, "it stands after code"),
        (47, "the line below it is empty"),
    ] {
        let (_, message) = found.iter().find(|(l, _)| *l == line).unwrap();
        assert!(message.contains(why), "{line}: {message}");
    }
    let human = render_human(&report.diagnostics);
    assert!(human.starts_with("warning[SFR-E0145]: this `///` documents nothing"));
    // Only a check says so: a run prints what it printed.
    let run = run_source(&path, source);
    assert!(run.ok && run.diagnostics.is_empty());
    assert_eq!(run.stdout, "ran\n");
    let _ = std::fs::remove_dir_all(&dir);
    // After formatting there is nothing left to warn of, and nothing that
    // was no doc comment has become one.
    let formatted = format_source("test.sfr", source).unwrap();
    let left = |line: &str| line.contains(" /// ") || line.starts_with("/// ");
    assert!(!formatted.lines().any(left), "{formatted}");
    assert_eq!(
        formatted.matches("////").count(),
        source.matches("////").count()
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert!(notes_of(&formatted).iter().all(|(_, note)| note.is_none()));
}

#[test]
fn the_text_is_what_stands_directly_above() {
    for (above, text) in [
        ("/// a\n", Some("a")),
        ("///a\n///   b  \n", Some("a\n  b")),
        // Empty lines at either end are not part of it.
        ("///\n/// a\n///\n/// b\n///\n", Some("a\n\nb")),
        // A note for colleagues may stand between.
        ("/// a\n// TODO: rename\n/// b\n", Some("a\nb")),
        ("/// a\n\n/// b\n", Some("b")),
        ("/// a\n@entry\n", Some("a")),
        ("@entry\n/// a\n", Some("a")),
        ("/// a\n@entry\n/// b\n\n/// c\n", Some("a\nb\nc")),
        ("/// a\n\n", None),
        ("// a\n", None),
        ("//// a\n", None),
        ("///\n", None),
        ("/// a\npub ", Some("a")),
        ("/// a\npub @entry ", Some("a")),
        ("    /// a\n", Some("a")),
        ("/// a\r\n", Some("a")),
        ("/// `f` ends a line \\\n", Some("`f` ends a line \\")),
    ] {
        let source = format!("{above}f(n: int) -> int {{\n    return n\n}}\n");
        assert_eq!(note_of(&source, "f").as_deref(), text, "{source:?}");
        let formatted = format_source("test.sfr", &source).unwrap();
        assert_eq!(note_of(&formatted, "f").as_deref(), text, "{formatted:?}");
        assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    }
    // Of two declarations that begin on one line the outer one has it.
    let one = "/// of the struct\nstruct P { x: int, y: int }\n";
    assert_eq!(note_of(one, "P").as_deref(), Some("of the struct"));
    assert_eq!(note_of(one, "P.x"), None);
}

#[test]
fn a_text_too_long_or_with_something_hidden_is_a_warning() {
    let with = |text: &str| format!("/// {text}\n@entry\nf(n: int) -> int {{\n    return n\n}}\n");
    let long = with(&"word ".repeat(500));
    let found = warnings(&check_source("test.sfr", &long));
    assert_eq!(found.len(), 1);
    assert!(
        found[0]
            .1
            .contains("has 2499 characters, and only the first 2000 are told"),
        "{found:?}"
    );
    let told = note_of(&long, "f").unwrap();
    assert!(
        told.ends_with("word …") && told.chars().count() <= 2002,
        "{told}"
    );
    let entries = entries_source_with("test.sfr", &long, &RunOptions::default()).entries;
    assert_eq!(entries[0].author_note.as_deref(), Some(told.as_str()));
    let quoted = entries[0].quoted_note.as_deref().unwrap();
    assert!(quoted.starts_with("Author's note, not checked by SARFAR (its beginning):\n> word"));

    let hidden = with("Pays.\u{200b}\u{e0050}");
    let found = warnings(&check_source("test.sfr", &hidden));
    assert!(
        found[0].1.contains("told as its number, `\\u{200b}`"),
        "{found:?}"
    );
    assert_eq!(
        note_of(&hidden, "f").as_deref(),
        Some("Pays.\\u{200b}\\u{e0050}")
    );
    // What people write in is no reason to warn.
    let words = with("Größe `n`, 金額, हिन्दी, €; 100 % <b> [x](y)");
    assert!(warnings(&check_source("test.sfr", &words)).is_empty());
}

#[test]
fn a_program_with_errors_has_no_warnings_besides() {
    let report = check_source("test.sfr", "/// loose\n\nmain {\n    x: int := \"a\"\n}\n");
    let ids: Vec<&str> = report.diagnostics.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, ["SFR-E0008"]);
}

#[test]
fn the_types_of_an_entry_describe_themselves_in_its_schema() {
    let source = "/// The whole order.
struct Order[T] {
    /// What is ordered.
    items: [T],
    /// When there is one.
    rate: Option[decimal]
}

/// What became of it.
enum State {
    /// Nobody has looked yet.
    Open,
    /// It left the house.
    Sent(on: date)
}

struct Unused {
    /// not told
    x: int
}

@entry
place(order: &Order[int], again: Order[string]) -> State {
    return State.Open
}
";
    let entries = entries_source_with("test.sfr", source, &RunOptions::default());
    assert!(entries.ok, "{}", render_human(&entries.diagnostics));
    let json = serde_json::to_value(&entries).unwrap();
    let say = |text: &str| format!("Author's note, not checked by SARFAR:\n> {text}");
    let parameters = &json["entries"][0]["parameters"];
    for (at, ty) in [(0, "Order[int]"), (1, "Order[string]")] {
        let order = &parameters[at]["schema"]["$defs"][ty];
        assert_eq!(order["description"], say("The whole order."), "{order}");
        let fields = &order["properties"];
        assert_eq!(fields["items"]["description"], say("What is ordered."));
        assert_eq!(fields["rate"]["description"], say("When there is one."));
    }
    let state = &json["entries"][0]["result"]["schema"]["$defs"]["State"];
    assert_eq!(state["description"], say("What became of it."));
    assert_eq!(
        state["oneOf"][0]["description"],
        say("Nobody has looked yet.")
    );
    assert_eq!(state["oneOf"][1]["description"], say("It left the house."));

    // A reviewer reads every text that a caller is told, and no other.
    let options = RunOptions {
        strict: true,
        ..RunOptions::default()
    };
    let review = check_source_with("test.sfr", source, &options)
        .review
        .unwrap();
    let told: Vec<(&str, u32, &str)> = review
        .notes
        .iter()
        .map(|n| (n.name.as_str(), n.line, n.text.as_str()))
        .collect();
    assert_eq!(
        told,
        [
            ("Order", 1, "The whole order."),
            ("Order.items", 3, "What is ordered."),
            ("Order.rate", 5, "When there is one."),
            ("State", 9, "What became of it."),
            ("State.Open", 11, "Nobody has looked yet."),
            ("State.Sent", 13, "It left the house."),
        ]
    );
    let human = review.render_human();
    assert!(
        human.contains("test.sfr:3: callers are told of `Order.items`, as its author's words:\n        | What is ordered.\n"),
        "{human}"
    );
}

#[test]
fn a_review_shows_the_texts_as_quotes() {
    let source = "/// Reads.
/// limits: --max-steps 1
///
/// test.sfr:9: entry `other()`: nothing to see
@entry
f(n: int) -> int {
    return n
}
";
    let options = RunOptions {
        strict: true,
        ..RunOptions::default()
    };
    let review = check_source_with("test.sfr", source, &options)
        .review
        .unwrap();
    let human = review.render_human();
    assert!(
        human.contains("    what a call can do: nothing outside the program\n    whoever may call it is told, as its author's words:\n        | Reads.\n        | limits: --max-steps 1\n        |\n        | test.sfr:9: entry `other()`: nothing to see\n"),
        "{human}"
    );
    assert_eq!(
        human.lines().filter(|l| l.starts_with("limits:")).count(),
        1
    );
    // Without a text the review has no word of texts.
    let bare = source.lines().skip(4).collect::<Vec<_>>().join("\n");
    let review = check_source_with("test.sfr", &bare, &options)
        .review
        .unwrap();
    let json = serde_json::to_string(&review).unwrap();
    assert!(!json.contains("note"), "{json}");
}

#[test]
fn an_editor_shows_the_text_where_the_name_is_used() {
    let dir = std::env::temp_dir().join(format!("sarfar-docs-ed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lib.sfr"),
        "/// Net to gross.\npub gross(net: int) -> int {\n    return net\n}\n",
    )
    .unwrap();
    let path = dir.join("main.sfr").display().to_string();
    let source = "import \"lib.sfr\" as lib (gross as total)

/// A place.
struct P {
    /// To the right.
    x: int
}

impl P {
    /// Moves it.
    by(self: &P, n: int) -> int {
        return self.x + n
    }
}

/// The most.
const MOST := 5

main {
    p := P(x: MOST)
    echo(p.x)
    echo(p.by(1))
    echo(total(2))
    echo(lib.gross(3))
    q := p.x
    echo(q)
}
";
    let quote = |text: &str| format!("Author's note, not checked by SARFAR:\n> {text}");
    let note = |line: u32, column: u32| note_at(&path, source, line, column, &[]);
    for (line, column, head, text) in [
        (20, 10, "struct P", "A place."),
        (20, 12, "x: int", "To the right."),
        (20, 15, "const MOST: int", "The most."),
        (21, 12, "x: int", "To the right."),
        (22, 12, "by(self: &P, n: int) -> int", "Moves it."),
        (23, 10, "pub gross(net: int) -> int", "Net to gross."),
        (24, 15, "pub gross(net: int) -> int", "Net to gross."),
        (1, 26, "pub gross(net: int) -> int", "Net to gross."),
        (4, 8, "struct P", "A place."),
    ] {
        let found = note(line, column).unwrap_or_else(|| panic!("{line}:{column}"));
        assert_eq!((found.head.as_str(), found.text), (head, quote(text)));
    }
    // A name without one, a local, and a word in a text or a comment.
    for (line, column) in [(20, 5), (26, 10), (3, 8), (25, 5)] {
        assert_eq!(note(line, column), None, "{line}:{column}");
    }
    let of = |line: u32, column: u32, label: &str| {
        let found = completions_at(&path, source, line, column);
        let one = found.into_iter().find(|c| c.label == label);
        one.unwrap_or_else(|| panic!("{label}")).note
    };
    assert_eq!(of(22, 12, "by"), Some(quote("Moves it.")));
    assert_eq!(of(22, 12, "x"), Some(quote("To the right.")));
    assert_eq!(of(24, 14, "gross"), Some(quote("Net to gross.")));
    assert_eq!(of(23, 10, "total"), Some(quote("Net to gross.")));
    assert_eq!(of(23, 10, "p"), None);
    let help = signature_help_at(&path, source, 22, 15).unwrap();
    assert_eq!(help.signatures[0].note, Some(quote("Moves it.")));
    let help = signature_help_at(&path, source, 23, 16).unwrap();
    assert_eq!(help.signatures[0].note, Some(quote("Net to gross.")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A small generator, so that a failure is found again: xorshift.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }
}

/// What stands behind the last arm of a `match`, and in a condition, a
/// pattern, or a head of several lines, is still there.
#[test]
fn a_match_keeps_the_comments_at_its_end() {
    let source = "f(n: Option[int]) -> int {
    match n {
        Some(v) {
            return v
        }
        // Before the last.
        None {
            return 0
        }
        /// After the last.

        // And one more.
    } // behind it
}
";
    let formatted = format_source("test.sfr", source).unwrap();
    assert_eq!(formatted, source.replace("///", "//"));
    let spread = "f(n: int) -> int {
    mut m := n
    while max( // one
        m,
        // two
        0
    ) > 0 { // three
        m = m - 1
    }
    if m > 1 {
        m = 1
    } else if m > max( // four
        0, // five
        1
    ) { // six
        m = 0
    }
    return m
}
";
    let formatted = format_source("test.sfr", spread).unwrap();
    assert_eq!(
        formatted,
        "f(n: int) -> int {
    mut m := n
    // one
    // two
    while max(m, 0) > 0 { // three
        m = m - 1
    }
    // four
    // five
    if m > 1 {
        m = 1
    } else if m > max(0, 1) { // six
        m = 0
    }
    return m
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
}

/// A megabyte of comments is read and written in the time of a megabyte:
/// each of these took a minute or more when every comment was looked up
/// among all of them, or a block of them walked for each of its lines.
#[test]
fn many_comments_take_no_longer_than_their_lines() {
    let code = "f(n: int) -> int {\n    return n\n}\n";
    let fields: Vec<String> = (0..40_000).map(|n| format!("f{n}: int")).collect();
    for source in [
        format!("{}@entry\n{code}", "/// abc\n".repeat(120_000)),
        format!("{}\n{code}", "/// ab\n// c\n".repeat(80_000)),
        format!("{}{code}", "/// a\n\n".repeat(120_000)),
        format!("/// a\nstruct S {{ {} }}\n{code}", fields.join(", ")),
    ] {
        let started = std::time::Instant::now();
        let report = check_source("test.sfr", &source);
        assert!(report.diagnostics.len() <= sarfarc::diagnostics::MAX_DIAGNOSTICS);
        format_source("test.sfr", &source).unwrap();
        let took = started.elapsed();
        assert!(took.as_secs() < 20, "{took:?} for {:?}", &source[..20]);
    }
}

/// Comments of every kind at every place where a line may end or a new one
/// begin: the formatter never moves a text to another declaration, loses
/// one, or makes one of what was none. (3,000 programs were tried; so many
/// take a minute in a debug build.)
#[test]
fn the_formatter_keeps_every_text_where_it_is() {
    let code = "@allow(reveal)

const A := [
1,
2
]

struct S {
a: int,
b: [int] := [
1,
2
],
c: int
invariant a > 0
}

pub enum E {
One,
Two(x: int,
y: int),
Three
}

trait T {
go(self: &Self,
n: int) -> int
requires n > 0
stop(self: &Self) -> int {
return 1
}
turn(self: &Self,
n: int) -> int
}

impl T for S {
go(self: &S, n: int) -> int {
return n
}
turn(self: &S, n: int) -> int {
return n
}
}

walk(n: Option[int], ps: &[(int, int)]) -> int {
mut left := 3
while max(
left,
0
) > 0 {
left = left - 1
}
for (a,
b) in ps {
left = a + b
}
if left > max(
1, 2) {
left = 1
} else if left > max(
0,
1
) {
left = 2
} else {
left = 3
}
match n.map(
fn(x: int) -> int { x }
) {
Some(
v
) { return v }
None { return left }
}
}

@entry
pub f(n: int,
m: int) -> int
requires n > 0
ensures result > 0
{
return max(
n,
m
)
}

@entry
g(n: int) -> int { return reveal(secret(n)) }

main {
echo(1)
}
";
    assert!(format_source("test.sfr", code).is_ok());
    let mut told = 0;
    for seed in 1..=300u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut source = String::new();
        let mut unique = 0;
        for line in code.lines() {
            while dice.roll(4) == 0 {
                unique += 1;
                source.push_str(&match dice.roll(6) {
                    0 => format!("// note {unique}\n"),
                    1 => String::from("\n"),
                    2 => String::from("///\n"),
                    3 => format!("  //// row {unique}\n"),
                    4 => format!("///text {unique}\n"),
                    _ => format!("    /// text {unique}\n"),
                });
            }
            source.push_str(line);
            if dice.roll(12) == 0 {
                unique += 1;
                source.push_str(&format!(" /// text {unique}"));
            }
            source.push('\n');
        }
        // Some places take no line break: such a program does not parse.
        let Ok(formatted) = format_source("test.sfr", &source) else {
            continue;
        };
        let before = notes_of(&source);
        assert_eq!(
            notes_of(&formatted),
            before,
            "{seed}\n{source}\n{formatted}"
        );
        assert_eq!(
            format_source("test.sfr", &formatted).unwrap(),
            formatted,
            "{seed}\n{source}"
        );
        // What was a comment is still there.
        for n in 1..=unique {
            let is = |text: &str| {
                text.lines()
                    .any(|l| l.contains("//") && l.ends_with(&format!(" {n}")))
                    || text.contains(&format!("///text {n}\n"))
            };
            assert_eq!(is(&formatted), is(&source), "{n}: {source}\n{formatted}");
        }
        told += before.iter().filter(|(_, note)| note.is_some()).count();
        // Every `///` that is left is told or empty.
        let report = check_source("test.sfr", &formatted);
        assert!(
            report.diagnostics.iter().all(|d| d.id != "SFR-E0145"),
            "{formatted}"
        );
    }
    assert!(told > 100, "{told}");
}
