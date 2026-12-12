//! `file://` URIs and the paths they name (v0.55), for `sarfar lsp`.
//!
//! An editor names a file by URI, such as `file:///home/me/x.sfr` on Unix
//! and `file:///C:/Users/me/x.sfr` on Windows, where the path is
//! `C:\Users\me\x.sfr`. The conversions are plain string logic with the
//! path [`Style`] as an argument, so both styles are tested on every host;
//! the server uses the host's style.
//!
//! - A URI's path is percent-decoded. On Windows, a drive letter after the
//!   first `/` starts the path (`/C:/x` and `/c%3A/x` are `C:\x` and
//!   `c:\x`), a host other than `localhost` names a share
//!   (`file://server/share/x` is `\\server\share\x`), and every `/` is `\`.
//! - A path becomes `file://` and its bytes, each percent-encoded unless it
//!   is unreserved (`A-Z a-z 0-9 - . _ ~`) or `/`. On Windows `\` is `/`, a
//!   drive path gets a `/` in front with its `:` kept (`C:\x` is
//!   `file:///C:/x`), a UNC path's server is the host, and a verbatim
//!   `\\?\` prefix is dropped first.
//! - A URI that is not a `file:` URI is taken as a path once decoded, as
//!   before v0.55.

use sarfarc::paths::strip_verbatim;

/// How the platform spells a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// `/home/me/x.sfr`
    Unix,
    /// `C:\Users\me\x.sfr` or `\\server\share\x.sfr`
    Windows,
}

impl Style {
    /// The style of the platform the server runs on.
    pub const HOST: Style = if cfg!(windows) {
        Style::Windows
    } else {
        Style::Unix
    };
}

/// The path that a `file://` URI names, spelled in `style`.
pub fn uri_to_path(uri: &str, style: Style) -> String {
    let Some(rest) = strip_scheme(uri) else {
        return percent_decode(uri);
    };
    // `file://host/path`, or `file:/path` without an authority.
    let (host, path) = match rest.strip_prefix("//") {
        Some(after) => match after.find('/') {
            Some(slash) => (&after[..slash], &after[slash..]),
            None => (after, ""),
        },
        None => ("", rest),
    };
    let host = percent_decode(host);
    let path = percent_decode(path);
    let local = host.is_empty() || host.eq_ignore_ascii_case("localhost");
    match style {
        Style::Unix if local => path,
        Style::Unix => format!("//{host}{path}"),
        Style::Windows if local => match drive_after_slash(&path) {
            Some((letter, "")) => format!("{letter}:\\"),
            Some((letter, rest)) => format!("{letter}:{}", rest.replace('/', "\\")),
            None => path.replace('/', "\\"),
        },
        Style::Windows => format!("\\\\{host}{}", path.replace('/', "\\")),
    }
}

/// The `file://` URI of `path`, a path spelled in `style`.
pub fn path_to_uri(path: &str, style: Style) -> String {
    let mut out = String::from("file://");
    match style {
        Style::Unix => encode(&mut out, path, false),
        Style::Windows => {
            let plain = strip_verbatim(path);
            let path = plain.as_deref().unwrap_or(path).replace('\\', "/");
            if let Some(unc) = path.strip_prefix("//") {
                // `\\server\share\x`: the server is the host.
                encode(&mut out, unc, false);
            } else {
                if !path.starts_with('/') {
                    out.push('/');
                }
                let drive = path.len() >= 2 && path.as_bytes()[1] == b':';
                encode(&mut out, &path, drive);
            }
        }
    }
    out
}

/// What follows `file:` in `uri`, in any case.
fn strip_scheme(uri: &str) -> Option<&str> {
    let scheme = uri.get(..5)?;
    scheme.eq_ignore_ascii_case("file:").then(|| &uri[5..])
}

/// The drive letter and the rest of a decoded URI path that starts with
/// `/` and a drive, as `/C:/x`, `/C:` and `/c|/x` (an old spelling of the
/// colon) do.
fn drive_after_slash(path: &str) -> Option<(char, &str)> {
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 3
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && matches!(bytes[2], b':' | b'|')
        && (bytes.len() == 3 || bytes[3] == b'/');
    drive.then(|| (bytes[1] as char, &path[3..]))
}

/// Append `path` to `out`, percent-encoding every byte that is not
/// unreserved or `/`. With `drive`, the `:` after a drive letter is kept.
fn encode(out: &mut String, path: &str, drive: bool) {
    for (i, byte) in path.bytes().enumerate() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b':' if drive && i == 1 => out.push(':'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
}

/// `%XX` escapes to bytes. Works on bytes, so malformed escapes next to
/// multi-byte characters are kept as they are rather than split.
pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let hex = |b: u8| (b as char).to_digit(16);
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if let (Some(&hi), Some(&lo)) = (bytes.get(i + 1), bytes.get(i + 2)) {
                if let (Some(hi), Some(lo)) = (hex(hi), hex(lo)) {
                    out.push((hi * 16 + lo) as u8);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use Style::{Unix, Windows};

    #[test]
    fn unix_uris_round_trip_and_bad_escapes_are_kept() {
        let path = "/tmp/my dir/ä.sfr";
        assert_eq!(path_to_uri(path, Unix), "file:///tmp/my%20dir/%C3%A4.sfr");
        assert_eq!(uri_to_path(&path_to_uri(path, Unix), Unix), path);
        assert_eq!(percent_decode("a%aé%41"), "a%aéA");
        assert_eq!(percent_decode("%4"), "%4");
        assert_eq!(
            uri_to_path("file:///tmp/a%aé%41.sfr", Unix),
            "/tmp/a%aéA.sfr"
        );
    }

    #[test]
    fn a_drive_letter_uri_is_a_windows_path() {
        assert_eq!(uri_to_path("file:///C:/x/y.sfr", Windows), r"C:\x\y.sfr");
        assert_eq!(path_to_uri(r"C:\x\y.sfr", Windows), "file:///C:/x/y.sfr");
        // VS Code's spelling: a lower-case drive and an escaped colon.
        assert_eq!(uri_to_path("file:///c%3A/x/y.sfr", Windows), r"c:\x\y.sfr");
        assert_eq!(uri_to_path("file:///C|/x/y.sfr", Windows), r"C:\x\y.sfr");
        assert_eq!(uri_to_path("file:///C:", Windows), r"C:\");
        assert_eq!(uri_to_path("file:///C:/", Windows), r"C:\");
        assert_eq!(uri_to_path("FILE:///C:/x", Windows), r"C:\x");
        assert_eq!(uri_to_path("file://localhost/C:/x", Windows), r"C:\x");
        assert_eq!(uri_to_path("file:/C:/x", Windows), r"C:\x");
    }

    #[test]
    fn windows_paths_are_percent_encoded_and_round_trip() {
        let path = r"C:\Users\Ada Lovelace\café #1\100%.sfr";
        let uri = path_to_uri(path, Windows);
        assert_eq!(
            uri,
            "file:///C:/Users/Ada%20Lovelace/caf%C3%A9%20%231/100%25.sfr"
        );
        assert_eq!(uri_to_path(&uri, Windows), path);
        // A path with `/`, as Windows also accepts, gets the same URI.
        assert_eq!(
            path_to_uri("C:/Users/x.sfr", Windows),
            "file:///C:/Users/x.sfr"
        );
        // Only a drive's colon is kept.
        assert_eq!(path_to_uri(r"C:\a:b", Windows), "file:///C:/a%3Ab");
    }

    #[test]
    fn a_share_is_the_uris_host() {
        assert_eq!(
            uri_to_path("file://server/share/x%20y.sfr", Windows),
            r"\\server\share\x y.sfr"
        );
        assert_eq!(
            path_to_uri(r"\\server\share\x y.sfr", Windows),
            "file://server/share/x%20y.sfr"
        );
        assert_eq!(
            uri_to_path("file://server/share/x.sfr", Unix),
            "//server/share/x.sfr"
        );
    }

    #[test]
    fn a_verbatim_path_loses_its_prefix_in_a_uri() {
        assert_eq!(
            path_to_uri(r"\\?\C:\x\y.sfr", Windows),
            "file:///C:/x/y.sfr"
        );
        assert_eq!(
            path_to_uri(r"\\?\UNC\server\share\y.sfr", Windows),
            "file://server/share/y.sfr"
        );
    }

    #[test]
    fn the_styles_differ_only_where_windows_needs_them_to() {
        // A Unix path with a colon or a backslash is a Unix path.
        assert_eq!(uri_to_path("file:///C:/x/y.sfr", Unix), "/C:/x/y.sfr");
        assert_eq!(path_to_uri("/C:/x", Unix), "file:///C%3A/x");
        assert_eq!(path_to_uri(r"/tmp/a\b", Unix), "file:///tmp/a%5Cb");
        assert_eq!(uri_to_path("file:///tmp/a%5Cb", Unix), r"/tmp/a\b");
        // A Windows path with no drive keeps its `\` separators.
        assert_eq!(uri_to_path("file:///x/y", Windows), r"\x\y");
        // Not a `file:` URI: decoded, as before v0.55.
        assert_eq!(
            uri_to_path("untitled:Untitled%201", Windows),
            "untitled:Untitled 1"
        );
        assert_eq!(
            uri_to_path("untitled:Untitled%201", Unix),
            "untitled:Untitled 1"
        );
    }

    #[test]
    fn the_host_style_is_the_platforms() {
        assert_eq!(Style::HOST == Windows, cfg!(windows));
    }
}
