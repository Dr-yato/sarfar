//! The text of an SQL statement, read when the program is checked. The text
//! is a literal of the source, so what is found here holds for every run.
//!
//! This is not a parser of SQL, which PostgreSQL has. It finds where
//! strings, quoted names, and comments end, by the rules of PostgreSQL's own
//! lexer with `standard_conforming_strings` on (as the session is started),
//! so that it can tell what the first word is, which `$1` is a parameter,
//! and whether a second statement follows. Nothing of safety hangs on it: a
//! transaction that may only read is `READ ONLY` for the database, and the
//! protocol takes one statement at a time.

/// What the first word of a statement says it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    /// `SELECT`, `VALUES`, `TABLE`.
    Reads,
    /// `INSERT`, `UPDATE`, `DELETE`, `MERGE`.
    Changes,
    /// `WITH`, after which any of the others comes.
    With,
}

/// A statement as the checker knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Statement {
    pub verb: Verb,
    /// The parameters are `$1` to `$parameters`.
    pub parameters: usize,
}

/// Why a text is no statement a program can send, and what to write.
pub type Problem = (String, String);

/// The most parameters the protocol carries.
pub const MAX_PARAMETERS: usize = 65_535;

fn problem<T>(what: impl Into<String>, fix: impl Into<String>) -> Result<T, Problem> {
    Err((what.into(), fix.into()))
}

/// Read `text` as one statement.
pub fn read(text: &str) -> Result<Statement, Problem> {
    let bytes = text.as_bytes();
    if bytes.contains(&0) {
        return problem(
            "the SQL has a NUL character in it",
            "Remove it: PostgreSQL has no text with a NUL character.",
        );
    }
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || b >= 0x80;
    let mut verb = None;
    let mut used: Vec<bool> = Vec::new();
    let mut ended = false;
    // What came before, as far as it says what an `into` is.
    let mut before = Before::Start;
    let mut depth = 0usize;
    // A `select` outside of any `(`.
    let mut selects = false;
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        let next = bytes.get(at + 1).copied();
        // Space and comments, which may follow the end too.
        if byte.is_ascii_whitespace() || byte == 0x0b {
            at += 1;
            continue;
        }
        if byte == b'-' && next == Some(b'-') {
            at += text[at..].find(['\n', '\r']).unwrap_or(text.len() - at);
            continue;
        }
        if byte == b'/' && next == Some(b'*') {
            at = comment_end(bytes, at)?;
            continue;
        }
        if byte == b';' {
            ended = true;
            at += 1;
            continue;
        }
        if ended {
            return problem(
                "the SQL holds more than one statement",
                "Send each statement with a call of its own; `db_transaction` makes several of them one change.",
            );
        }
        let after = std::mem::replace(&mut before, Before::Other);
        // A word, with what may be a string's prefix.
        if is_word(byte) && byte != b'$' {
            let start = at;
            while at < bytes.len() && is_word(bytes[at]) {
                at += 1;
            }
            let word = &text[start..at];
            if verb.is_none() {
                verb = Some(verb_of(word)?);
            }
            let is = |names: &[&str]| names.iter().any(|name| word.eq_ignore_ascii_case(name));
            // `INTO` is reserved, so it is a name only where one must follow.
            if is(&["into"]) && !matches!(after, Before::Insert | Before::Name) {
                return problem(
                    "a `select ... into` makes a table, and a program cannot send that",
                    STATEMENTS,
                );
            }
            // `INSERT` is not, so it begins a statement only where one can.
            let begins = matches!(after, Before::Start | Before::Open)
                || (verb == Some(Verb::With) && depth == 0 && !selects);
            if is(&["insert", "merge"]) && begins {
                before = Before::Insert;
            } else if is(&["as"]) {
                before = Before::Name;
            }
            selects |= depth == 0 && is(&["select", "values", "table"]);
            if bytes.get(at) == Some(&b'\'') {
                // `E'...'` alone reads `\'` as a quote inside it.
                at = quoted_end(bytes, at, word.eq_ignore_ascii_case("e"))?;
            }
            continue;
        }
        match byte {
            b'\'' | b'"' => at = quoted_end(bytes, at, false)?,
            b'$' if next.is_some_and(|b| b.is_ascii_digit()) => {
                let digits = bytes[at + 1..]
                    .iter()
                    .take_while(|b| b.is_ascii_digit())
                    .count();
                let number = &text[at + 1..at + 1 + digits];
                at += 1 + digits;
                match number.parse::<usize>() {
                    Ok(n) if (1..=MAX_PARAMETERS).contains(&n) => {
                        if used.len() < n {
                            used.resize(n, false);
                        }
                        used[n - 1] = true;
                    }
                    _ => {
                        return problem(
                            format!("the SQL has no parameter `${}`", super::shown(number, 12)),
                            "The first value after the SQL is `$1`, the next `$2`, and so on.",
                        )
                    }
                }
            }
            b'$' => at = dollar_quoted_end(text, at)?,
            // `(select ...) union (select ...)`.
            b'(' => {
                before = Before::Open;
                depth += 1;
                at += 1;
            }
            // `t.into` is a column.
            b'.' if verb.is_some() => {
                before = Before::Name;
                at += 1;
            }
            b')' if verb.is_some() => {
                depth = depth.saturating_sub(1);
                at += 1;
            }
            _ if verb.is_none() => {
                return problem("the SQL does not start with a statement", STATEMENTS)
            }
            _ => at += 1,
        }
    }
    let Some(verb) = verb else {
        return problem("the SQL is empty", STATEMENTS);
    };
    if let Some(gap) = used.iter().position(|used| !used) {
        return problem(
            format!("the SQL uses `${}` and not `${}`", used.len(), gap + 1),
            "Number the parameters `$1`, `$2`, and so on without a gap: each is one of the values after the SQL.",
        );
    }
    Ok(Statement {
        verb,
        parameters: used.len(),
    })
}

/// The statements there are, for a fix.
const STATEMENTS: &str = "A program sends `select`, `insert`, `update`, `delete`, `merge`, or `with`. Transactions are `db_transaction`, and tables are made and changed by the person who runs the database, with its own tools.";

fn verb_of(word: &str) -> Result<Verb, Problem> {
    let is = |names: &[&str]| names.iter().any(|name| word.eq_ignore_ascii_case(name));
    if is(&["select", "values", "table"]) {
        Ok(Verb::Reads)
    } else if is(&["insert", "update", "delete", "merge"]) {
        Ok(Verb::Changes)
    } else if is(&["with"]) {
        Ok(Verb::With)
    } else {
        problem(
            format!(
                "a program cannot send the SQL statement `{}`",
                super::shown(word, 24)
            ),
            STATEMENTS,
        )
    }
}

/// The words PostgreSQL 16 reads as something else than the name of a column
/// in one place or another: every keyword that `pg_get_keywords` does not
/// call unreserved, and those of the versions before.
const KEYWORDS: &str = "all analyse analyze and any array as asc asymmetric authorization between bigint binary bit boolean both case cast char character check coalesce collate collation column concurrently constraint create cross current_catalog current_date current_role current_schema current_time current_timestamp current_user dec decimal default deferrable desc distinct do else end except exists extract false fetch float for foreign freeze from full grant greatest group grouping having ilike in initially inner inout int integer intersect interval into is isnull join json_array json_arrayagg json_object json_objectagg lateral leading least left like limit localtime localtimestamp national natural nchar none normalize not notnull null nullif numeric offset on only or order out outer overlaps overlay placing position precision primary real references returning right row select session_user setof similar smallint some substring symmetric system_user table tablesample then time timestamp to trailing treat trim true union unique user using values varchar variadic verbose when where window with xmlattributes xmlconcat xmlelement xmlexists xmlforest xmlnamespaces xmlparse xmlpi xmlroot xmlserialize xmltable";

/// `name` as a statement has to write it: in quotes when PostgreSQL would
/// read it as something else. `user` without them is the user of the
/// session, and `Stock` is `stock`.
pub fn quoted(name: &str) -> String {
    let plain = name
        .bytes()
        .enumerate()
        .all(|(at, b)| b.is_ascii_lowercase() || b == b'_' || (at > 0 && b.is_ascii_digit()));
    if plain && !name.is_empty() && !KEYWORDS.split(' ').any(|word| word == name) {
        return name.to_string();
    }
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// What stands before a word.
#[derive(Clone, Copy)]
enum Before {
    Start,
    /// A `(`.
    Open,
    /// The `INSERT` or `MERGE` of a statement, which has an `INTO`.
    Insert,
    /// `AS` or a `.`, after which every word is a name.
    Name,
    Other,
}

/// The place after the comment that starts at `at`. Comments nest.
fn comment_end(bytes: &[u8], mut at: usize) -> Result<usize, Problem> {
    let mut depth = 0usize;
    while at < bytes.len() {
        match (bytes[at], bytes.get(at + 1)) {
            (b'/', Some(b'*')) => {
                depth += 1;
                at += 2;
            }
            (b'*', Some(b'/')) => {
                depth -= 1;
                at += 2;
                if depth == 0 {
                    return Ok(at);
                }
            }
            _ => at += 1,
        }
    }
    problem("a comment in the SQL does not end", "End it with `*/`.")
}

/// The place of a `'` that goes on with the string that ended at `at`:
/// after white space and comments with a line's end among them. It is read
/// by the rules of the string it goes on with.
fn goes_on(bytes: &[u8], mut at: usize) -> Option<usize> {
    let mut new_line = false;
    loop {
        match bytes.get(at)? {
            b'\n' | b'\r' => new_line = true,
            b' ' | b'\t' | 0x0b | 0x0c => {}
            b'-' if bytes.get(at + 1) == Some(&b'-') => {
                while !matches!(bytes.get(at)?, b'\n' | b'\r') {
                    at += 1;
                }
                continue;
            }
            b'\'' if new_line => return Some(at),
            _ => return None,
        }
        at += 1;
    }
}

/// The place after the string or quoted name that starts at `at`. A
/// doubled quote stands for itself; with `escapes`, so does `\'`.
fn quoted_end(bytes: &[u8], start: usize, escapes: bool) -> Result<usize, Problem> {
    let quote = bytes[start];
    let mut at = start + 1;
    while at < bytes.len() {
        if escapes && bytes[at] == b'\\' {
            at += 2;
        } else if bytes[at] != quote {
            at += 1;
        } else if bytes.get(at + 1) == Some(&quote) {
            at += 2;
        } else if let Some(next) = escapes.then(|| goes_on(bytes, at + 1)).flatten() {
            at = next + 1;
        } else {
            return Ok(at + 1);
        }
    }
    let quote = quote as char;
    problem(
        format!("a `{quote}` in the SQL opens a text that does not end"),
        format!("End it with `{quote}`. A value of the program is never part of the SQL: write `$1` in its place, without quotes, and pass the value after the SQL."),
    )
}

/// The place after `$tag$ ... $tag$`, or after a lone `$`.
fn dollar_quoted_end(text: &str, at: usize) -> Result<usize, Problem> {
    let rest = &text[at + 1..];
    let tag = rest
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b >= 0x80)
        .count();
    if rest.as_bytes().get(tag) != Some(&b'$') {
        return Ok(at + 1);
    }
    let delimiter = &text[at..at + tag + 2];
    let body = at + delimiter.len();
    match text[body..].find(delimiter) {
        Some(end) => Ok(body + end + delimiter.len()),
        None => problem(
            format!(
                "a `{}` in the SQL opens a text that does not end",
                super::shown(delimiter, 24)
            ),
            "End it with the same mark.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_would_be_read_as_something_else_is_in_quotes() {
        for name in ["stock", "_x1", "status", "name", "key", "a_order"] {
            assert_eq!(quoted(name), name);
        }
        for name in [
            "user", "order", "end", "Stock", "a b", "1x", "größe", "?column?", "",
        ] {
            assert_eq!(quoted(name), format!("\"{name}\""));
        }
        assert_eq!(quoted("a\"b"), "\"a\"\"b\"");
    }

    fn ok(text: &str) -> (Verb, usize) {
        let found = read(text).unwrap_or_else(|why| panic!("{text}: {why:?}"));
        (found.verb, found.parameters)
    }

    #[test]
    fn the_first_word_and_the_parameters_are_found() {
        assert_eq!(ok("select 1"), (Verb::Reads, 0));
        assert_eq!(
            ok("  -- a\n /* b /* c */ ; */ SELECT $1, $2, $1;  -- end"),
            (Verb::Reads, 2)
        );
        assert_eq!(ok("(select $1) union (select $2)"), (Verb::Reads, 2));
        assert_eq!(ok("insert into t values ($1)"), (Verb::Changes, 1));
        assert_eq!(ok("Update t set a = $1"), (Verb::Changes, 1));
        assert_eq!(ok("with x as (select 1) delete from t"), (Verb::With, 0));
        assert_eq!(
            ok("select '$1; drop', \"$2;\", E'\\'$3', $$ $4; $$, $a$ $5 $$ $a$, $1"),
            (Verb::Reads, 1)
        );
        // A name may hold a `$`, and `-` and `/` may stand alone.
        assert_eq!(ok("select a$1, 4 - 2 / $1"), (Verb::Reads, 1));
        assert_eq!(ok("select 'it''s $9' , $1::text"), (Verb::Reads, 1));
        // With standard strings a backslash is a character.
        assert_eq!(ok(r"select '\', $1"), (Verb::Reads, 1));
        assert_eq!(ok("select größe from t where é = $1"), (Verb::Reads, 1));
        // A string over two lines is read by the rules of its first part.
        assert_eq!(ok("select E'a' -- b\n '\\'$2; drop', $1"), (Verb::Reads, 1));
        assert_eq!(ok("select 'a'\n'\\', $1"), (Verb::Reads, 1));
        // `into` where it makes no table.
        for text in [
            "INSERT /* a */ INTO t values (1)",
            "merge into t using u on t.a = u.a when matched then delete",
            "with a as (insert into t values (1) returning *) select * from a",
            "with a as (select 1) insert into t select * from a",
            "with insert as (select 1) insert into t select * from insert",
            "with a as (select 1) search depth first by b set c insert into t values (1)",
            "select a as into, t.into, 'into', \"into\" from t -- into",
        ] {
            ok(text);
        }
    }

    #[test]
    fn what_is_no_single_statement_is_a_problem() {
        for (text, says) in [
            ("", "empty"),
            (" -- x", "empty"),
            (";", "empty"),
            ("select 1; select 2", "more than one"),
            ("select 1; /* */ x", "more than one"),
            ("begin", "`begin`"),
            ("COMMIT", "`COMMIT`"),
            ("set x = 1", "`set`"),
            ("copy t to stdout", "`copy`"),
            ("create table t ()", "`create`"),
            ("call p()", "`call`"),
            ("do $$ $$", "`do`"),
            ("explain select 1", "`explain`"),
            ("select a into t from u", "makes a table"),
            (
                "with a as (select 1) select * INTO t from a",
                "makes a table",
            ),
            ("select 1 insert into t", "makes a table"),
            ("select (1) insert/**/into t", "makes a table"),
            ("select 1 as insert into t", "makes a table"),
            ("(select 1 into t)", "makes a table"),
            (
                "with a as (select 1) select 1 merge into t",
                "makes a table",
            ),
            ("= 1", "does not start"),
            ("select $0", "`$0`"),
            ("select $99999999999999999999999", "no parameter"),
            ("select $65536", "no parameter"),
            ("select $1, $3", "not `$2`"),
            ("select 'a", "does not end"),
            ("select \"a", "does not end"),
            ("select /* a /* */", "does not end"),
            ("select $x$ a", "does not end"),
            (r"select E'\'", "does not end"),
            ("select \0", "NUL"),
        ] {
            let (why, fix) = read(text).expect_err(text);
            assert!(why.contains(says), "{text}: {why}");
            assert!(!fix.is_empty());
        }
    }

    #[test]
    fn no_text_makes_it_panic() {
        let parts = [
            "select", "'", "\"", "$", "$1", "$$", "$a$", "/*", "*/", "--", "\n", ";", "\\", "E'",
            "é", "(", " ", "\u{0}", "$é$", "0",
        ];
        let mut seed = 7u64;
        for _ in 0..20_000 {
            let mut text = String::new();
            for _ in 0..8 {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                text.push_str(parts[(seed >> 40) as usize % parts.len()]);
            }
            let _ = read(&text);
        }
    }
}
