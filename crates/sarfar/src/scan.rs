//! Finding a few values in a line of JSON without building it.
//!
//! The process that starts workers ([`crate::hard`]) parses nothing of a
//! `sarfar mcp` request itself: the line goes to a worker as it came.
//! Two things it still needs to know, and only when the worker did not
//! answer: which request to answer (`id`), and in which shape (the
//! method, the tool's name). And one thing always: that what a worker
//! wrote is one whole JSON value on one line before it goes out as a
//! reply. This module does both in one pass with a fixed amount of
//! memory, whatever the line holds: no tree, no recursion, no copy of
//! the line. It is not a JSON reader: it finds where values start and
//! end, and leaves reading them to `serde_json`, which the caller gives
//! only small pieces.

/// Skip white space from `at`.
fn space(text: &[u8], mut at: usize) -> usize {
    while text
        .get(at)
        .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
    {
        at += 1;
    }
    at
}

/// The index after the string that starts at `at` (its opening quote).
fn string_end(text: &[u8], at: usize) -> Option<usize> {
    if text.get(at) != Some(&b'"') {
        return None;
    }
    let mut at = at + 1;
    loop {
        match text.get(at)? {
            b'"' => return Some(at + 1),
            // An escape: whatever follows the backslash is part of it.
            b'\\' => at += 2,
            _ => at += 1,
        }
    }
}

/// The index after the value that starts at `at` (after white space): a
/// string, an object or an array with its brackets balanced, or a bare
/// word or number. `None` when the text ends inside it.
fn value_end(text: &[u8], at: usize) -> Option<usize> {
    let mut at = space(text, at);
    match text.get(at)? {
        b'"' => string_end(text, at),
        b'{' | b'[' => {
            // What is open, innermost last, as a count: brackets of one
            // kind closed by the other are for the real reader to refuse.
            let mut depth = 0usize;
            loop {
                match text.get(at)? {
                    b'"' => {
                        at = string_end(text, at)?;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(at + 1);
                        }
                    }
                    _ => {}
                }
                at += 1;
            }
        }
        b',' | b':' | b'}' | b']' => None,
        _ => {
            while text.get(at).is_some_and(|b| {
                !matches!(b, b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r' | b'"')
            }) {
                at += 1;
            }
            Some(at)
        }
    }
}

/// Whether `text` is one value and nothing else (white space aside):
/// its strings closed and its brackets balanced.
pub fn whole_value(text: &[u8]) -> bool {
    value_end(text, 0).is_some_and(|end| space(text, end) == text.len())
}

/// The text of the member `key` of the object `text`, the first of that
/// name. `None` when `text` is not an object, has no such member, or ends
/// too early.
pub fn member<'a>(text: &'a [u8], key: &str) -> Option<&'a [u8]> {
    let mut at = space(text, 0);
    if text.get(at) != Some(&b'{') {
        return None;
    }
    at += 1;
    loop {
        at = space(text, at);
        if text.get(at) != Some(&b'"') {
            return None;
        }
        let name_end = string_end(text, at)?;
        let name = &text[at..name_end];
        at = space(text, name_end);
        if text.get(at) != Some(&b':') {
            return None;
        }
        let start = space(text, at + 1);
        let end = value_end(text, start)?;
        // A key may be written with escapes: compare what it says. Only a
        // key that could be this one is read (an escape makes it longer).
        let same = if name.contains(&b'\\') {
            serde_json::from_slice::<String>(name).is_ok_and(|name| name == key)
        } else {
            &name[1..name.len() - 1] == key.as_bytes()
        };
        if same {
            return Some(&text[start..end]);
        }
        at = space(text, end);
        match text.get(at)? {
            b',' => at += 1,
            _ => return None,
        }
    }
}

/// The member at the end of a path of keys, each an object's.
pub fn member_at<'a>(text: &'a [u8], path: &[&str]) -> Option<&'a [u8]> {
    path.iter().try_fold(text, |text, key| member(text, key))
}

/// The texts of the first `most` elements of the array `text`, and
/// whether there are more. `None` when `text` is not an array or ends
/// too early.
pub fn elements(text: &[u8], most: usize) -> Option<(Vec<&[u8]>, bool)> {
    let mut at = space(text, 0);
    if text.get(at) != Some(&b'[') {
        return None;
    }
    at = space(text, at + 1);
    let mut found = Vec::new();
    if text.get(at) == Some(&b']') {
        return Some((found, false));
    }
    loop {
        if found.len() == most {
            return Some((found, true));
        }
        let start = space(text, at);
        let end = value_end(text, start)?;
        found.push(&text[start..end]);
        at = space(text, end);
        match text.get(at)? {
            b',' => at += 1,
            b']' => return Some((found, false)),
            _ => return None,
        }
    }
}

/// `text` read as a JSON string of at most `most` bytes of text.
pub fn short_string(text: &[u8], most: usize) -> Option<String> {
    if text.len() > most + 2 || text.first() != Some(&b'"') {
        return None;
    }
    serde_json::from_slice::<String>(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn members_are_found_by_name_at_any_place_and_depth_of_path() {
        let line = br#" {"jsonrpc":"2.0", "id" : 17, "method":"tools/call","params":{"name":"sarfar_run","arguments":{"source":"main { echo(\"}\") }","audit": true,"path":"a.sfr"},"_meta":{"k/v":"x"}}} "#;
        assert_eq!(member(line, "id"), Some(&b"17"[..]));
        assert_eq!(member(line, "method"), Some(&br#""tools/call""#[..]));
        assert_eq!(
            member_at(line, &["params", "name"]),
            Some(&br#""sarfar_run""#[..])
        );
        assert_eq!(
            member_at(line, &["params", "arguments", "audit"]),
            Some(&b"true"[..])
        );
        // A brace inside a string closes nothing.
        assert_eq!(
            member_at(line, &["params", "arguments", "path"]),
            Some(&br#""a.sfr""#[..])
        );
        assert_eq!(
            member_at(line, &["params", "_meta", "k/v"]),
            Some(&br#""x""#[..])
        );
        assert_eq!(member(line, "nope"), None);
        assert_eq!(member_at(line, &["params", "name", "x"]), None);
        // The first of two; a key written with an escape is the same key.
        assert_eq!(member(br#"{"id":1,"id":2}"#, "id"), Some(&b"1"[..]));
        assert_eq!(member(br#"{"\u0069d":"s"}"#, "id"), Some(&br#""s""#[..]));
        assert_eq!(member(br#"{"i\\d":1,"id":2}"#, "id"), Some(&b"2"[..]));
        // Not an object, or cut short: nothing, never a panic.
        for broken in [
            &b""[..],
            b"[1]",
            b"{",
            br#"{"id""#,
            br#"{"id":"#,
            br#"{"id":"x"#,
            br#"{"a":[1,2"#,
            br#"{"a" 1}"#,
            br#"{1:2}"#,
            br#"{"a":1 "id":2}"#,
            b"\"\\",
        ] {
            assert_eq!(member(broken, "id"), None, "{broken:?}");
        }
        assert_eq!(
            short_string(br#""tools/call""#, 16).as_deref(),
            Some("tools/call")
        );
        assert_eq!(short_string(br#""tools/call""#, 4), None);
        assert_eq!(short_string(b"17", 16), None);
    }

    #[test]
    fn a_whole_value_has_its_strings_closed_and_its_brackets_balanced() {
        let deep = format!("{}1{}", "[".repeat(100_000), "]".repeat(100_000));
        for whole in [
            "{}",
            " [] ",
            "{\"a\":[1,{\"b\":\"]}\\\"\"}],\"c\":null}\n",
            "17",
            "\"x\"",
            deep.as_str(),
        ] {
            assert!(whole_value(whole.as_bytes()), "{whole:.40}");
        }
        for not in [
            "",
            " ",
            "{",
            "{\"a\":1",
            "[1,2",
            "{}{}",
            "{} x",
            "\"x",
            "[\"]",
            "]",
            "{\"a\":\"\\\"}",
        ] {
            assert!(!whole_value(not.as_bytes()), "{not}");
        }
    }

    #[test]
    fn elements_of_a_batch_are_found_up_to_a_number() {
        let (found, more) = elements(br#" [ {"id":1}, [2,3] ,"x", 4 ] "#, 10).unwrap();
        assert_eq!(found, [&br#"{"id":1}"#[..], b"[2,3]", br#""x""#, b"4"]);
        assert!(!more);
        let (found, more) = elements(b"[1,2,3]", 2).unwrap();
        assert_eq!((found.len(), more), (2, true));
        assert_eq!(elements(b"[]", 5), Some((Vec::new(), false)));
        assert_eq!(elements(b"{}", 5), None);
        assert_eq!(elements(b"[1,", 5), None);
        assert_eq!(elements(b"[1 2]", 5), None);
    }
}
