//! The memory budget (v0.79): what the program's values take, counted by
//! the interpreter in a fixed model, never read from the operating system,
//! so a program stops at the same operation on every machine.
//!
//! The model (`docs/security.md` states it for users): every value takes
//! [`VALUE_BYTES`], plus the bytes of its text for a string, plus the values
//! inside it (array elements, struct, tuple, and variant fields, map keys
//! and values, set values, a closure's captured values, counted once for
//! all copies of the closure, which share them). A variable takes
//! [`BINDING_BYTES`] and the length of its name besides its value, a block
//! scope [`SCOPE_BYTES`], and a call frame [`FRAME_BYTES`]. Values on the
//! operand stack and the items a `for` loop holds count as values.
//!
//! Counting every value after every operation would cost as much as the
//! program. Instead each operation adds what it may have allocated to an
//! estimate that is never below the real count; only when the estimate
//! reaches the limit is everything measured, and the estimate reset to the
//! measurement. So the program stops at the first operation after which
//! the measured count is above the limit, exactly.

use super::ops::Loop;
use super::slots::{table_room, Var};
use std::cell::Cell;

use super::value::{MapKey, Value};

thread_local! {
    /// How many counts this thread has made: each numbers its marks.
    static COUNTS: Cell<u64> = const { Cell::new(0) };
}
use super::Vm;

/// What one value takes where it is held (v0.79: the size of the
/// interpreter's value on a 64-bit host, measured; it was 32).
pub(super) const VALUE_BYTES: u64 = 64;
/// What a variable takes besides its value and its slot: its name's own
/// block and its entry in the index of names (v0.79).
pub(super) const BINDING_BYTES: u64 = 48;
/// What a block scope takes, besides a slot for each variable it has room
/// for (v0.79: the room of its table counts, as an array's does).
pub(super) const SCOPE_BYTES: u64 = 64;
/// One slot of a scope's table: a name and a value (v0.79).
pub(super) const SLOT_BYTES: u64 = 112;
pub(super) const FRAME_BYTES: u64 = 160;
/// What a closure takes besides its captured values, counted once for
/// all its copies (v0.79): the shared box that holds it.
pub(super) const CLOSURE_BYTES: u64 = 96;
/// What the host's allocator adds to each block of memory a value has
/// of its own (v0.79): the text of a string, the elements of an array,
/// the fields of a struct.
pub(super) const BLOCK_BYTES: u64 = 16;

/// What an entry of a map or a set adds to the estimate when it is
/// inserted: its share of a node.
pub(super) const ENTRY_BYTES: u64 = MAP_NODE_BYTES / PER_NODE;

// The model is never below the host on a 64-bit machine.
const _: () = assert!(
    std::mem::size_of::<super::value::Value>() as u64 <= VALUE_BYTES
        && std::mem::size_of::<super::value::Closure>() as u64 + 16 <= CLOSURE_BYTES
        && std::mem::size_of::<super::slots::Slot>() as u64 <= SLOT_BYTES
        && std::mem::size_of::<super::slots::Scope>() as u64 <= SCOPE_BYTES
        && std::mem::size_of::<super::Frame>() as u64 <= FRAME_BYTES
        && std::mem::size_of::<Loop>() as u64 <= LOOP_BYTES
);
/// The count is measured again once the estimate has grown past the last
/// measurement by an eighth of it, or by this much if that is more. So the
/// peak an audit log reports is never above the true one and never more
/// than that below it, and since every value allocated adds at least 32
/// bytes, measuring visits at most a few values per value allocated.
const MEASURE_EVERY: u64 = 1024;

pub(super) struct Budget {
    /// Whether anything is counted: a limit is set, or the run is audited.
    pub(super) on: bool,
    /// `u64::MAX` without one.
    pub(super) limit: u64,
    pub(super) estimate: u64,
    check_at: u64,
    /// The largest count measured.
    pub(super) peak: u64,
}

impl Budget {
    pub(super) fn new(limit: Option<u64>, audited: bool) -> Budget {
        let mut budget = Budget {
            on: limit.is_some() || audited,
            limit: limit.unwrap_or(u64::MAX),
            estimate: 0,
            check_at: 0,
            peak: 0,
        };
        budget.check_at = budget.next_check(0);
        budget
    }

    pub(super) fn limited(&self) -> bool {
        self.limit != u64::MAX
    }

    fn next_check(&self, measured: u64) -> u64 {
        let grown = measured.saturating_add((measured / 8).max(MEASURE_EVERY));
        grown.min(self.limit.saturating_add(1))
    }

    pub(super) fn add(&mut self, bytes: u64) {
        if self.on {
            self.estimate = self.estimate.saturating_add(bytes);
        }
    }

    /// Whether `extra` more bytes call for a measurement.
    pub(super) fn due(&self, extra: u64) -> bool {
        self.on && self.estimate.saturating_add(extra) >= self.check_at
    }

    /// The program's values measured at `measured`: the estimate starts
    /// again from it.
    pub(super) fn measured(&mut self, measured: u64) {
        self.peak = self.peak.max(measured);
        self.estimate = measured;
        self.check_at = self.next_check(measured);
    }
}

/// What one running loop's state takes in its frame's list (limits:
/// recursion with loops running in every frame took three times its
/// limit when they were not counted).
/// Its size in v0.82, kept when the state became smaller (v0.83).
pub(super) const LOOP_BYTES: u64 = 160;

/// The names and the path a loop's state holds besides itself.
fn loop_names(state: &Loop, names: &[std::rc::Rc<str>]) -> u64 {
    let text = |name: &str| {
        if name.is_empty() {
            0
        } else {
            name.len() as u64 + BLOCK_BYTES
        }
    };
    let var = |var: &Var| text(&names[var.name as usize]);
    match state {
        Loop::Repeat { .. } => 0,
        Loop::ForLoan {
            owner,
            path,
            var: item,
            index_var,
            ..
        } => {
            text(owner)
                + var(item)
                + index_var.as_ref().map_or(0, var)
                + (path.capacity() * std::mem::size_of::<super::value::RefStep>()) as u64
        }
        Loop::For {
            var: item,
            index_var,
            ..
        } => var(item) + index_var.as_ref().map_or(0, var),
        Loop::Range { var: item, .. } => var(item),
    }
}

/// The entries a node of a map or a set is counted to hold: a node has
/// room for 11 and holds at least 5 once the tree has more than one.
pub(super) const PER_NODE: u64 = 5;
/// A node of a map: 11 keys, 11 values, and its links, as the host
/// allocates it (a `Map[int, int]` node is about 1,000 bytes).
pub(super) const MAP_NODE_BYTES: u64 = 1024;
/// A node of a set: 11 keys and its links.
pub(super) const SET_NODE_BYTES: u64 = 320;

/// How many nodes a map or a set of `len` entries is counted to have.
pub(super) fn nodes(len: usize) -> u64 {
    (len as u64).div_ceil(PER_NODE)
}

/// What the text of a map key or set value takes besides its slot.
pub(super) fn key_text(key: &MapKey) -> u64 {
    match key {
        MapKey::Str(text) => text_bytes(text),
        _ => 0,
    }
}

/// What `key` takes as a value.
pub(super) fn key_size(key: &MapKey) -> u64 {
    match key {
        MapKey::Str(text) => VALUE_BYTES + text_bytes(text),
        _ => VALUE_BYTES,
    }
}

/// What the text of a string takes besides its value: the room it holds,
/// used or not, in a block of its own.
pub(super) fn text_bytes(text: &str) -> u64 {
    if text.is_empty() {
        0
    } else {
        text.len() as u64 + BLOCK_BYTES
    }
}

/// What a list of `len` values holding room for `capacity` takes besides
/// the values themselves (v0.79): the room not used yet, which a `pop`
/// leaves behind, counts as values do.
pub(super) fn room_bytes(len: usize, capacity: usize) -> u64 {
    if capacity == 0 {
        0
    } else {
        (capacity.saturating_sub(len) as u64) * VALUE_BYTES + BLOCK_BYTES
    }
}

/// What `value` takes in the model, and how many values were visited.
/// A closure counts one value here: its captured values are shared by
/// every copy of it, and [`Vm::measure`] counts them once (v0.79).
pub(super) fn size(value: &Value) -> (u64, u64) {
    walk(value, None)
}

/// [`size`], counting the captured values of each closure not yet
/// counted by the count numbered `count`.
fn walk(value: &Value, count: Option<u64>) -> (u64, u64) {
    if let Value::Int(_) | Value::Bool(_) | Value::Float(_) = value {
        return (VALUE_BYTES, 1);
    }
    let mut total = 0u64;
    let mut visited = 0u64;
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        visited += 1;
        total = total.saturating_add(VALUE_BYTES);
        match value {
            Value::Str(text) => {
                total =
                    total.saturating_add(text_bytes(text) + (text.capacity() - text.len()) as u64)
            }
            Value::Array(items) => {
                total = total.saturating_add(room_bytes(items.len(), items.capacity()));
                pending.extend(items.iter());
            }
            Value::Struct { fields, .. } => {
                total = total.saturating_add(room_bytes(fields.len(), fields.capacity()));
                pending.extend(fields.iter());
            }
            // A map or a set is a tree of nodes the host allocates whole:
            // a non-empty one takes at least one node of its full size,
            // and about one more for each [`PER_NODE`] entries (limits:
            // counting 48 bytes per entry made a list of one-entry maps
            // take four times its limit). The keys' text counts besides.
            Value::Map(map) => {
                total = total.saturating_add(nodes(map.len()) * MAP_NODE_BYTES);
                for (key, value) in map {
                    total = total.saturating_add(key_text(key));
                    pending.push(value);
                }
            }
            Value::Set(set) => {
                total = total.saturating_add(nodes(set.len()) * SET_NODE_BYTES);
                for key in set {
                    total = total.saturating_add(key_text(key));
                }
                visited += set.len() as u64;
            }
            Value::Func(closure) => {
                if let Some(count) = count {
                    if closure.counted.get() != count {
                        closure.counted.set(count);
                        total = total.saturating_add(
                            CLOSURE_BYTES
                                + room_bytes(closure.captured.len(), closure.captured.capacity()),
                        );
                        pending.extend(closure.captured.iter());
                    }
                }
            }
            // A secret's box and the value inside it (secret values).
            Value::Secret(inner) => {
                total = total.saturating_add(BLOCK_BYTES);
                pending.push(inner);
            }
            // A loan holds its owner's name and its path; a key on the
            // path is shared with the map, which counts it (limits).
            Value::Ref { name, path, .. } => {
                total = total.saturating_add(
                    name.len() as u64
                        + BLOCK_BYTES
                        + (path.capacity() * std::mem::size_of::<super::value::RefStep>()) as u64
                        + BLOCK_BYTES,
                )
            }
            Value::Int(_)
            | Value::Float(_)
            | Value::Decimal(_)
            | Value::Money(_)
            | Value::Date(_)
            | Value::Range(_)
            | Value::Bool(_) => {}
        }
    }
    (total, visited)
}

impl Vm<'_> {
    /// Every value of the program, as the model counts it, and how many
    /// values that visited.
    pub(super) fn measure(&self) -> (u64, u64) {
        let mut total = 0u64;
        let mut visited = 0u64;
        // Each count has its own number, so a closure's mark from an
        // earlier one never hides it from this one.
        let count = COUNTS.with(|c| {
            c.set(c.get() + 1);
            c.get()
        });
        let size = |value: &Value| walk(value, Some(count));
        let mut add = |(bytes, seen): (u64, u64)| {
            total = total.saturating_add(bytes);
            visited += seen;
        };
        for scope in &self.scopes {
            add((SCOPE_BYTES + table_room(scope.bound) as u64 * SLOT_BYTES, 1));
        }
        for slot in self.slots.iter().filter(|slot| slot.bound) {
            let name = &self.var_names[slot.name as usize];
            add((BINDING_BYTES + name.len() as u64, 1));
            if let Some(value) = &slot.value {
                add(size(value));
            }
        }
        for value in &self.stack {
            add(size(value));
        }
        // The room the interpreter's own lists keep after a deep call or
        // a long expression unwinds counts, as an array's does (limits).
        let room =
            |len: usize, capacity: usize, each: u64| capacity.saturating_sub(len) as u64 * each;
        add((
            room(self.stack.len(), self.stack.capacity(), VALUE_BYTES),
            0,
        ));
        add((
            room(self.frames.len(), self.frames.capacity(), FRAME_BYTES),
            0,
        ));
        add((
            room(self.scopes.len(), self.scopes.capacity(), SCOPE_BYTES),
            0,
        ));
        for frame in &self.frames {
            add((FRAME_BYTES, 1));
            // Each running loop's state, its names, and a loan's path.
            add((frame.loops.capacity() as u64 * LOOP_BYTES, 0));
            for state in &frame.loops {
                add((loop_names(state, self.var_names), 0));
                match state {
                    Loop::For { items, keys, .. } => {
                        for item in items.iter().chain(keys.iter().flatten()) {
                            add(size(item));
                        }
                    }
                    Loop::ForLoan {
                        keys: Some(keys), ..
                    } => {
                        for key in keys {
                            add((key_size(key), 1));
                        }
                    }
                    _ => {}
                }
            }
        }
        (total, visited)
    }
}
