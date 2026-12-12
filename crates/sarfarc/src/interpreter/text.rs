//! More string built-ins (v0.34). Lengths, widths, and indexes count
//! Unicode scalars, like `len`, `slice`, and `find`. An argument a built-in
//! cannot use is `SFR-E0047`.

use super::value::Value;
use super::{Rt, Vm};
use crate::ast::*;
use crate::diagnostics::{Diagnostic, ErrorId};
use crate::span::Span;

/// Longest string `repeated`, `pad_start`, `pad_end`, `pad_center`, and
/// `group_digits` build, in scalars.
pub(super) const MAX_BUILT: usize = 1_000_000;

impl Vm<'_> {
    pub(super) fn text_builtin(&mut self, which: Builtin, span: Span) -> Rt<Value> {
        let value = match which {
            Builtin::Lines => {
                let text = self.pop_str(span)?;
                strings(split_lines(&text))
            }
            Builtin::Words => {
                let text = self.pop_str(span)?;
                strings(text.split_whitespace().map(str::to_string).collect())
            }
            Builtin::PadStart | Builtin::PadEnd | Builtin::PadCenter => {
                let fill = self.pop_str(span)?;
                let width = self.pop_int(span)?;
                let text = self.pop_str(span)?;
                let mut fill_chars = fill.chars();
                let (Some(c), None) = (fill_chars.next(), fill_chars.next()) else {
                    return Err(self.bad_text_argument(
                        span,
                        format!(
                            "`{}` needs a fill of exactly one character, found {:?}",
                            which.name(),
                            fill
                        ),
                        "Pass one character to fill with, such as `\" \"` or `\"0\"`.",
                    ));
                };
                let want = usize::try_from(width).unwrap_or(0);
                if want > MAX_BUILT {
                    return Err(self.bad_text_argument(
                        span,
                        format!(
                            "`{}` pads to at most {MAX_BUILT} characters, asked for {width}",
                            which.name()
                        ),
                        "Use a smaller width.",
                    ));
                }
                let missing = want.saturating_sub(text.chars().count());
                // `pad_center` (v0.61): half in front, the rest after.
                let before = match which {
                    Builtin::PadStart => missing,
                    Builtin::PadCenter => missing / 2,
                    _ => 0,
                };
                let fill = |n: usize| std::iter::repeat_n(c, n).collect::<String>();
                Value::Str(fill(before) + &text + &fill(missing - before))
            }
            Builtin::Repeated => {
                let n = self.pop_int(span)?;
                let text = self.pop_str(span)?;
                let Ok(count) = usize::try_from(n) else {
                    return Err(self.bad_text_argument(
                        span,
                        format!("`repeated` needs a count of zero or more, found {n}"),
                        "Pass how many copies to join, zero or more.",
                    ));
                };
                let size = text.chars().count().saturating_mul(count);
                if size > MAX_BUILT {
                    return Err(self.bad_text_argument(
                        span,
                        format!(
                            "`repeated` would build {size} characters; the limit is {MAX_BUILT}"
                        ),
                        "Repeat fewer times, or build the text in parts.",
                    ));
                }
                Value::Str(text.repeat(count))
            }
            Builtin::LastFind => {
                let part = self.pop_str(span)?;
                let text = self.pop_str(span)?;
                match text.rfind(part.as_str()) {
                    Some(byte) => {
                        let index = text[..byte].chars().count();
                        let index =
                            i64::try_from(index).map_err(|_| self.overflow(span, "last_find"))?;
                        self.variant("Option.Some", vec![Value::Int(index)], span)?
                    }
                    None => self.variant("Option.None", Vec::new(), span)?,
                }
            }
            Builtin::StripPrefix | Builtin::StripSuffix => {
                let part = self.pop_str(span)?;
                let text = self.pop_str(span)?;
                let rest = if which == Builtin::StripPrefix {
                    text.strip_prefix(part.as_str())
                } else {
                    text.strip_suffix(part.as_str())
                };
                match rest {
                    Some(rest) => {
                        self.variant("Option.Some", vec![Value::Str(rest.to_string())], span)?
                    }
                    None => self.variant("Option.None", Vec::new(), span)?,
                }
            }
            Builtin::CharCode => {
                let text = self.pop_str(span)?;
                let mut chars = text.chars();
                let (Some(c), None) = (chars.next(), chars.next()) else {
                    return Err(self.bad_text_argument(
                        span,
                        format!(
                            "`char_code` needs exactly one character, found {} in {:?}",
                            text.chars().count(),
                            text
                        ),
                        "Take one character first, for example `chars(s)[0]`.",
                    ));
                };
                Value::Int(i64::from(u32::from(c)))
            }
            Builtin::FromCharCode => {
                let n = self.pop_int(span)?;
                match u32::try_from(n).ok().and_then(char::from_u32) {
                    Some(c) => Value::Str(c.to_string()),
                    None => return Err(self.bad_text_argument(
                        span,
                        format!("{n} is not the code of a Unicode character"),
                        "Pass a code from 0 to 1114111, outside 55296 to 57343 (the surrogates).",
                    )),
                }
            }
            Builtin::IsDigit | Builtin::IsAlpha | Builtin::IsSpace => {
                let text = self.pop_str(span)?;
                let test: fn(char) -> bool = match which {
                    Builtin::IsDigit => |c| c.is_ascii_digit(),
                    Builtin::IsAlpha => |c| c.is_ascii_alphabetic(),
                    _ => char::is_whitespace,
                };
                Value::Bool(!text.is_empty() && text.chars().all(test))
            }
            _ => return Err(self.internal(span, "not a text built-in")),
        };
        Ok(value)
    }

    fn bad_text_argument(&self, span: Span, message: String, fix: &str) -> Box<Diagnostic> {
        self.diag(ErrorId::InvalidArgument, span, message, Some(fix.into()))
    }
}

/// The lines of `text`: split on `\n`, each without a trailing `\r`, and
/// no empty line after a final `\n`. No text has no lines.
fn split_lines(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut parts: Vec<&str> = text.split('\n').collect();
    if text.ends_with('\n') {
        parts.pop();
    }
    parts
        .into_iter()
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
        .collect()
}

fn strings(parts: Vec<String>) -> Value {
    Value::Array(parts.into_iter().map(Value::Str).collect())
}
