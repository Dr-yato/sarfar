//! Texts that grow in place (v0.93).
//!
//! `out = out + line` copies `out` onto the stack, adds to the copy, and drops
//! the text that the variable had: a program that builds a text line by line
//! copies all of it for each line. Nothing looks at the variable between those
//! two ops, so its text may as well be moved to the stack, added to there, and
//! moved back ([`find`] says where).
//!
//! In a run that counts, the variable and the copy are both there until the
//! assignment, and the copy has no more room than it needs until something is
//! added. [`Absent`] is what the memory count has to add for the one that was
//! never made, and what the text gets when it goes back to its variable is the
//! room that the ops would have given it. Any op that has no fast path here
//! finds everything as the ops leave it ([`Vm::bring_back`]).

use std::collections::HashSet;

use super::budget::{text_held, VALUE_BYTES};
use super::flat::{effect, Kind};
use super::hot::Hot;
use super::ops::Op;
use super::reads::Read;
use super::slots::Var;
use super::value::Value;
use super::Vm;
use crate::ast::BinOp;

/// A text on the operand stack that is a variable's, where the ops have a copy
/// of it, in a run that counts.
pub(super) struct Absent {
    /// The variable's place.
    slot: usize,
    /// Where the bytes of the text are: no other value has them there.
    bytes: usize,
    /// How long the variable's text is, and its room.
    len: usize,
    room: usize,
    /// The room of the copy.
    copied: usize,
    /// How long the text on the stack is now, and its room.
    now: (usize, usize),
}

/// What a text of `len` bytes in a block of `room` holds.
fn held(len: usize, room: usize) -> u64 {
    if len == 0 {
        room as u64
    } else {
        room as u64 + super::budget::BLOCK_BYTES
    }
}

impl Absent {
    /// What the memory count adds: the variable's text, and the room of the
    /// copy, less that of the text that is there.
    fn missing(&self) -> u64 {
        let (len, room) = self.now;
        (VALUE_BYTES + held(self.len, self.room) + held(len, self.copied))
            .saturating_sub(held(len, room))
    }
}

/// The room of a text with room for `room` when it has `len` bytes after an
/// addition.
pub(super) fn grown(room: usize, len: usize) -> usize {
    if len <= room {
        room
    } else {
        (2 * room).max(len).max(8)
    }
}

/// What is added to a text.
pub(super) enum More<'r> {
    Text(&'r str),
    /// The text of a variable, which the ops copy.
    Variable(u32),
    /// The second argument of a read.
    Argument(&'r Read),
}

/// How many ops after the one that reads a variable are looked through for
/// the one that assigns it.
const FAR: usize = 64;

/// The fast paths for `code`: for a run that counts nothing, and for one that
/// counts.
pub(super) fn find(code: &[Op], kinds: &[(u32, Kind)], free: &mut [Hot], charged: &mut [Hot]) {
    let mut targets: Option<HashSet<usize>> = None;
    for (at, op) in code.iter().enumerate() {
        let Op::Load {
            var, take: false, ..
        } = op
        else {
            continue;
        };
        if var.at & Var::GLOBAL != 0 || kinds.iter().any(|(ip, _)| *ip as usize == at) {
            continue;
        }
        // `"{out}{line}"` begins with an empty text.
        let shown = matches!(
            (at.checked_sub(1).map(|i| &code[i]), code.get(at + 1..at + 3)),
            (Some(Op::Str(empty)), Some([Op::Stringify { .. }, Op::Concat { .. }]))
                if empty.is_empty()
        );
        let from = if shown { at + 3 } else { at + 1 };
        let Some((end, returns)) = assigned(code, kinds, var.at, from) else {
            continue;
        };
        let targets = targets.get_or_insert_with(|| code.iter().filter_map(target).collect());
        let first = if shown { at - 1 } else { at };
        if (first + 1..=end).any(|ip| targets.contains(&ip)) {
            continue;
        }
        if shown {
            free[first] = Hot::TakeShown(var.at, !returns);
            continue;
        }
        free[at] = Hot::TakeText(var.at, !returns);
        // A `return` would leave what is counted behind.
        if !returns {
            charged[at] = Hot::TakeText(var.at, false);
            charged[end] = Hot::PutText(var.at);
        }
    }
}

/// The op that assigns the variable at `at` what became of the text on top of
/// the stack at `from`, when that is only added to on the way, and nothing
/// else can look at the variable; and whether the function may return before.
fn assigned(code: &[Op], kinds: &[(u32, Kind)], at: u32, from: usize) -> Option<(usize, bool)> {
    // How many operands are on the stack, that one and those above it.
    let mut depth = 1usize;
    let mut returns = false;
    let mut added = false;
    for (ip, op) in code.iter().enumerate().skip(from).take(FAR) {
        let (pops, pushes) = match op {
            Op::Assign { var, .. } => {
                return (var.at == at && depth == 1 && added).then_some((ip, returns));
            }
            Op::Load { var, .. } | Op::Borrow { var, .. } | Op::ReadPlace { var, .. }
                if var.at == at =>
            {
                return None
            }
            Op::Call { argc, .. } => (*argc, 1),
            Op::CallValue { argc, .. } => (argc + 1, 1),
            Op::MakeArray(count) | Op::MakeTuple(count) => (*count, 1),
            Op::PlaceAssign { .. } | Op::JumpIfFalse { .. } | Op::JumpIfTrue { .. } => return None,
            Op::Try { .. } => {
                returns = true;
                (1, 1)
            }
            op => effect(op)?,
        };
        if pops >= depth {
            // It takes the text: to add to it.
            let adds = match op {
                Op::Concat { .. } => true,
                Op::Binary { op: BinOp::Add, .. } => {
                    !kinds.iter().any(|(at, _)| *at as usize == ip)
                }
                _ => false,
            };
            if !adds || depth != 2 {
                return None;
            }
            added = true;
        }
        depth = depth.checked_sub(pops)? + pushes;
    }
    None
}

/// Where an op may jump.
fn target(op: &Op) -> Option<usize> {
    match op {
        Op::Jump(target)
        | Op::JumpIfFalse { target, .. }
        | Op::JumpIfTrue { target, .. }
        | Op::For { after: target, .. }
        | Op::ForRange { after: target, .. }
        | Op::Repeat { after: target, .. }
        | Op::RepeatNext { body: target, .. }
        | Op::ForNext { body: target }
        | Op::JsonNeeds { target, .. } => Some(*target),
        _ => None,
    }
}

impl Vm<'_> {
    /// Put the text of the variable at `at` on the stack, where the ops put a
    /// copy: `false`, and nothing is done, when it has none of its own.
    /// `lent`: also that of the variable that it lends.
    pub(super) fn take_text(&mut self, at: u32, lent: bool) -> bool {
        let at = self.at(at);
        let slot = match self.slots.get_mut(at) {
            Some(slot) if slot.bound => slot,
            _ => return false,
        };
        let text = match &mut slot.value {
            Some(Value::Str(_)) if slot.mutable => slot.value.take(),
            Some(Value::Ref { slot, path, .. }) if lent => {
                let (slot, path) = (*slot, path.shared());
                match self.value_at_mut(slot, &path) {
                    Some(text @ Value::Str(_)) => {
                        Some(std::mem::replace(text, Value::Str(String::new())))
                    }
                    _ => return false,
                }
            }
            _ => return false,
        };
        self.stack.extend(text);
        true
    }

    /// The same in a run that counts.
    pub(super) fn take_counted(&mut self, at: u32) -> bool {
        let at = self.at(at);
        let steps = match self.slots.get(at) {
            Some(slot) if slot.bound && slot.mutable => match &slot.value {
                // One without a block could not be told from another.
                Some(Value::Str(text)) if !text.is_empty() => 1 + self.text_steps(text),
                _ => return false,
            },
            _ => return false,
        };
        let Some(Value::Str(text)) = &self.slots[at].value else {
            return false;
        };
        let (len, room) = (text.len(), text.capacity());
        if self.budget.on && self.stack.len() == self.stack.capacity()
            || self.steps + steps >= self.max_steps
            || self.budget.due(held(len, len))
        {
            return false;
        }
        if self.budget.on {
            self.absent.push(Absent {
                slot: at,
                bytes: text.as_ptr() as usize,
                len,
                room,
                copied: len,
                now: (len, room),
            });
        }
        let text = self.slots[at].value.take();
        self.stack.extend(text);
        self.steps += steps;
        self.budget.add(held(len, len));
        true
    }

    /// Add to the text on top of the stack, as `+` does, which costs `steps`
    /// steps and holds `bytes` more on the way. `false`, and nothing is done, when
    /// what is added is no text, or when a limit may be met or the memory must be
    /// counted.
    pub(super) fn add_text<const COUNTS: bool>(
        &mut self,
        more: More<'_>,
        (steps, bytes): (u64, u64),
    ) -> bool {
        // Out of the list, which may be looked at then.
        let whole = match self.stack.last_mut() {
            Some(Value::Str(text)) => std::mem::take(text),
            _ => return false,
        };
        let (whole, done) = self.added::<COUNTS>(whole, more, (steps, bytes));
        if let Some(Value::Str(text)) = self.stack.last_mut() {
            *text = whole;
        }
        done
    }

    fn added<const COUNTS: bool>(
        &mut self,
        mut whole: String,
        more: More<'_>,
        (mut steps, mut bytes): (u64, u64),
    ) -> (String, bool) {
        let more = match more {
            More::Text(text) => text,
            More::Variable(at) => match self.value_of_var(at) {
                Some(Value::Str(text)) => {
                    if COUNTS {
                        steps += self.text_steps(text);
                        bytes += held(text.len(), text.len());
                    }
                    text.as_str()
                }
                _ => return (whole, false),
            },
            More::Argument(read) => match self.added_argument(read) {
                Some(text) => text,
                None => return (whole, false),
            },
        };
        if !COUNTS {
            whole.push_str(more);
            return (whole, true);
        }
        let len = whole.len() + more.len();
        if self.steps + steps >= self.max_steps {
            return (whole, false);
        }
        if !self.budget.on {
            whole.push_str(more);
            self.steps += steps;
            return (whole, true);
        }
        let absent = self.absent.last();
        let absent = absent.filter(|absent| absent.bytes == whole.as_ptr() as usize);
        let room = absent.map_or(whole.capacity(), |absent| absent.copied);
        let after = grown(room, len);
        if self.budget.due(bytes + held(len, after)) {
            return (whole, false);
        }
        let more_room = held(len, after).saturating_sub(held(whole.len(), room));
        if len > whole.capacity() {
            whole.reserve_exact(after - whole.len());
        }
        whole.push_str(more);
        if absent.is_some() {
            if let Some(absent) = self.absent.last_mut() {
                absent.copied = after;
                absent.bytes = whole.as_ptr() as usize;
                absent.now = (len, whole.capacity());
            }
        }
        self.steps += steps;
        self.budget.add(more_room);
        (whole, true)
    }

    /// `a + b` of two texts on the stack: the first of them grows.
    pub(super) fn add_top<const COUNTS: bool>(&mut self) -> bool {
        let [.., Value::Str(_), Value::Str(_)] = &self.stack[..] else {
            return false;
        };
        let Some(Value::Str(more)) = self.stack.pop() else {
            return false;
        };
        if !self.add_text::<COUNTS>(More::Text(&more), (1, 0)) {
            self.stack.push(Value::Str(more));
            return false;
        }
        if COUNTS && self.budget.on {
            self.budget.free(text_held(&more));
        }
        true
    }

    /// Assign the text on top of the stack to the variable that it came from.
    pub(super) fn put_text(&mut self, at: u32) -> bool {
        let at = self.at(at);
        let Some(absent) = self.absent.last().filter(|absent| absent.slot == at) else {
            return false;
        };
        let (room, gone) = (absent.copied, held(absent.len, absent.room));
        if self.steps + 1 >= self.max_steps || self.budget.due(0) {
            return false;
        }
        let Some(Value::Str(mut text)) = self.stack.pop() else {
            return false;
        };
        with_room(&mut text, room);
        self.slots[at].value = Some(Value::Str(text));
        self.absent.pop();
        self.steps += 1;
        self.budget.free(gone);
        true
    }

    /// Before the op `op` runs: when it looks at a text that is not where the
    /// ops have it, or at its room, put everything there.
    pub(super) fn bring_back(&mut self, op: &Op) {
        let Some(absent) = self.absent.last() else {
            return;
        };
        let text = match op {
            Op::Assign { var, .. } if self.slot_of(*var) == absent.slot => self.stack.last_mut(),
            Op::Binary { op: BinOp::Add, .. } => match &mut self.stack[..] {
                [.., text, _] => Some(text),
                _ => None,
            },
            _ => None,
        };
        let Some(Value::Str(text)) = text else {
            return;
        };
        if text.as_ptr() as usize != absent.bytes {
            return;
        }
        let Some(absent) = self.absent.pop() else {
            return;
        };
        let mut own = String::with_capacity(absent.room);
        own.push_str(&text[..absent.len]);
        with_room(text, absent.copied);
        if let Some(slot) = self.slots.get_mut(absent.slot) {
            slot.value = Some(Value::Str(own));
        }
    }

    /// What the memory count adds for texts that are not there.
    pub(super) fn missing(&self) -> u64 {
        self.absent.iter().map(Absent::missing).sum()
    }
}

/// Give `text` room for `room` bytes and no more.
fn with_room(text: &mut String, room: usize) {
    if text.capacity() > room {
        text.shrink_to(room);
    } else {
        text.reserve_exact(room.saturating_sub(text.len()));
    }
}
