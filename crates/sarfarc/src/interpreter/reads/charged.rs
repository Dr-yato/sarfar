//! The paths of [`super`] in a run that counts (v0.93).
//!
//! Under a step limit, a memory limit, and in an audit log, every copy that
//! the ops make is charged: so many steps for its size, and its bytes for as
//! long as it is there. A path that reads the value where it is owes the same,
//! and works it out without making the copy:
//!
//! - the steps are those of its ops, those of each copy, and those of what
//!   the built-in reads and makes, by the same rules ([`Vm::copied`],
//!   [`text_weight`], [`loans_weight`], [`result_size`]);
//! - the bytes of everything that the ops would hold on the way are added up,
//!   which is no less than they hold at any time. When that much more could
//!   call for a count of the memory, or the steps could meet their limit, the
//!   path does nothing and the ops run, so that they stop, or find a new peak,
//!   at the op where they always did;
//! - what is there afterwards has the room that the ops would give it, since
//!   room counts.

use super::super::append::{grown, More};
use super::super::budget::{
    self, extra, least_extra, plain, BINDING_BYTES, BLOCK_BYTES, SLOT_BYTES, VALUE_BYTES,
};
use super::super::flat::Kind;
use super::super::hot::{most_grown, short};
use super::super::ops::Loop;
use super::super::record::{loans_weight, places, result_size, text_weight};
use super::super::slots::{table_room, Var};
use super::super::value::{weight, Fields, MapKey, RefStep, Value};
use super::super::Vm;
use super::{literal_copy, Act, Arg, From, Index, Place, Read, Step, Then, Unwrap};
use crate::ast::{BinOp, Builtin};

/// What some ops cost.
#[derive(Clone, Copy, Default)]
struct Bill {
    steps: u64,
    /// The most that they hold besides what is there afterwards.
    bytes: u64,
}

/// The most that the frame of `unwrap_or` takes: four variables and the tables
/// of its scopes.
const UNWRAP: u64 = 2048;
/// The scopes it has.
pub(in super::super) const UNWRAP_SCOPES: usize = 4;

impl<'a> Vm<'a> {
    /// Whether the ops could run without a limit or a count of the memory.
    #[inline(always)]
    fn may(&self, bill: Bill) -> bool {
        self.steps + bill.steps < self.max_steps && !self.budget.due(bill.bytes)
    }

    #[inline(always)]
    fn copy_bill(&self, value: &Value, bill: &mut Bill) {
        if !plain(value) {
            let (steps, bytes) = self.copied(value);
            bill.steps += steps;
            bill.bytes += bytes;
        }
    }

    /// What it costs to bring a place.
    fn place_bill(&self, place: &Place, bill: &mut Bill) -> Option<()> {
        let mut value = self.value_of_var(place.at)?;
        let Some(copied) = place.copied else {
            // A loan, whose path is longer by these steps.
            let slot = self.slots.get(self.at(place.at))?;
            let (name, steps) = match slot.value.as_ref()? {
                Value::Ref { name, path, .. } => (name, path.len()),
                _ => (&self.var_names[slot.name as usize], 0),
            };
            let steps = steps + place.steps.len();
            if steps >= 16 {
                return None;
            }
            let room = 2 * (steps + 4) * std::mem::size_of::<RefStep>();
            bill.bytes += name.len() as u64 + 2 * BLOCK_BYTES + room as u64;
            return Some(());
        };
        for step in &place.steps[..copied] {
            value = match (step, value) {
                (Step::Index(index), Value::Array(items)) => {
                    items.get(self.index_of(index, place.stacked)?)?
                }
                (Step::Field(field), Value::Struct { shape, fields }) => {
                    fields.get(field.position(shape)?)?
                }
                _ => return None,
            };
        }
        self.copy_bill(value, bill);
        Some(())
    }

    /// What it costs to bring the arguments that are not on the stack.
    fn arguments_bill(&self, read: &Read) -> Option<Bill> {
        let mut bill = Bill {
            steps: read.ops as u64,
            bytes: 0,
        };
        // The room that the operands need is made by the ops.
        if self.budget.on && self.stack.capacity() - self.stack.len() < read.deep {
            return None;
        }
        for (i, arg) in read.args.iter().enumerate() {
            match &arg.from {
                From::Stack => {
                    let at = self.stack.len().checked_sub(read.stacked)? + i;
                    if matches!(self.stack.get(at)?, Value::Ref { path, .. } if !short(path)) {
                        return None;
                    }
                }
                From::Literal(value) if plain(value) => {}
                From::Literal(value) => {
                    if self.limited() {
                        bill.steps += weight(value);
                    }
                    bill.bytes += 2 * (extra(value) + BLOCK_BYTES);
                }
                From::Place(place) => self.place_bill(place, &mut bill)?,
            }
        }
        Some(bill)
    }

    /// Whether the argument is a loan.
    fn is_lent(&self, read: &Read, i: usize) -> bool {
        match read.args.get(i) {
            Some(Arg {
                from: From::Place(place),
                ..
            }) => place.copied.is_none(),
            Some(Arg {
                from: From::Stack, ..
            }) => {
                let base = self.stack.len().saturating_sub(read.stacked);
                matches!(self.stack.get(base + i), Some(Value::Ref { .. }))
            }
            _ => false,
        }
    }

    /// The steps and the bytes of what the ops do with the arguments, before
    /// the result is there.
    fn act_bill(&self, read: &Read, bill: &mut Bill) -> Option<()> {
        match &read.act {
            Act::Copy | Act::Decimal(_) => {}
            Act::Binary(op) => {
                if let (BinOp::Add, Value::Str(a)) = (op, self.argument(read, 0)?) {
                    let Value::Str(b) = self.argument(read, 1)? else {
                        return None;
                    };
                    bill.bytes += most_grown(a, b.len()) + a.len() as u64;
                }
            }
            Act::GetOr(unwrap) => {
                let Value::Map(map) = self.argument(read, 0)? else {
                    return None;
                };
                let found = super::entry(map, self.argument(read, 1)?)?;
                self.unwrap_bill(unwrap, found, found.is_some(), 1, bill)?;
            }
            Act::Builtin(which) => {
                let argc = read.args.len();
                // Their events are the ops' to write.
                if self.audited()
                    && matches!(which, Builtin::RoundTo | Builtin::Money | Builtin::Mul)
                {
                    return None;
                }
                let arg = |i: usize| self.argument(read, i);
                // Those that look at one entry, or at numbers, cost no more.
                use Builtin::*;
                if matches!(
                    which,
                    MapGet
                        | MapHas
                        | MapLen
                        | SetHas
                        | SetLen
                        | Abs
                        | Min
                        | Max
                        | Amount
                        | ToDecimal
                ) {
                    return Some(());
                }
                if self.limited() {
                    bill.steps += loans_weight(*which, argc, arg, |i| self.is_lent(read, i))
                        + text_weight(*which, argc, arg);
                }
                if !matches!(which, Split | Join | Replace) {
                    if let (ToString, Some(Value::Str(text))) = (which, arg(0)) {
                        bill.steps += self.text_steps(text);
                    }
                } else if let Some((bytes, steps)) = result_size(*which, argc, arg) {
                    if self.limited() {
                        bill.steps += steps;
                    }
                    // The list of the parts grows by doubling.
                    bill.bytes += 2 * bytes + 4 * VALUE_BYTES;
                }
            }
        }
        Some(())
    }

    /// The steps and the bytes of a call of `unwrap_or` whose first argument
    /// holds `inner`, if anything. `copies`: how many of it are made besides.
    fn unwrap_bill(
        &self,
        unwrap: &Unwrap,
        inner: Option<&Value>,
        holds: bool,
        copies: u64,
        bill: &mut Bill,
    ) -> Option<()> {
        let (ops, loads) = if holds { unwrap.some } else { unwrap.none };
        bill.steps += ops;
        bill.bytes += UNWRAP;
        if let Some(value) = inner {
            let (steps, bytes) = if plain(value) {
                (0, 0)
            } else {
                self.copied(value)
            };
            if self.limited() {
                bill.steps += (loads + copies) * (1 + steps);
            }
            bill.bytes += (loads + copies) * (places(1) + bytes);
        }
        // Its frame and its scopes have their places already.
        let room = !self.budget.on
            || self.frames.len() < self.frames.capacity()
                && self.scopes.len() + UNWRAP_SCOPES <= self.scopes.capacity();
        room.then_some(())
    }

    /// [`Vm::read_in_place`], charged as the ops are.
    pub(super) fn read_charged(&mut self, read: &'a Read, ip: usize) -> Option<usize> {
        let next = ip + read.ops;
        if let Act::Builtin(Builtin::MapInsert | Builtin::SetInsert) = read.act {
            return self.insert_charged(read, next);
        }
        if read.adds() && matches!(self.stack.last(), Some(Value::Str(_))) {
            let bill = self.arguments_bill(read)?;
            let added = self.add_text::<true>(More::Argument(read), (bill.steps, bill.bytes));
            return added.then_some(next);
        }
        let (result, bill, freed) = self.charged(read)?;
        let inner = match (&read.then, &result) {
            (Then::Unwrap, Value::Struct { fields, .. }) => fields.first().map_or(0, extra),
            (Then::Push, value) => extra(value),
            _ => 0,
        };
        let to = self.end_read(read, result, next)?;
        self.steps += bill.steps;
        if self.budget.on {
            self.budget.add(inner);
            self.budget.free(freed);
        }
        Some(to)
    }

    /// [`Vm::read_plain`], charged as the ops are.
    pub(super) fn plain_charged(&mut self, read: &'a Read, kind: Kind) -> Option<i64> {
        let (result, bill, freed) = self.charged(read)?;
        let cell = super::cell_of(read, kind, &result)?;
        if read.stacked > 0 {
            let base = self.stack.len().checked_sub(read.stacked)?;
            self.stack.truncate(base);
        }
        self.steps += bill.steps;
        if self.budget.on {
            self.budget.free(freed);
        }
        Some(cell)
    }

    /// What a read makes, what it costs, and the bytes that go with the
    /// arguments on the stack. `None` when the ops must do it; then nothing
    /// has changed.
    #[inline(always)]
    fn charged(&mut self, read: &'a Read) -> Option<(Value, Bill, u64)> {
        let mut bill = self.arguments_bill(read)?;
        self.act_bill(read, &mut bill)?;
        if !self.may(bill) {
            return None;
        }
        let freed = if self.budget.on && read.stacked > 0 {
            let base = self.stack.len().checked_sub(read.stacked)?;
            self.stack[base..].iter().map(least_extra).sum()
        } else {
            0
        };
        let result = self.read_value::<true>(read)?;
        if !plain(&result) {
            let sized = matches!(
                read.act,
                Act::Builtin(Builtin::Split | Builtin::Join | Builtin::Replace)
                    | Act::Binary(_)
                    | Act::Copy
                    | Act::GetOr(_)
            );
            if self.limited() && !sized {
                bill.steps += weight(&result);
            }
            if self.budget.on {
                // `to_string` asks for a place of its own, too.
                bill.bytes += VALUE_BYTES + extra(&result);
            }
            if !self.may(bill) {
                return None;
            }
        } else if matches!(read.then, Then::Unwrap) {
            // `parse_int` made a `Result` of it.
            if self.limited() {
                bill.steps += 1;
            }
            bill.bytes += places(1);
            if !self.may(bill) {
                return None;
            }
        }
        Some((result, bill, freed))
    }

    /// `a + b` of two texts, as the ops make it: `b` is added to a copy of `a`.
    /// Where `a` is an operand, `b` is added to it ([`Vm::add_text`]).
    pub(super) fn add_texts<const COUNTS: bool>(&mut self, read: &'a Read) -> Option<Value> {
        let (Value::Str(a), Value::Str(b)) = (self.argument(read, 0)?, self.argument(read, 1)?)
        else {
            return None;
        };
        let room = match &read.args[0].from {
            From::Literal(_) => a.capacity(),
            From::Place(_) => a.len(),
            From::Stack => return None,
        };
        let room = if COUNTS {
            grown(room, a.len() + b.len())
        } else {
            a.len() + b.len()
        };
        let mut text = String::with_capacity(room);
        text.push_str(a);
        text.push_str(b);
        Some(Value::Str(text))
    }

    /// `m.insert(key, value)` and `s.insert(value)`.
    fn insert_charged(&mut self, read: &'a Read, next: usize) -> Option<usize> {
        let mut bill = self.arguments_bill(read)?;
        bill.bytes += VALUE_BYTES + budget::MAP_NODE_BYTES + places(1);
        if !self.may(bill) {
            return None;
        }
        let base = self.stack.len().checked_sub(read.stacked)?;
        let on_stack = |i: usize| i < read.stacked;
        // What the arguments hold that are made here.
        let mut made = 0;
        for i in (1..read.args.len()).filter(|i| !on_stack(*i)) {
            made += match &read.args[i].from {
                From::Literal(value) => extra(value),
                _ => {
                    let value = self.argument(read, i)?;
                    if plain(value) || !self.budget.on {
                        0
                    } else {
                        budget::copy_extra(value)
                    }
                }
            };
        }
        let lent = match self.stack.get(base) {
            Some(loan) if on_stack(0) => least_extra(loan),
            _ => 0,
        };
        let inserted = self.insert(read, next)?;
        self.steps += bill.steps;
        if self.budget.on {
            let more = match inserted.nodes {
                0 => 0,
                nodes if read.args.len() == 3 => nodes * budget::MAP_NODE_BYTES,
                nodes => nodes * budget::SET_NODE_BYTES,
            };
            let place = u64::from(inserted.new && read.args.len() == 3) * VALUE_BYTES;
            self.budget.add(made + more + place + inserted.result);
            self.budget.free(lent + inserted.gone);
        }
        Some(inserted.to)
    }

    /// [`Vm::unwrap_or`], charged as the ops are.
    pub(in super::super) fn unwrap_charged(&mut self, unwrap: &Unwrap) -> bool {
        let [.., Value::Struct { shape, fields }, fallback] = &self.stack[..] else {
            return false;
        };
        if matches!(fallback, Value::Ref { .. }) {
            return false;
        }
        let holds = matches!(shape.name.as_str(), "Option.Some" | "Result.Ok");
        let mut bill = Bill { steps: 1, bytes: 0 };
        if self
            .unwrap_bill(unwrap, fields.first(), holds, 0, &mut bill)
            .is_none()
            || !self.may(bill)
        {
            return false;
        }
        let freed = if self.budget.on {
            // The value goes on, or the fallback.
            least_extra(&self.stack[self.stack.len() - 2])
                + if holds { least_extra(fallback) } else { 0 }
        } else {
            0
        };
        if !self.unwrap_or(unwrap) {
            return false;
        }
        self.steps += bill.steps;
        if self.budget.on {
            self.budget.free(freed);
        }
        true
    }

    /// Whether `item` of a list may be moved out of it, and what the copy that
    /// the ops make costs then, in steps and in bytes; or what it costs anyway.
    fn item_bill(&self, item: &Value) -> (bool, Bill) {
        if plain(item) {
            return (false, Bill::default());
        }
        match exact(item, 3) {
            Some((steps, bytes)) => {
                let steps = if self.limited() { steps } else { 0 };
                (true, Bill { steps, bytes })
            }
            None => {
                let mut bill = Bill::default();
                self.copy_bill(item, &mut bill);
                (false, bill)
            }
        }
    }

    /// The item of this turn of a `for` loop over a list, moved out of it when it
    /// is as the ops would copy it, and its position. The answer has what the
    /// copy costs, which is charged by whoever asks once `may` says that nothing
    /// else can go wrong.
    pub(in super::super) fn turn_item(
        &mut self,
        may: impl FnOnce(&Self, u64, u64) -> bool,
    ) -> Option<(Value, usize)> {
        let Some(Loop::For { items, index, .. }) = self.loops.last() else {
            return None;
        };
        let (index, item) = (*index, items.get(*index)?);
        let (moves, bill) = self.item_bill(item);
        if !self.may(bill) || !may(self, bill.steps, bill.bytes) {
            return None;
        }
        self.steps += bill.steps;
        self.budget.add(bill.bytes);
        let Some(Loop::For { items, gone, .. }) = self.loops.last_mut() else {
            return None;
        };
        let item = items.get_mut(index)?;
        let value = if moves {
            *gone += bill.bytes;
            std::mem::replace(item, Value::Bool(false))
        } else {
            item.clone()
        };
        Some((value, index))
    }

    /// The start of a turn of a `for` loop over a list, with its scope: two ops,
    /// charged as they are.
    pub(in super::super) fn turn_charged(&mut self) -> bool {
        let Some(Loop::For {
            index,
            var,
            index_var,
            keys,
            ..
        }) = self.loops.last()
        else {
            return false;
        };
        let (next, base) = (self.slots.len(), self.base);
        let (var, index_var) = (*var, *index_var);
        let first = next + usize::from(index_var.is_some());
        if var.slot(base) != first
            || index_var.is_some_and(|var| var.slot(base) != next)
            || !self.scope_room::<true>()
        {
            return false;
        }
        // The position, or a map's key.
        let position = match (keys, index_var) {
            (_, None) => None,
            (Some(keys), Some(_)) => match keys.get(*index) {
                Some(key) => Some(key.clone()),
                None => return false,
            },
            (None, Some(_)) => Some(Value::Int(*index as i64)),
        };
        let mut bill = Bill { steps: 2, bytes: 0 };
        // The table has room for both from the first on.
        let bound =
            |var: Var| VALUE_BYTES + BINDING_BYTES + self.var_names[var.name as usize].len() as u64;
        bill.bytes += table_room(1) as u64 * SLOT_BYTES + bound(var);
        if let (Some(key), Some(var)) = (&position, index_var) {
            self.copy_bill(key, &mut bill);
            bill.bytes += bound(var);
        }
        let may = |vm: &Self, steps: u64, bytes: u64| {
            vm.may(Bill {
                steps: bill.steps + steps,
                bytes: bill.bytes + bytes,
            })
        };
        let Some((value, _)) = self.turn_item(may) else {
            return false;
        };
        self.push_scope();
        if let (Some(var), Some(at)) = (index_var, position) {
            self.push_slot(var, at, false);
        }
        self.push_slot(var, value, false);
        self.steps += bill.steps;
        self.budget.add(bill.bytes);
        true
    }

    /// Push a literal text, or another literal that `ops` ops make.
    pub(in super::super) fn literal_charged(&mut self, value: &Value, ops: u32) -> bool {
        let steps = u64::from(ops) + if self.limited() { weight(value) } else { 0 };
        let bytes = extra(value);
        let bill = Bill {
            steps,
            bytes: 2 * (bytes + BLOCK_BYTES),
        };
        // Two of them may lie there at once.
        if self.budget.on && self.stack.capacity() - self.stack.len() < 2 || !self.may(bill) {
            return false;
        }
        self.stack.push(literal_copy(value));
        self.steps += steps;
        self.budget.add(bytes);
        true
    }

    /// [`Vm::lend_place`], charged as the ops are.
    pub(in super::super) fn lend_charged(&mut self, place: &Place) -> bool {
        let mut bill = Bill {
            steps: place.ops as u64,
            bytes: 0,
        };
        let more = place.steps.len() + 1;
        if self.budget.on && self.stack.capacity() - self.stack.len() < more
            || self.place_bill(place, &mut bill).is_none()
            || !self.may(bill)
            || !self.lend_place::<true>(place)
        {
            return false;
        }
        self.steps += bill.steps;
        if self.budget.on {
            let held = self.stack.last().map_or(0, extra);
            self.budget.add(held);
        }
        true
    }

    /// [`Vm::write_place`], charged as the op is.
    pub(in super::super) fn write_charged(&mut self, place: &Place) -> bool {
        if !self.may(Bill { steps: 1, bytes: 0 }) {
            return false;
        }
        let Some(gone) = self.write_place::<true>(place) else {
            return false;
        };
        self.steps += 1;
        if self.budget.on {
            self.budget.free(gone);
        }
        true
    }
}

/// The steps and the bytes of a copy of `value`, when the value has no more room
/// than the copy would have, and holds only texts and lists.
fn exact(value: &Value, depth: u32) -> Option<(u64, u64)> {
    match value {
        Value::Str(text) if text.capacity() == text.len() => {
            Some((text.len() as u64 / 1024, budget::text_bytes(text)))
        }
        Value::Array(items)
        | Value::Struct {
            fields: Fields(items),
            ..
        } if depth > 0 && items.capacity() == items.len() => {
            let count = items.len() as u64;
            let mut bytes = budget::room_bytes(items.len(), items.len()) + count * VALUE_BYTES;
            let mut steps = count;
            for item in items.iter().filter(|item| !plain(item)) {
                let (more, held) = exact(item, depth - 1)?;
                steps += more;
                bytes += held;
            }
            Some((steps, bytes))
        }
        _ => None,
    }
}

/// What [`Vm::insert`] did, for the memory estimate.
pub(super) struct Inserted {
    /// Where to go on.
    pub(super) to: usize,
    /// Whether the entry is new, and how many nodes the tree has more.
    pub(super) new: bool,
    pub(super) nodes: u64,
    /// What certainly went: a key that was there already, and the value it had.
    pub(super) gone: u64,
    /// What the result has that was not there before.
    pub(super) result: u64,
}

/// How many operands lie on the stack at once, besides those there before,
/// while the ops bring the arguments of a read.
pub(super) fn deep(args: &[Arg], stacked: usize) -> usize {
    let each = args.iter().enumerate().skip(stacked);
    let most = each.map(|(i, arg)| {
        let own = match &arg.from {
            From::Stack => 0,
            // `Str("") Str(text) Concat`.
            From::Literal(_) => 2,
            From::Place(place) => place
                .steps
                .iter()
                .filter(|step| matches!(step, Step::Index(Index::Int(_) | Index::Var(_))))
                .count()
                .max(1),
        };
        i - stacked + own
    });
    most.max().unwrap_or(0)
}

/// What a key takes that goes: nothing for one that is no text.
pub(super) fn key_held(key: &MapKey) -> u64 {
    budget::key_text(key)
}
