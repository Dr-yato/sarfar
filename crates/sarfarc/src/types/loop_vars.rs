//! What a fix can say when the body of a `for` loop writes a name the loop
//! binds (v0.54). Such a name can never be declared `mut`, so `SFR-E0012`'s
//! usual fix does not apply: the element can be changed in place by
//! looping over `&mut`, when the loop goes over a place that can be lent
//! so, or a copy can be changed in a `mut` local. The same holds for
//! `SFR-E0033` on the element of a loop over `&`. After `SFR-E0043`, a loop
//! over `&mut` that takes its elements apart, writing a part is not
//! reported again.

use std::collections::HashMap;

use super::Checker;
use crate::ast::*;
use crate::span::Span;

/// A name a `for` loop binds, by the span that declares it.
#[derive(Debug, Clone)]
pub(super) struct LoopVar {
    /// The loop that changes the element in place instead, when the loop
    /// goes over an array or a map's values in a place that `&mut` can lend.
    in_place: Option<InPlace>,
    /// A map's key, which never changes in place.
    key: bool,
    /// An error about the loop's whole pattern was reported (`SFR-E0043`).
    silent: bool,
}

#[derive(Debug, Clone)]
struct InPlace {
    /// What the elements are: `xs`, or the values of `m`.
    what: String,
    /// The loop to write: `for x in &mut xs`.
    header: String,
    /// For a part of an element: how to write it, `p.1 = ...`.
    write: Option<String>,
    /// The name to declare `mut` before it can be lent so.
    declare: Option<String>,
}

/// The parts of a `for` loop that say what its names are.
pub(super) struct LoopHead<'a> {
    pub(super) name: &'a str,
    pub(super) name_span: Span,
    pub(super) index: Option<&'a (String, Span)>,
    pub(super) pattern: Option<&'a Pattern>,
    /// What the loop goes over, as written, `&` or `&mut` included.
    pub(super) iter: &'a Expr,
    /// Its type, through a borrow; `None` for a range.
    pub(super) over: Option<&'a Type>,
    /// An error about the whole pattern was reported.
    pub(super) pattern_reported: bool,
}

/// The names of a tuple or struct pattern, each with the path to its
/// part: `.1.0`, `.x`.
fn part_paths(pattern: &Pattern, path: &str, out: &mut Vec<(Span, String)>) {
    match pattern {
        Pattern::Name { span, .. } => out.push((*span, path.to_string())),
        Pattern::Tuple { elems, .. } => {
            for (i, elem) in elems.iter().enumerate() {
                part_paths(elem, &format!("{path}.{i}"), out);
            }
        }
        // A struct or variant pattern (v0.66): its fields by name.
        Pattern::Fields { fields, .. } => {
            for binding in fields {
                part_paths(&binding.pattern, &format!("{path}.{}", binding.field), out);
            }
        }
        Pattern::At {
            name_span, pattern, ..
        } => {
            out.push((*name_span, path.to_string()));
            part_paths(pattern, path, out);
        }
        _ => {}
    }
}

/// `xs`, `self.items`, or `grid[0]`: a place `&mut` could lend.
fn place_root(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Name { name, .. } => Some(name),
        Expr::Field { recv, .. } | Expr::Index { recv, .. } => place_root(recv),
        _ => None,
    }
}

impl Checker {
    /// Record what the names of the loop `head` are.
    pub(super) fn note_loop(&mut self, head: LoopHead) {
        let iter = match head.iter {
            Expr::Borrow { expr, .. } => expr.as_ref(),
            other => other,
        };
        let is_map = matches!(head.over, Some(Type::Map(..)));
        let is_array = matches!(head.over, Some(Type::Array(_)));
        // Where `&mut` can lend the elements from, and whether its root
        // must be declared `mut` first. Through a `&` borrow it cannot.
        let lendable = place_root(iter).and_then(|root| {
            let binding = self.lookup(root)?;
            match binding.ty {
                Type::RefMut(_) => Some(None),
                Type::Ref(_) => None,
                _ if binding.mutable => Some(None),
                _ => Some(Some(root.to_string())),
            }
        });
        let place = crate::pretty::expr_text(iter);
        let elements = is_array || (is_map && head.index.is_some());
        let in_place = |header: String, write: Option<String>| {
            let declare = lendable.clone()?;
            elements.then(|| InPlace {
                what: if is_map {
                    format!("the values of `{place}`")
                } else {
                    format!("the elements of `{place}`")
                },
                header,
                write,
                declare,
            })
        };
        let mut vars = HashMap::new();
        // A position or a key: never in place.
        if let Some((_, span)) = head.index {
            vars.insert(
                *span,
                LoopVar {
                    in_place: None,
                    key: is_map,
                    silent: false,
                },
            );
        }
        let lead = head
            .index
            .map(|(index, _)| format!("{index}, "))
            .unwrap_or_default();
        match head.pattern {
            None => {
                vars.insert(
                    head.name_span,
                    LoopVar {
                        in_place: in_place(
                            format!("for {lead}{} in &mut {place}", head.name),
                            None,
                        ),
                        key: is_map && head.index.is_none(),
                        silent: false,
                    },
                );
            }
            Some(pattern) => {
                let whole = if is_map { "value" } else { "p" };
                let mut parts = Vec::new();
                part_paths(pattern, "", &mut parts);
                for (span, path) in parts {
                    vars.insert(
                        span,
                        LoopVar {
                            in_place: in_place(
                                format!("for {lead}{whole} in &mut {place}"),
                                Some(format!("{whole}{path} = ...")),
                            ),
                            key: false,
                            silent: head.pattern_reported,
                        },
                    );
                }
            }
        }
        self.loop_vars.extend(vars);
    }

    /// `SFR-E0012`'s fix for a loop variable, declared at `declared`, or
    /// `None` when `declared` is not one. `Some("")` when nothing is to be
    /// reported, after `SFR-E0043`.
    pub(super) fn loop_var_fix(&self, name: &str, declared: Span) -> Option<String> {
        let var = self.loop_vars.get(&declared)?;
        if var.silent {
            return Some(String::new());
        }
        let copy = format!(
            "copy it into a `mut` local first, `mut {} := {name}`, and assign to that",
            self.fresh_name(name)
        );
        let head = format!("`{name}` is a loop variable, which cannot be declared `mut`.");
        Some(match &var.in_place {
            Some(place) => format!(
                "{head} To change {} in place, loop with `{}`{}{}; to change only this copy, {copy}.",
                place.what,
                place.header,
                place
                    .write
                    .as_ref()
                    .map(|w| format!(" and write `{w}`"))
                    .unwrap_or_default(),
                place
                    .declare
                    .as_ref()
                    .map(|root| format!(" (declare `{root}` with `mut`)"))
                    .unwrap_or_default(),
            ),
            None if var.key => format!(
                "{head} A map's keys cannot change in place: {copy}."
            ),
            None => {
                let mut copy = copy;
                copy[..1].make_ascii_uppercase();
                format!("{head} {copy}.")
            }
        })
    }

    /// `SFR-E0033`'s fix for the element of a loop over `&`, or `None`.
    pub(super) fn loop_borrow_fix(&self, name: &str, declared: Span) -> Option<String> {
        let place = self.loop_vars.get(&declared)?.in_place.as_ref()?;
        Some(format!(
            "`{name}` is a loop variable that only reads {}. To change them in place, loop with `{}`{}; or work on `clone({name})`.",
            place.what,
            place.header,
            place
                .declare
                .as_ref()
                .map(|root| format!(" (declare `{root}` with `mut`)"))
                .unwrap_or_default(),
        ))
    }

    /// `SFR-E0033`'s fix for the variable of a loop over something that
    /// cannot be lent as `&mut`, a `&T` parameter or a borrow of one
    /// (v0.72): a copy to change. `None` when `declared` is no loop
    /// variable.
    pub(super) fn loop_copy_fix(&self, name: &str, declared: Span) -> Option<String> {
        self.loop_vars.get(&declared)?;
        Some(format!(
            "`{name}` is a loop variable that only reads what the loop borrows, which cannot be lent as `&mut` here. Change a copy instead: `mut {} := clone({name})`.",
            self.fresh_name(name)
        ))
    }

    /// `name2`, `name3`, ...: the first that names nothing in scope.
    pub(super) fn fresh_name(&self, name: &str) -> String {
        (2..)
            .map(|n| format!("{name}{n}"))
            .find(|candidate| {
                !self
                    .scopes
                    .iter()
                    .any(|scope| scope.contains_key(candidate))
                    && !self.functions.contains_key(candidate)
                    && !self.consts.contains_key(candidate)
            })
            .unwrap_or_else(|| format!("{name}2"))
    }
}
