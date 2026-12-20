//! Secret values while the program runs (v0.76): `secret`, `reveal`,
//! `mask`, and `redact`, and the net under the type checker's rule.
//!
//! The checker refuses every place a value it knows holds a secret would
//! be shown (`SFR-E0117`). A type parameter or a `dyn` can hide that a
//! value holds one, so every way the program writes a value as text,
//! `echo`, `print`, `to_string`, and interpolation, looks at the value
//! itself and stops the program here, before any byte of it is written.
//! Everything else the interpreter renders, its messages and `redact`,
//! writes a secret as `<secret>` (`value::SECRET_MARK`).

use super::value::{display_value, holds_secret, Value};
use super::{Rt, Vm};
use crate::ast::*;
use crate::diagnostics::{Diagnostic, ErrorId};
use crate::span::Span;

/// What `mask` writes for the characters it hides: always four, so the
/// result does not tell the length of the secret.
pub(crate) const MASK_FILL: &str = "****";

impl Vm<'_> {
    /// `value` as `what` writes it for the program: `echo`, `print`,
    /// `to_string`, or interpolation. A value that holds a secret stops
    /// the program with `SFR-E0117`, and nothing of it is written.
    pub(super) fn shown(&self, value: &Value, what: &str, span: Span) -> Rt<String> {
        if holds_secret(value) {
            return Err(self.secret_shown(what, span));
        }
        Ok(display_value(value))
    }

    /// `SFR-E0117` while the program runs: a value that holds a secret
    /// reached `what` where the type checker could not see it, through a
    /// type parameter or a `dyn`.
    pub(super) fn secret_shown(&self, what: &str, span: Span) -> Box<Diagnostic> {
        let at = self.user_span(span);
        self.diag(
            ErrorId::SecretShown,
            at,
            format!("{what} would show a secret value: the value holds a `secret[...]`"),
            Some(format!("The value reached {what} through a type parameter or a `dyn`, where the checker cannot see the secret in it. Show it with `redact(v)`, which writes each secret as `<secret>`, or `mask(s, 4)` for one `secret[string]`, where its type is known; or take it out with `reveal(s)` in a file that declares `@allow(reveal)`.")),
        )
    }

    /// `secret`, `reveal`, `mask`, and `redact` (v0.76). `env_secret` is
    /// an I/O built-in (`io.rs`).
    pub(super) fn secret_builtin(&mut self, which: Builtin, span: Span) -> Rt<Value> {
        match which {
            Builtin::Secret => {
                let value = self.pop(span)?;
                Ok(Value::Secret(Box::new(value)))
            }
            Builtin::Reveal => match self.pop(span)? {
                Value::Secret(inner) => Ok(*inner),
                _ => Err(self.internal(span, "reveal of a value that is not secret")),
            },
            Builtin::Redact => {
                let value = self.pop(span)?;
                Ok(Value::Str(display_value(&value)))
            }
            // `mask(s, keep)`, with `s` as written after it (compile.rs).
            // A `secret[int]` is masked by its digits: the sign is not
            // shown, and not counted, so at most half of the digits show.
            Builtin::Mask => {
                let written = self.pop_str(span)?;
                let keep = self.pop_int(span)?;
                let text = match self.pop(span)? {
                    Value::Secret(inner) => match *inner {
                        Value::Str(text) => text,
                        Value::Int(n) => n.unsigned_abs().to_string(),
                        _ => return Err(self.internal(span, "mask of a secret that is not text")),
                    },
                    _ => return Err(self.internal(span, "mask of a value that is not secret")),
                };
                let chars: Vec<char> = text.chars().collect();
                let fits = usize::try_from(keep)
                    .ok()
                    .filter(|keep| keep.saturating_mul(2) <= chars.len());
                let Some(keep) = fits else {
                    let at = self.user_span(span);
                    return Err(self.diag(
                        ErrorId::MaskTooMuch,
                        at,
                        format!("`mask` cannot keep {keep} characters of `{written}`: it keeps none below 0, and at most half of a value, and this value is too short"),
                        Some(format!("Write `redact({written})` in place of this call: it shows `<secret>` for any value. The value's length is not shown.")),
                    ));
                };
                let tail: String = chars[chars.len() - keep..].iter().collect();
                Ok(Value::Str(format!("{MASK_FILL}{tail}")))
            }
            _ => Err(self.internal(span, "not a secret built-in")),
        }
    }
}
