//! `l.paid.unwrap_or(zero)` on a borrowed or stored `Option` (v0.81
//!).
//!
//! `unwrap_or`, `unwrap_or_else`, and `expect` of `Option` and `Result`,
//! and `ok` of `Result`, take `self` whole. On a place that cannot be moved
//! out of, a field, an element, or a borrow, that was `SFR-E0029` or
//! `SFR-E0034` even where everything inside is of a copied type, such as
//! `paid: Option[money[EUR]]`, and reading the payload itself would have
//! been fine. There the call reads the place: it gets a copy, as if
//! `clone(l.paid)` had been written, and the place keeps its value.
//!
//! A payload that moves (`Option[[int]]`), and a function value, which a
//! contract clause must see, still need the written `clone`. An owned
//! local is moved into the call as before.

use super::{Checker, Type};
use crate::ast::*;

/// The prelude's methods that take their `Option` or `Result` whole.
const TAKING: [&str; 7] = [
    "Option.unwrap_or",
    "Option.unwrap_or_else",
    "Option.expect",
    "Result.unwrap_or",
    "Result.unwrap_or_else",
    "Result.expect",
    "Result.ok",
];

impl Checker {
    /// Note that the first argument of the call `callee(args)`, already
    /// checked, is read and not taken, when it is.
    pub(super) fn note_option_read(&mut self, callee: &str, args: &[Expr]) {
        if !TAKING.contains(&callee) {
            return;
        }
        let Some(place) = args.first() else {
            return;
        };
        let Some((root, _, _)) = place_parts(place) else {
            return;
        };
        // A closure is checked again once its types are known.
        self.read_options.remove(&place.span());
        let Some(binding) = self.lookup_quiet(root) else {
            return;
        };
        if matches!(place, Expr::Name { .. }) && !binding.ty.is_ref() {
            return;
        }
        let copied = match self.types_by_span.get(&place.span()).map(Type::referent) {
            Some(Type::Enum(name, parts)) if name == "Option" || name == "Result" => parts
                .iter()
                .all(|ty| ty.is_copy() && !matches!(ty, Type::Fn(..))),
            _ => false,
        };
        if copied {
            self.read_options.insert(place.span());
        }
    }
}
