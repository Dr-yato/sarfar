//! Where variables live (v0.83).
//!
//! Until v0.82 a block scope was a table from names to values, and every
//! read, write, and loan of a variable looked its name up while the program
//! ran. Now [`super::compile`] decides where a variable lives: each function
//! numbers its variables, a block's after those of the blocks around it, and
//! an op holds the number. A block that ends gives its numbers back, so the
//! next block uses them again.
//!
//! The memory count of the program (`budget`) is a fixed model, stated in
//! `docs/security.md`, and does not follow the interpreter's own data: a
//! scope still counts as the table it was, so a program stops at the same
//! operation under the same `--max-memory` as before. [`table_room`] is the
//! room that table had.

use std::collections::HashMap;
use std::rc::Rc;

use super::value::Value;

/// A variable, as an op names it: where it lives, and its name's number, for
/// messages and for the memory count.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Var {
    /// The position in the frame, or, with [`Var::GLOBAL`] set, among the
    /// constants, which every frame sees.
    pub(super) at: u32,
    pub(super) name: u32,
}

impl Var {
    pub(super) const GLOBAL: u32 = 1 << 31;

    /// A name that nothing in scope binds. The checker refuses such a
    /// program, so no op is known to hold one: at run time it is an
    /// internal error that names the variable.
    pub(super) fn unknown(name: u32) -> Var {
        Var { at: u32::MAX, name }
    }

    /// The position in `Vm::slots`, for a frame whose slots begin at `base`.
    #[inline(always)]
    pub(super) fn slot(self, base: usize) -> usize {
        if self.at & Var::GLOBAL == 0 {
            base + self.at as usize
        } else {
            (self.at & !Var::GLOBAL) as usize
        }
    }
}

/// Every name a variable of the program has, each once.
#[derive(Default)]
pub(super) struct Names {
    ids: HashMap<Rc<str>, u32>,
    list: Vec<Rc<str>>,
}

impl Names {
    pub(super) fn id(&mut self, name: &str) -> u32 {
        if let Some(&id) = self.ids.get(name) {
            return id;
        }
        let id = self.list.len() as u32;
        let name: Rc<str> = name.into();
        self.ids.insert(Rc::clone(&name), id);
        self.list.push(name);
        id
    }

    pub(super) fn into_list(self) -> Vec<Rc<str>> {
        self.list
    }
}

/// One variable while the program runs.
pub(super) struct Slot {
    /// `None` once the value was moved out.
    pub(super) value: Option<Value>,
    pub(super) name: u32,
    pub(super) mutable: bool,
    /// Not bound yet, though a variable after it is: a `match` pattern may
    /// bind its names in another order than an alternative that failed.
    pub(super) bound: bool,
}

impl Slot {
    pub(super) fn unbound() -> Slot {
        Slot {
            value: None,
            name: 0,
            mutable: false,
            bound: false,
        }
    }
}

/// A block that is running: where its variables begin, and how many it has
/// bound so far.
#[derive(Clone, Copy)]
pub(super) struct Scope {
    pub(super) start: usize,
    pub(super) bound: usize,
}

/// The room a scope with `bound` variables is counted to have: that of the
/// hash table it was until v0.82, which doubled as it filled.
pub(super) fn table_room(bound: usize) -> usize {
    match bound {
        0 => 0,
        1..=3 => 3,
        4..=7 => 7,
        _ => (bound * 8 / 7).next_power_of_two().max(16) / 8 * 7,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers a `HashMap` of names and values had, which the memory
    /// limits and audit logs of earlier versions rest on.
    #[test]
    fn a_scope_is_counted_as_the_table_it_was() {
        let steps = [
            (0, 0),
            (1, 3),
            (4, 7),
            (8, 14),
            (15, 28),
            (29, 56),
            (57, 112),
            (113, 224),
            (225, 448),
            (449, 896),
            (897, 1792),
            (1793, 3584),
            (3585, 7168),
        ];
        for pair in steps.windows(2) {
            let ((from, room), (to, _)) = (pair[0], pair[1]);
            for bound in from..to {
                assert_eq!(table_room(bound), room, "{bound} variables");
            }
        }
    }
}
