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
//! program. Instead each operation adds what it allocated to an estimate
//! that is never below the real count, and takes off what it is certain to
//! have freed (v0.84). Only when the estimate reaches the limit is
//! everything counted, and the estimate starts again from that count. So
//! the program stops at the first operation after which the count is above
//! the limit, exactly. An audited run counts besides when the estimate
//! passes the largest count so far by an eighth, for the peak in its log.
//!
//! The estimate follows where a value lies. Each list, the operand stack,
//! the frames, the scopes, an array, counts [`VALUE_BYTES`] (or its own
//! size) for each place it has room for, used or not, so a value on the
//! operand stack or in an array with room costs only what it holds besides
//! itself, [`extra`], and a variable costs its value's place too.

use super::ops::Loop;
use super::slots::{table_room, Var};
use std::cell::Cell;

use super::value::{MapKey, Name, Steps, Value};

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

// The model is never below the host on a 64-bit machine.
const _: () = assert!(
    std::mem::size_of::<super::value::Value>() as u64 <= VALUE_BYTES
        && std::mem::size_of::<super::value::Closure>() as u64 + 16 <= CLOSURE_BYTES
        && std::mem::size_of::<super::slots::Slot>() as u64 <= SLOT_BYTES
        && std::mem::size_of::<super::slots::Scope>() as u64 <= SCOPE_BYTES
        && std::mem::size_of::<super::Frame>() as u64 <= FRAME_BYTES
        && std::mem::size_of::<Loop>() as u64 <= LOOP_BYTES
);
/// An audited run counts again once the estimate has passed the largest
/// count so far by an eighth of it, or by this much if that is more. Since
/// the estimate is never below the count, the peak an audit log reports is
/// never above the true one and never more than that below it.
const PEAK_SLACK: u64 = 1024;

pub(super) struct Budget {
    /// Whether anything is counted: a limit is set, or the run is audited.
    pub(super) on: bool,
    /// Whether the peak is reported, so that it must be found.
    audited: bool,
    /// `u64::MAX` without one.
    pub(super) limit: u64,
    pub(super) estimate: u64,
    check_at: u64,
    /// The largest count measured.
    pub(super) peak: u64,
    /// Debug builds: how many more operations until the estimate is tested
    /// against a count ([`Vm::verify_estimate`]).
    #[cfg(debug_assertions)]
    untested: u64,
}

impl Budget {
    pub(super) fn new(limit: Option<u64>, audited: bool) -> Budget {
        let mut budget = Budget {
            on: limit.is_some() || audited,
            audited,
            limit: limit.unwrap_or(u64::MAX),
            estimate: 0,
            check_at: 0,
            peak: 0,
            #[cfg(debug_assertions)]
            untested: 0,
        };
        budget.check_at = budget.next_check();
        budget
    }

    pub(super) fn limited(&self) -> bool {
        self.limit != u64::MAX
    }

    fn next_check(&self) -> u64 {
        let over = self.limit.saturating_add(1);
        if !self.audited {
            return over;
        }
        let grown = self.peak.saturating_add((self.peak / 8).max(PEAK_SLACK));
        grown.min(over)
    }

    pub(super) fn add(&mut self, bytes: u64) {
        if self.on {
            self.estimate = self.estimate.saturating_add(bytes);
        }
    }

    /// `bytes` less: never more than the program's values just lost, so
    /// that the estimate stays above the count.
    #[inline(always)]
    pub(super) fn free(&mut self, bytes: u64) {
        self.estimate = self.estimate.saturating_sub(bytes);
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
        self.check_at = self.next_check();
    }
}

/// What one running loop's state takes in its frame's list (limits:
/// recursion with loops running in every frame took three times its
/// limit when they were not counted).
/// Its size in v0.82, kept when the state became smaller (v0.83).
pub(super) const LOOP_BYTES: u64 = 160;

/// The names and the path a loop's state holds besides itself.
pub(super) fn loop_names(state: &Loop, names: &[Name]) -> u64 {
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

/// What `value` takes in the model, its own place included.
/// A closure counts one value here: its captured values are shared by
/// every copy of it, and [`Vm::measure`] counts them once (v0.79).
pub(super) fn size(value: &Value) -> u64 {
    walk::<false>(value, None)
}

/// What `value` holds besides itself (v0.84): what it adds to the count
/// where there is a place for it already.
#[inline(always)]
pub(super) fn extra(value: &Value) -> u64 {
    if plain(value) {
        0
    } else {
        walk::<false>(value, None) - VALUE_BYTES
    }
}

/// No more than [`extra`], and found without looking at the values inside
/// (v0.84): what is certainly freed when `value` goes.
#[inline(always)]
pub(super) fn least_extra(value: &Value) -> u64 {
    if plain(value) {
        0
    } else {
        least_held(value)
    }
}

fn least_held(value: &Value) -> u64 {
    let list = |items: &Vec<Value>| {
        items.len() as u64 * VALUE_BYTES + room_bytes(items.len(), items.capacity())
    };
    match value {
        Value::Str(text) => text_held(text),
        Value::Array(items) => list(items),
        Value::Struct { fields, .. } => list(fields),
        Value::Map(map) => nodes(map.len()) * MAP_NODE_BYTES + map.len() as u64 * VALUE_BYTES,
        Value::Set(set) => nodes(set.len()) * SET_NODE_BYTES,
        Value::Secret(_) => BLOCK_BYTES + VALUE_BYTES,
        Value::Ref { name, path, .. } => loan_held(name, path),
        _ => 0,
    }
}

/// What a string holds: its text, and the room after it.
#[inline(always)]
pub(super) fn text_held(text: &String) -> u64 {
    text_bytes(text) + (text.capacity() - text.len()) as u64
}

/// What a loan holds: its owner's name and its path; a key on the path is
/// shared with the map, which counts it (limits).
fn loan_held(name: &Name, path: &Steps) -> u64 {
    name.len() as u64
        + BLOCK_BYTES
        + (path.capacity() * std::mem::size_of::<super::value::RefStep>()) as u64
        + BLOCK_BYTES
}

/// Whether a value holds nothing besides itself.
#[inline(always)]
pub(super) fn plain(value: &Value) -> bool {
    matches!(
        value,
        Value::Int(_)
            | Value::Bool(_)
            | Value::Float(_)
            | Value::Decimal(_)
            | Value::Money(_)
            | Value::Date(_)
    )
}

/// [`extra`] of a copy of `value`, without making the copy (v0.84): a copy
/// has room for what it holds and no more. A debug build tests this
/// against a copy.
pub(super) fn copy_extra(value: &Value) -> u64 {
    if plain(value) {
        return 0;
    }
    let found = walk::<true>(value, None) - VALUE_BYTES;
    debug_assert_eq!(found, extra(&value.clone()), "the room of a copy");
    found
}

/// [`size`], counting the captured values of each closure not yet
/// counted by the count numbered `count`. With `COPY`, the room that a copy
/// of `value` would not have is left out.
fn walk<const COPY: bool>(value: &Value, count: Option<u64>) -> u64 {
    let mut total = VALUE_BYTES;
    // The values inside that hold others. Most values have none, and then
    // the count needs no memory of its own.
    let mut pending: Vec<&Value> = Vec::new();
    let mut next = Some(value);
    let room = |items: &Vec<Value>| {
        let places = if COPY { items.len() } else { items.capacity() };
        room_bytes(items.len(), places)
    };
    let text = |text: &String| {
        if COPY {
            text_bytes(text)
        } else {
            text_held(text)
        }
    };
    while let Some(value) = next {
        // What `value` holds: its own place is counted already.
        match value {
            Value::Str(held) => total = total.saturating_add(text(held)),
            Value::Array(items) => {
                total = total.saturating_add(room(items));
                add_places(items, text, &mut total, &mut pending);
            }
            Value::Struct { fields, .. } => {
                total = total.saturating_add(room(fields));
                add_places(fields.iter(), text, &mut total, &mut pending);
            }
            // A map or a set is a tree of nodes the host allocates whole:
            // a non-empty one takes at least one node of its full size,
            // and about one more for each [`PER_NODE`] entries (limits:
            // counting 48 bytes per entry made a list of one-entry maps
            // take four times its limit). The keys' text counts besides.
            Value::Map(map) => {
                total = total.saturating_add(nodes(map.len()) * MAP_NODE_BYTES);
                for key in map.keys() {
                    total = total.saturating_add(key_text(key));
                }
                add_places(map.values(), text, &mut total, &mut pending);
            }
            Value::Set(set) => {
                total = total.saturating_add(nodes(set.len()) * SET_NODE_BYTES);
                for key in set {
                    total = total.saturating_add(key_text(key));
                }
            }
            Value::Func(closure) => {
                if let Some(count) = count {
                    if closure.counted.get() != count {
                        closure.counted.set(count);
                        total = total.saturating_add(
                            CLOSURE_BYTES
                                + room_bytes(closure.captured.len(), closure.captured.capacity()),
                        );
                        add_places(&closure.captured, text, &mut total, &mut pending);
                    }
                }
            }
            // A secret's box and the value inside it (secret values).
            Value::Secret(inner) => {
                total = total.saturating_add(BLOCK_BYTES);
                add_places([&**inner], text, &mut total, &mut pending);
            }
            Value::Ref { name, path, .. } => {
                total = total.saturating_add(loan_held(name, path));
            }
            Value::Int(_)
            | Value::Float(_)
            | Value::Decimal(_)
            | Value::Money(_)
            | Value::Date(_)
            | Value::Range(_)
            | Value::Bool(_) => {}
        }
        next = pending.pop();
    }
    total
}

/// Count a place for each of `items`, and what it holds when that is seen
/// at once; the others are left in `pending`.
#[inline(always)]
fn add_places<'v>(
    items: impl IntoIterator<Item = &'v Value>,
    text: impl Fn(&String) -> u64,
    total: &mut u64,
    pending: &mut Vec<&'v Value>,
) {
    for item in items {
        *total = total.saturating_add(VALUE_BYTES);
        match item {
            Value::Str(held) => *total = total.saturating_add(text(held)),
            item if plain(item) => {}
            item => pending.push(item),
        }
    }
}

impl Vm<'_> {
    /// Every value of the program, as the model counts it.
    pub(super) fn measure(&self) -> u64 {
        // Each count has its own number, so a closure's mark from an
        // earlier one never hides it from this one.
        let count = COUNTS.with(|c| {
            c.set(c.get() + 1);
            c.get()
        });
        let size = |value: &Value| {
            if plain(value) {
                VALUE_BYTES
            } else {
                walk::<false>(value, Some(count))
            }
        };
        let mut total = self.missing();
        let mut add = |bytes: u64| total = total.saturating_add(bytes);
        for scope in &self.scopes {
            add(SCOPE_BYTES + table_room(scope.bound) as u64 * SLOT_BYTES);
        }
        for slot in self.slots.iter().filter(|slot| slot.bound) {
            add(BINDING_BYTES + self.var_names[slot.name as usize].len() as u64);
            if let Some(value) = &slot.value {
                add(size(value));
            }
        }
        for value in &self.stack {
            add(size(value));
        }
        add(self.asking.held());
        // The room the interpreter's own lists keep after a deep call or
        // a long expression unwinds counts, as an array's does (limits).
        let room =
            |len: usize, capacity: usize, each: u64| capacity.saturating_sub(len) as u64 * each;
        add(room(self.stack.len(), self.stack.capacity(), VALUE_BYTES));
        add(room(self.frames.len(), self.frames.capacity(), FRAME_BYTES));
        add(room(self.scopes.len(), self.scopes.capacity(), SCOPE_BYTES));
        for frame in &self.frames {
            add(FRAME_BYTES);
            // Each running loop's state, its names, and a loan's path.
            add(u64::from(frame.loops.room) * LOOP_BYTES);
        }
        for state in &self.loops {
            add(loop_names(state, self.var_names));
            match state {
                Loop::For {
                    items, keys, gone, ..
                } => {
                    add(*gone);
                    for item in items.iter().chain(keys.iter().flatten()) {
                        add(size(item));
                    }
                }
                Loop::ForLoan {
                    keys: Some(keys), ..
                } => {
                    for key in keys {
                        add(key_size(key));
                    }
                }
                _ => {}
            }
        }
        total
    }

    /// What the lists of the interpreter itself have room for: the operand
    /// stack, the frames, and the scopes. None of them ever gives room back.
    pub(super) fn lists(&self) -> u64 {
        self.stack.capacity() as u64 * VALUE_BYTES
            + self.frames.capacity() as u64 * FRAME_BYTES
            + self.scopes.capacity() as u64 * SCOPE_BYTES
    }

    /// The estimate starts again from a count (v0.84: every count tests it
    /// in a debug build).
    pub(super) fn count_again(&mut self) -> u64 {
        let measured = self.measure();
        debug_assert!(
            self.budget.estimate >= measured,
            "the estimate {} is below the count {measured}",
            self.budget.estimate
        );
        self.budget.measured(measured);
        measured
    }

    /// Debug builds: test now and then that the estimate is not below the
    /// count, and change nothing (v0.84). The more there is to count, the
    /// more operations until the next test.
    #[cfg(debug_assertions)]
    pub(super) fn verify_estimate(&mut self) {
        if !self.budget.on {
            return;
        }
        if self.budget.untested > 0 {
            self.budget.untested -= 1;
            return;
        }
        let measured = self.measure();
        assert!(
            self.budget.estimate >= measured,
            "the estimate {} is below the count {measured}",
            self.budget.estimate
        );
        self.budget.untested = VERIFY_EVERY + measured / 256;
    }
}

/// See [`Vm::verify_estimate`].
#[cfg(debug_assertions)]
const VERIFY_EVERY: u64 = 32;
