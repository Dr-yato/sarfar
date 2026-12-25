//! Approvals (v0.87): the types of `require_approval`, and of
//! `expect_approved` and `expect_denied`, which stand only in a test.
//!
//! The text is a literal, so a reviewer reads in the source what a person
//! will be asked, and every value in it is a name or a field of one: the
//! request shows each apart from the text, under that name, so that no value
//! can pass for the words around it.

use super::json::Use;
use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::pretty::expr_text;
use crate::span::Span;

impl Checker {
    pub(super) fn synth_approval(&mut self, which: Builtin, args: &[Expr], span: Span) -> Type {
        let name = which.name();
        if which != Builtin::RequireApproval {
            let _ = self.check_expr(&args[0], Some(&Type::String));
            if !self.in_test {
                self.emit(
                    ErrorId::ApprovalCall,
                    span,
                    format!("`{name}` gives the answer of a person in a test, and this is no test"),
                    Some(format!("Write it in the `test` block itself, before the call of the code that asks: `{name}(\"...\")`. In a program only a person answers, with `sarfar approve` (docs/approvals.md).")),
                    None,
                    None,
                );
            }
            return Type::nothing();
        }
        // The parts of the text here and not as an interpolation, whose
        // advice for a secret is a call, which has no name.
        let inside: Vec<&Expr> = match &args[0] {
            Expr::Str { parts, .. } => {
                self.record_type(&args[0], &Type::String);
                let values = parts.iter().filter_map(|part| match part {
                    StrPart::Expr(value) => Some(value),
                    StrPart::Text(_) => None,
                });
                values.collect()
            }
            text => {
                let _ = self.check_expr(text, Some(&Type::String));
                Vec::new()
            }
        };
        let first_after = inside.len();
        for (at, value) in inside.into_iter().chain(&args[1..]).enumerate() {
            self.allow_borrow = at >= first_after;
            let ty = self.check_expr(value, None);
            self.allow_borrow = false;
            if self.holds_secret(&ty) {
                let text = expr_text(value);
                self.emit(
                    ErrorId::SecretShown,
                    value.span(),
                    format!("`require_approval` would show `{text}`, a secret, to the person who is asked, and keep it in a file"),
                    Some(format!("Say what the person needs to tell it from others, under a name of its own: `shown := mask({text}, 4)` on the line before, and `{{shown}}` in the text. `redact({text})` shows nothing of it.")),
                    Some("a value without a secret".into()),
                    Some(ty.to_string()),
                );
            }
        }
        let Some(values) = approval_values(args) else {
            self.unnamed(args);
            return Type::nothing();
        };
        for (_, value) in values {
            let at = value.span();
            self.json.remove(&at);
            let ty = self.types_by_span.get(&at).map(Type::referent).cloned();
            let Some(ty) = ty.filter(|ty| !ty.contains_error() && !self.holds_secret(ty)) else {
                continue;
            };
            if let Some((codec, _)) = self.json_codec(&ty, at, Use::Encode) {
                self.json.insert(at, codec);
            }
        }
        Type::nothing()
    }

    /// `SFR-E0130`: the text is no literal, or a value has no name.
    fn unnamed(&mut self, args: &[Expr]) {
        let Expr::Str { parts, .. } = &args[0] else {
            self.emit(
                ErrorId::ApprovalCall,
                args[0].span(),
                "the text of `require_approval` must be written out in the call".to_string(),
                Some("Write what the person is asked as one literal, with the values in it: `require_approval(\"Pay {total} to {vendor}\")`. So a reviewer reads in the source what will be asked.".into()),
                None,
                None,
            );
            return;
        };
        let inside = parts.iter().filter_map(|part| match part {
            StrPart::Expr(value) => Some(value),
            StrPart::Text(_) => None,
        });
        if let Some(value) = inside.chain(&args[1..]).find(|value| !has_a_name(value)) {
            let written = expr_text(value);
            self.emit(
                ErrorId::ApprovalCall,
                value.span(),
                format!("`{written}` has no name for the person who is asked"),
                Some(format!("Bind it first, under a name that says what it is, and use the name: `total := {written}` and then `{{total}}`. The request lists every value by its name.")),
                None,
                None,
            );
        }
    }

    /// One of the three where a value is expected.
    pub(super) fn approval_as_value(&mut self, which: Builtin, span: Span) {
        let name = which.name();
        self.emit(
            ErrorId::NotAFunction,
            span,
            format!("`{name}` cannot be used as a value"),
            Some(format!("Call it where the step is, with the text written out: `{name}(\"...\")`. In a value, nobody who reads the program would see what a person is asked.")),
            None,
            Some("built-in function".into()),
        );
    }
}
