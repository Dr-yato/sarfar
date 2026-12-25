//! `expr?` (v0.17). On `Option[T]` or `Result[T, E]` it yields the `T`.
//! The failure (`None` or `Err(e)`) returns from the enclosing function,
//! whose return type must carry it, or stops the program in `main`.

use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

impl Checker {
    pub(super) fn synth_try(&mut self, inner: &Expr, span: Span, expected: Option<&Type>) -> Type {
        // `x: T := from_json(text)?` (v0.77): the place names the type
        // `from_json` decodes into, through the `?`, and (v0.86) the one a
        // query of a database reads its rows into. No other call takes its
        // type from what `?` gives.
        let hint = expected
            .filter(|ty| !ty.contains_error() && (self.is_from_json(inner) || self.is_query(inner)))
            .map(|ty| Type::Enum("Result".into(), vec![ty.clone(), Type::String]));
        let ty = self.check_expr(inner, hint.as_ref());
        let (payload, failure) = match ty.referent() {
            Type::Error => return Type::Error,
            Type::Enum(name, args) if name == "Option" && args.len() == 1 => {
                (args[0].clone(), Failure::None)
            }
            Type::Enum(name, args) if name == "Result" && args.len() == 2 => {
                (args[0].clone(), Failure::Err(args[1].clone()))
            }
            other => {
                let other = other.to_string();
                self.misused_try(
                    span,
                    format!("`?` needs an `Option` or a `Result`, found `{other}`"),
                    "Use `?` on a value that may be missing or failed, such as `parse_int(s)?`."
                        .into(),
                );
                return Type::Error;
            }
        };
        // In a closure whose result type is inferred (v0.45), check against
        // what the body has given so far, or once the body is done.
        if let Some(learned) = self.inferring() {
            match learned {
                Some(ret) => self.check_try_fit(span, &failure, &ret),
                None => self.defer_try(span, failure),
            }
            return payload;
        }
        // In `main` a failure stops the program; nothing to check.
        let Some(ret) = self.current_ret.clone() else {
            return payload;
        };
        self.check_try_fit(span, &failure, &ret);
        payload
    }

    /// `?` with `failure` inside a function or closure that returns `ret`:
    /// the return type must carry the failure (`SFR-E0049`).
    pub(super) fn check_try_fit(&mut self, span: Span, failure: &Failure, ret: &Type) {
        let fits = match (failure, ret.referent()) {
            (Failure::None, Type::Enum(name, _)) => name == "Option",
            (Failure::Err(error), Type::Enum(name, args)) => {
                name == "Result" && args.len() == 2 && (args[1] == *error || args[1] == Type::Error)
            }
            _ => false,
        };
        if !fits {
            let (needs, example) = match failure {
                Failure::None => ("`Option[...]`".to_string(), "-> Option[int]".to_string()),
                Failure::Err(error) => (
                    format!("`Result[..., {error}]`"),
                    format!("-> Result[int, {error}]"),
                ),
            };
            self.misused_try(
                span,
                format!("`?` here needs the function to return {needs}, but it returns `{ret}`"),
                format!("Change the return type, for example `{example}`, or handle the value with `match` or `unwrap_or`."),
            );
        }
    }

    fn misused_try(&mut self, span: Span, message: String, fix: String) {
        self.emit(ErrorId::TryMisuse, span, message, Some(fix), None, None);
    }
}

/// What a `?` returns on failure.
pub(super) enum Failure {
    None,
    Err(Type),
}
