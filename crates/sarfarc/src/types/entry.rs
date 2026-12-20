//! `@entry` (v0.78): the functions a host may call with JSON
//! arguments, `sarfar call` and the `sarfar_call` tool. The checker
//! looks at every mark, in every file, so a library checks the same
//! alone and imported: a function a host calls takes and returns only
//! data JSON carries, takes nothing it could change in the caller, is
//! not generic, and returns no secret. What it records for each mark
//! ([`crate::entry::EntrySig`]) is what a call decodes and encodes, and
//! what `sarfar_entries` describes, so the two cannot differ.

use super::json::Use;
use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::entry::{EntryParam, EntrySig};

impl Checker {
    /// Check the `@entry` mark of `func`, whose parameters have the
    /// resolved types `params` and whose result has the type `ret`, and
    /// record what a call reads and writes.
    pub(super) fn check_entry(&mut self, func: &Function, params: &[Type], ret: &Type) {
        let Some(mark) = func.entry else {
            return;
        };
        let name = &func.name;
        if !func.type_params.is_empty() {
            // The parameters with each type parameter as a hole to fill.
            let holes = |ty: &Type| {
                let mut text = ty.to_string();
                for (param, _) in &func.type_params {
                    text = replace_word(&text, param, "<type>");
                }
                text
            };
            let typed: Vec<String> = func
                .params
                .iter()
                .map(|p| format!("{}: {}", p.name, holes(&p.ty)))
                .collect();
            let ret = if func.ret.is_nothing() {
                String::new()
            } else {
                format!(" -> {}", holes(&func.ret))
            };
            let names: Vec<&str> = func.params.iter().map(|p| p.name.as_str()).collect();
            self.emit(
                ErrorId::EntryMark,
                mark,
                format!("`@entry` cannot mark the generic function `{name}`"),
                Some(format!("A host passes JSON, which does not say what type it holds, so an entry has its types written out. Remove `@entry` here, and write it on its own line before a function that calls this one with the types written in, `{name}_entry({}){ret} {{ return {name}({}) }}`.", typed.join(", "), names.join(", "))),
                None,
                None,
            );
            return;
        }
        let mut sig = EntrySig {
            name: name.clone(),
            name_span: func.name_span,
            mark,
            params: Vec::new(),
            result: None,
            returns_result: false,
            contracts: func.contracts.iter().map(Contract::text).collect(),
            signature: String::new(),
        };
        let mut usable = true;
        for (param, ty) in func.params.iter().zip(params) {
            if ty.contains_error() {
                usable = false;
                continue;
            }
            if let Type::RefMut(inner) = ty {
                self.emit(
                    ErrorId::EntryMark,
                    param.span,
                    format!("the entry `{name}` cannot take `{}: &mut {inner}`: a host's JSON is not a place the function can change", param.name),
                    Some(format!("Take the value and return what changed: `{}: {inner}` here, and `-> {inner}` (or a struct that holds it with the other results) as the result, so the host reads the new value in the JSON that comes back.", param.name)),
                    None,
                    Some(ty.to_string()),
                );
                usable = false;
                continue;
            }
            // A `&T` parameter is read as a `T` and lent to the call.
            let decoded = ty.referent().clone();
            let Some((codec, _)) = self.json_codec(&decoded, param.span, Use::Decode) else {
                usable = false;
                continue;
            };
            let optional =
                matches!(&decoded, Type::Enum(n, args) if n == "Option" && args.len() == 1);
            sig.params.push(EntryParam {
                name: param.name.clone(),
                ty: decoded.to_string(),
                lent: ty.is_ref(),
                optional,
                codec,
            });
        }
        if !ret.is_nothing() && !ret.contains_error() {
            let written = ret.referent().clone();
            if self.holds_secret(&written) {
                let reveal = "If the host must have the secret itself, return the plain value, `reveal(...)` of it, in a file that declares `@allow(reveal)` at its top, where a reviewer reads it.";
                let plain = match &written {
                    Type::Struct(owner, args) if args.is_empty() => {
                        let secret: Vec<String> = self
                            .structs
                            .get(owner)
                            .map(|fields| {
                                fields
                                    .iter()
                                    .filter(|(_, ty)| self.holds_secret(ty))
                                    .map(|(field, _)| field.clone())
                                    .collect()
                            })
                            .unwrap_or_default();
                        let removed: Vec<&str> = secret.iter().map(String::as_str).collect();
                        self.plain_struct(owner, declared_name(owner), &removed)
                            .map(|plain| (plain, secret.join("`, `")))
                    }
                    _ => None,
                };
                let fix = match plain {
                    Some((plain, secret)) => {
                        let mut fix = format!("JSON text is plain, so an entry never returns a secret. Return the value without `{secret}`: declare `{}`, write `-> {}` as the result type, and return `{}({})` where the body returned `value`.", plain.decl, plain.name, plain.name, plain.copied("value"));
                        if !plain.left_out.is_empty() {
                            fix.push_str(&format!(" `{}` leaves out {}, which reads a secret.", plain.name, plain.rules_left_out()));
                        }
                        format!("{fix} {reveal}")
                    }
                    None => format!("JSON text is plain, so an entry never returns a secret. Return a type that holds none: for each struct that holds one, a struct without that field. {reveal}"),
                };
                self.emit(
                    ErrorId::SecretShown,
                    func.name_span,
                    format!("the entry `{name}` would return `{written}`, which holds a secret: a call writes its result as JSON text for the host"),
                    Some(fix),
                    Some("a result without a secret".into()),
                    Some(written.to_string()),
                );
                usable = false;
            } else if let Some((codec, _)) = self.json_codec(&written, func.name_span, Use::Encode)
            {
                sig.returns_result =
                    matches!(&written, Type::Enum(n, args) if n == "Result" && args.len() == 2);
                sig.result = Some((written.to_string(), codec));
            } else {
                usable = false;
            }
        }
        if usable {
            sig.signature = crate::navigation::function_signature(func);
            self.entries.push(sig);
        }
    }
}

/// `text` with every whole word `word` replaced by `with`.
fn replace_word(text: &str, word: &str, with: &str) -> String {
    let mut out = String::new();
    let mut current = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() || c == '_' {
            current.push(c);
            continue;
        }
        out.push_str(if current == word { with } else { &current });
        current.clear();
        out.push(c);
    }
    out.push_str(if current == word { with } else { &current });
    out
}
