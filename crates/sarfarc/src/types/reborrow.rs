//! Passing a `&mut` borrow on to a built-in (v0.81).
//!
//! `push(rows, v)` where `rows` already is a `&mut [T]`, a parameter, a
//! borrow local, or the variable of a loop over `&mut`, means
//! `push(&mut rows, v)`: the caller, or the line that made the borrow,
//! wrote the `&mut`, so nothing changes without one having been written.
//! It holds for the built-ins that change an array (`push`, `pop`, `sort`,
//! `reverse`) and for the prelude's `sort_by`; the methods of maps and sets
//! lend their receiver anyway. The argument is checked, and rewritten for
//! the move checker and the interpreter, as the written `&mut rows`, so
//! every rule about loans holds unchanged. An owned `mut` value still needs
//! its `&mut`, and so does an argument of a function of the program.

use super::{Checker, Type};
use crate::ast::*;

impl Checker {
    /// `arg` as `&mut arg`, when it is the name of a `&mut` borrow written
    /// for a parameter that a built-in takes as `&mut`.
    pub(super) fn reborrowed(&mut self, arg: &Expr) -> Option<Expr> {
        let Expr::Name { name, span } = arg else {
            return None;
        };
        // A closure is checked again once its types are known.
        self.reborrows.remove(span);
        if !matches!(self.lookup_quiet(name)?.ty, Type::RefMut(_)) {
            return None;
        }
        self.reborrows.insert(*span);
        Some(Expr::Borrow {
            mutable: true,
            expr: Box::new(arg.clone()),
            span: *span,
        })
    }
}
