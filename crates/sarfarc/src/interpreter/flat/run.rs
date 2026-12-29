//! Running the instructions.

use std::rc::Rc;

use super::super::budget::{
    extra, least_extra, plain, text_held, BLOCK_BYTES, LOOP_BYTES, VALUE_BYTES,
};
use super::super::hot::{let_go, most_grown, part_of, push_int};
use super::super::ops::Loop;
use super::super::reads::FieldAt;
use super::super::record::{places, text_size};
use super::super::slots::Slot;
use super::super::value::{display_value, Fields, MapKey, Steps, Value};
use super::super::{Frame, Loops, Vm};
use super::{
    amount, Arg, Calc, CalcRound, Called, Door, Entering, Flat, Ins, Kind, Reg, Source, Unit,
    VariantOf, HOT, LOAN_NAME, NESTED, NONE, WINDOW,
};
use crate::ast::BinOp;
use crate::date::Date;
use crate::decimal::Rounding;

/// `a op b` of two floats in registers, for an `op` that compares: `==` as
/// numbers, the others in the total order, as the ops do.
pub(super) fn float_test(op: BinOp, a: i64, b: i64) -> bool {
    let (a, b) = (f64::from_bits(a as u64), f64::from_bits(b as u64));
    match op {
        BinOp::Eq => a == b,
        BinOp::NotEq => a != b,
        BinOp::Lt => a.total_cmp(&b).is_lt(),
        BinOp::LtEq => a.total_cmp(&b).is_le(),
        BinOp::Gt => a.total_cmp(&b).is_gt(),
        _ => a.total_cmp(&b).is_ge(),
    }
}

/// `a op b` of two floats, unless it is an error.
#[inline(never)]
fn float(op: BinOp, a: i64, b: i64) -> Option<i64> {
    let (x, y) = (f64::from_bits(a as u64), f64::from_bits(b as u64));
    let value = match op {
        BinOp::Add => x + y,
        BinOp::Sub => x - y,
        BinOp::Mul => x * y,
        BinOp::Div | BinOp::Rem if y == 0.0 => return None,
        BinOp::Div => x / y,
        BinOp::Rem => x % y,
        _ => return Some(i64::from(float_test(op, a, b))),
    };
    value.is_finite().then_some(value.to_bits() as i64)
}

// What takes some work is not in the loop below, which must stay small.

#[inline(never)]
fn dec_test(op: BinOp, a: i64, b: i64) -> bool {
    amount::ordered(op, amount::dec_cmp(a, b))
}

#[inline(never)]
fn money_mul(m: i64, by: i64, rounding: Rounding) -> Option<i64> {
    amount::money_mul(m, by, rounding)
}

#[inline(never)]
fn money_of(d: i64, currency: u8, rounding: Option<Rounding>) -> Option<i64> {
    amount::money_of(d, currency, rounding)
}

#[inline(never)]
fn dec_round(d: i64, places: u8, rounding: Rounding) -> Option<i64> {
    amount::dec_round(d, places, rounding)
}

/// [`Ins::Calc`]. `None` for an error, and for what does not fit.
#[inline(never)]
fn calculated(calc: Calc, a: i64, b: i64) -> Option<i64> {
    let date = |cell: i64| Date::from_ordinal(cell).ok();
    Some(match calc {
        Calc::DecDiv => amount::dec_div(a, b)?,
        Calc::DecRem => amount::dec_rem(a, b)?,
        Calc::DecNeg => amount::dec_neg(a)?,
        Calc::MoneyNeg => amount::money_neg(a)?,
        // The low bits are of no sign.
        Calc::DecAbs if a < 0 => amount::dec_neg(a)?,
        Calc::MoneyAbs if a < 0 => amount::money_neg(a)?,
        Calc::DecAbs | Calc::MoneyAbs => a,
        // As `<=` says, so that of two equal ones it is the same one.
        Calc::DecMin if amount::dec_cmp(a, b).is_le() => a,
        Calc::DecMax if amount::dec_cmp(a, b).is_gt() => a,
        Calc::MoneyMin if amount::money_cmp(a, b)?.is_le() => a,
        Calc::MoneyMax if amount::money_cmp(a, b)?.is_gt() => a,
        Calc::DecMin | Calc::DecMax | Calc::MoneyMin | Calc::MoneyMax => b,
        Calc::DecSign => amount::dec(a).signum(),
        Calc::MoneySign => amount::money(a).signum(),
        Calc::Days => b - a,
        Calc::AddDays => date(a)?.add_days(b).ok()?.ordinal(),
        Calc::Year => date(a)?.year(),
        Calc::Month => date(a)?.month(),
        Calc::Day => date(a)?.day(),
        Calc::Weekday => date(a)?.weekday(),
    })
}

/// [`Ins::CalcRound`]: `places`, or the register `third`.
#[inline(never)]
fn calculated_round(
    calc: CalcRound,
    rounding: Rounding,
    a: i64,
    b: i64,
    places: u8,
    third: i64,
) -> Option<i64> {
    match calc {
        CalcRound::DecMul => amount::dec_mul_round(a, b, places, rounding),
        CalcRound::DecDiv => amount::dec_div_round(a, b, places, rounding),
        CalcRound::MoneyDiv => amount::money_div(a, b, rounding),
        CalcRound::MoneyRound => amount::money_round(a, places, rounding),
        CalcRound::Prorate => amount::prorate(a, b, third, rounding),
    }
}

/// The most that starting a loop adds to the memory estimate, but for the
/// names of its variables, which are counted twice here.
const LOOP: u64 = 4 * LOOP_BYTES + 1024;

/// The text of a plain value is shorter: a float's has at most 24 bytes, a
/// decimal's 42, and an amount's its code besides.
const LONGEST_TEXT: usize = 64;

/// The calls there is always room for.
const CALLS: usize = 64;

/// No `return` ran.
const NO_RETURN: u32 = u32::MAX;

/// How a region ended.
enum End {
    /// The instruction there leaves.
    Left(usize),
    /// Some of the ops of that group ran, up to one that must run.
    Part(usize, usize),
    /// The function of the region returned.
    Returned,
}

/// A region that leaves so many times, with fewer than [`FEW`] turns and calls
/// each, is not tried again before its head was passed [`REST`] times, and
/// twice as often each time that happens.
const OFTEN: u32 = 24;
const FEW: u64 = 12;
const REST: u32 = if cfg!(sarfar_eager) { 2 } else { 1000 };

impl<'a> Vm<'a> {
    /// Run a region whose variables are in registers.
    pub(super) fn run_region(&mut self, flat: &mut Flat, door: u32) {
        let Door {
            unit: region,
            start,
            bytes: entry_bytes,
            ..
        } = flat.doors[door as usize];
        let counts = self.metered();
        let max_steps = self.max_steps;
        if counts {
            // Until the end, as if the limit were met when so few steps are
            // left that a jump back or a call may not be reached any more.
            if self.limited() {
                self.max_steps -= flat.longest;
            }
            let unit = &flat.units[region as usize];
            if self.budget.on {
                self.budget.add(unit.needs.bytes);
                self.budget.free(entry_bytes);
            }
        }
        let mut turns = 0u64;
        let mut returned = NO_RETURN;
        // The registers and the position where it ends.
        let mut base = 0usize;
        let plain = flat.units[region as usize].plain;
        let (base, turns, returned) = (&mut base, &mut turns, &mut returned);
        let end = match (plain, counts) {
            (true, false) => self.run_code::<true, false>(flat, start, base, turns, returned),
            (false, false) => self.run_code::<false, false>(flat, start, base, turns, returned),
            (true, true) => self.run_code::<true, true>(flat, start, base, turns, returned),
            (false, true) => self.run_code::<false, true>(flat, start, base, turns, returned),
        };
        let (base, turns, returned) = (*base, *turns, *returned);
        if counts {
            self.max_steps = max_steps;
            if self.budget.on {
                // What each frame really takes is added as it is made.
                let mut bytes = flat.units[region as usize].needs.bytes;
                for call in &flat.calls {
                    bytes += match flat.code[call.pc as usize] {
                        Ins::CallCounted(id) => flat.crossings[id as usize].needs.bytes,
                        Ins::CallFramed(id) => {
                            let unit = flat.entering[id as usize].unit;
                            flat.units[unit as usize].needs.bytes
                        }
                        _ => 0,
                    };
                }
                self.budget.free(bytes);
            }
        }
        // The last `return` that ran, for a broken `ensures`; one of the
        // prelude only passes on what another returned.
        if let Some(span) = flat.returns.get(returned as usize) {
            self.returned = Some(*span);
        }
        match end {
            End::Left(pc) => {
                let point = &flat.points[flat.at[pc] as usize];
                self.restore(flat, (point, point.ip as usize), base);
                if let (Ins::LeaveFor(door), Some(frame)) = (flat.code[pc], self.frames.last_mut())
                {
                    frame.again = door + 1;
                }
            }
            End::Part(group, ip) => {
                self.restore(flat, (&flat.groups[group].point, ip), base);
            }
            End::Returned => {}
        }
        let unit = &mut flat.units[region as usize];
        unit.left += 1;
        unit.turns += turns;
        if unit.left >= OFTEN {
            if unit.turns < u64::from(unit.left) * FEW {
                let rest = REST << unit.rests.min(16);
                match self.heat.get_mut(unit.head as usize) {
                    Some(heat) if *heat == HOT => {
                        *heat = HOT + rest;
                        unit.rests += 1;
                    }
                    Some(_) => {}
                    None => unit.rests += 1,
                }
                unit.skips = rest;
            }
            unit.left = 0;
            unit.turns = 0;
        }
    }

    /// `PLAIN`: the region has no instruction that needs more than registers.
    /// Then there is less to keep at hand, and it runs faster.
    #[inline(never)]
    fn run_code<const PLAIN: bool, const COUNTS: bool>(
        &mut self,
        flat: &mut Flat,
        start: u32,
        at: &mut usize,
        count: &mut u64,
        returned: &mut u32,
    ) -> End {
        // How many calls may still nest.
        let deepest = (self.limit as usize + 1).saturating_sub(self.frames.len() + NESTED);
        // The scopes and the operands of the frames around the running one.
        let (mut scopes, mut stack) = (0, 0);
        if COUNTS {
            if let Some(frame) = self.frames.last() {
                (scopes, stack) = (frame.scope_base, frame.stack_base);
            }
        }
        if flat.calls.len() < CALLS.min(deepest) {
            flat.calls
                .resize(CALLS.min(deepest), Called { pc: 0, base: 0 });
        }
        flat.calls.truncate(deepest);
        let Flat {
            code,
            costs,
            crossings,
            groups,
            wide,
            texts,
            shown,
            paths,
            variants,
            makes,
            entering,
            units,
            loops,
            returns,
            regs,
            calls,
            ..
        } = flat;
        let code: &[Ins] = code;
        // As many as there are instructions, so that one check is enough.
        let costs = &costs[..code.len()];
        let mut base = 0usize;
        // The frames when it began: those of calls without one are not there.
        let frames = self.frames.len();
        // How many calls are running.
        let mut depth = 0usize;
        let mut pc = start as usize;
        let mut turns = 0u64;
        let mut last = NO_RETURN;
        let end = 'frame: loop {
            // So many registers that a number of 8 bits is always one.
            let Some(r) = regs
                .get_mut(base..base + WINDOW)
                .and_then(|regs| regs.first_chunk_mut::<WINDOW>())
            else {
                more(regs, base);
                continue;
            };
            let func = match PLAIN {
                true => 0,
                false => self.frames.last().map_or(0, |frame| frame.func),
            };
            macro_rules! leave {
                () => {{
                    if COUNTS {
                        self.steps -= u64::from(costs.get(pc).map_or(0, |cost| cost.own));
                    }
                    break 'frame End::Left(pc);
                }};
            }
            // Before a jump back, a call, or a return: there are steps left up to the
            // next one.
            macro_rules! go_on {
                () => {
                    if COUNTS && self.steps >= self.max_steps {
                        leave!()
                    }
                };
            }
            macro_rules! behind {
                ($var:expr) => {
                    if COUNTS {
                        // Following a long path costs steps.
                        self.value_of_var(u32::from($var))
                    } else {
                        self.value_behind($var as usize)
                    }
                };
            }
            macro_rules! need {
                ($value:expr) => {
                    match $value {
                        Some(value) => value,
                        None => leave!(),
                    }
                };
            }
            macro_rules! get {
                ($reg:expr) => {
                    r[$reg as usize]
                };
            }
            macro_rules! set {
                ($reg:expr, $value:expr) => {{
                    let value = $value;
                    r[$reg as usize] = value;
                }};
            }
            macro_rules! jump {
                ($holds:expr, $to:expr) => {
                    if $holds {
                        pc = $to as usize;
                        continue;
                    }
                };
            }
            loop {
                let Some(ins) = code.get(pc) else { leave!() };
                if COUNTS {
                    self.steps += u64::from(costs[pc].all);
                }
                match *ins {
                    Ins::Int(to, n) => set!(to, i64::from(n)),
                    Ins::Wide(to, id) => set!(to, wide[id as usize]),
                    Ins::Mov(to, a) => set!(to, get!(a)),
                    Ins::Add(to, a, b) => set!(to, need!(get!(a).checked_add(get!(b)))),
                    Ins::Sub(to, a, b) => set!(to, need!(get!(a).checked_sub(get!(b)))),
                    Ins::Mul(to, a, b) => set!(to, need!(get!(a).checked_mul(get!(b)))),
                    Ins::Div(to, a, b) => set!(to, need!(get!(a).checked_div(get!(b)))),
                    Ins::Rem(to, a, b) => set!(to, need!(get!(a).checked_rem(get!(b)))),
                    Ins::AddInt(to, a, n) => set!(to, need!(get!(a).checked_add(i64::from(n)))),
                    Ins::MulInt(to, a, n) => set!(to, need!(get!(a).checked_mul(i64::from(n)))),
                    Ins::DivInt(to, a, n) => set!(to, need!(get!(a).checked_div(i64::from(n)))),
                    Ins::RemInt(to, a, n) => set!(to, need!(get!(a).checked_rem(i64::from(n)))),
                    Ins::DivBits(to, a, bits) => {
                        let a = get!(a);
                        let mask = (1i64 << (bits & 63)) - 1;
                        set!(to, (a + (a >> 63 & mask)) >> (bits & 63));
                    }
                    Ins::RemBits(to, a, bits) => {
                        let a = get!(a);
                        let mask = (1i64 << (bits & 63)) - 1;
                        let up = a >> 63 & mask;
                        set!(to, ((a + up) & mask) - up);
                    }
                    Ins::DivWhole(to, a, b) => {
                        let (a, b) = (get!(a), get!(b));
                        if a.checked_rem(b) != Some(0) {
                            leave!()
                        }
                        set!(to, need!(a.checked_div(b)));
                    }
                    Ins::Neg(to, a) => set!(to, need!(get!(a).checked_neg())),
                    Ins::Abs(to, a) => set!(to, need!(get!(a).checked_abs())),
                    Ins::Min(to, a, b) => set!(to, get!(a).min(get!(b))),
                    Ins::Max(to, a, b) => set!(to, get!(a).max(get!(b))),
                    Ins::Not(to, a) => set!(to, i64::from(get!(a) == 0)),
                    Ins::Lt(to, a, b) => set!(to, i64::from(get!(a) < get!(b))),
                    Ins::Le(to, a, b) => set!(to, i64::from(get!(a) <= get!(b))),
                    Ins::Eq(to, a, b) => set!(to, i64::from(get!(a) == get!(b))),
                    Ins::Ne(to, a, b) => set!(to, i64::from(get!(a) != get!(b))),
                    Ins::TestInt(op, to, a, n) => {
                        let (a, n) = (get!(a), i64::from(n));
                        let holds = match op {
                            BinOp::Eq => a == n,
                            BinOp::NotEq => a != n,
                            BinOp::Lt => a < n,
                            BinOp::LtEq => a <= n,
                            BinOp::Gt => a > n,
                            _ => a >= n,
                        };
                        set!(to, i64::from(holds));
                    }
                    Ins::Float(op, to, a, b) => set!(to, need!(float(op, get!(a), get!(b)))),
                    Ins::NegFloat(to, a) => {
                        set!(to, (-f64::from_bits(get!(a) as u64)).to_bits() as i64)
                    }
                    Ins::DecAdd(to, a, b) => {
                        set!(to, need!(amount::dec_add(get!(a), get!(b))))
                    }
                    Ins::DecSub(to, a, b) => {
                        set!(to, need!(amount::dec_sub(get!(a), get!(b))))
                    }
                    Ins::DecMul(to, a, b) => {
                        set!(to, need!(amount::dec_mul(get!(a), get!(b))))
                    }
                    Ins::DecTest(op, to, a, b) => {
                        set!(to, i64::from(dec_test(op, get!(a), get!(b))))
                    }
                    Ins::IfDec(op, a, b, to) => jump!(dec_test(op, get!(a), get!(b)), to),
                    Ins::MoneyAdd(to, a, b) => {
                        set!(to, need!(amount::money_add(get!(a), get!(b))))
                    }
                    Ins::MoneySub(to, a, b) => {
                        set!(to, need!(amount::money_sub(get!(a), get!(b))))
                    }
                    Ins::MoneyTimes(to, a, b) => {
                        set!(to, need!(amount::money_times(get!(a), get!(b))))
                    }
                    Ins::MoneyTest(op, to, a, b) => {
                        let order = need!(amount::money_cmp(get!(a), get!(b)));
                        set!(to, i64::from(amount::ordered(op, order)));
                    }
                    Ins::IfMoney(op, a, b, to) => {
                        let order = need!(amount::money_cmp(get!(a), get!(b)));
                        jump!(amount::ordered(op, order), to);
                    }
                    Ins::MoneyMul(rounding, to, a, b) => {
                        set!(to, need!(money_mul(get!(a), get!(b), rounding)))
                    }
                    Ins::MoneyOf(rounding, to, a, currency) => {
                        set!(to, need!(money_of(get!(a), currency, rounding)))
                    }
                    Ins::Amount(to, a) => set!(to, need!(amount::amount(get!(a)))),
                    Ins::DecOfInt(to, a) => set!(to, need!(amount::dec_of_int(get!(a)))),
                    Ins::DecRound(rounding, to, a, places) => {
                        set!(to, need!(dec_round(get!(a), places, rounding)))
                    }
                    Ins::Calc(calc, to, a, b) => {
                        set!(to, need!(calculated(calc, get!(a), get!(b))))
                    }
                    Ins::CalcRound(calc, rounding, to, a, b, c) => {
                        let third = get!(c);
                        set!(
                            to,
                            need!(calculated_round(calc, rounding, get!(a), get!(b), c, third))
                        )
                    }
                    Ins::Currency(a, currency) => {
                        if amount::currency_of(get!(a)) != currency {
                            leave!()
                        }
                    }
                    Ins::Jump(to) => jump!(true, to),
                    Ins::Again(to) => {
                        go_on!();
                        turns += 1;
                        jump!(true, to);
                    }
                    Ins::If(a, to) => jump!(get!(a) != 0, to),
                    Ins::IfNot(a, to) => jump!(get!(a) == 0, to),
                    Ins::IfLt(a, b, to) => jump!(get!(a) < get!(b), to),
                    Ins::IfLe(a, b, to) => jump!(get!(a) <= get!(b), to),
                    Ins::IfEq(a, b, to) => jump!(get!(a) == get!(b), to),
                    Ins::IfNe(a, b, to) => jump!(get!(a) != get!(b), to),
                    Ins::IfLtInt(a, n, to) => jump!(get!(a) < i64::from(n), to),
                    Ins::IfLeInt(a, n, to) => jump!(get!(a) <= i64::from(n), to),
                    Ins::IfGtInt(a, n, to) => jump!(get!(a) > i64::from(n), to),
                    Ins::IfGeInt(a, n, to) => jump!(get!(a) >= i64::from(n), to),
                    Ins::IfEqInt(a, n, to) => jump!(get!(a) == i64::from(n), to),
                    Ins::IfNeInt(a, n, to) => jump!(get!(a) != i64::from(n), to),
                    Ins::Range(first, to) => jump!(get!(first) > get!(first.wrapping_add(1)), to),
                    Ins::RangeBelow(first, to) => {
                        let last = first.wrapping_add(1);
                        jump!(get!(first) >= get!(last), to);
                        // More than the first, so there is one below it.
                        set!(last, get!(last) - 1);
                    }
                    Ins::Next(reg, var, to) => {
                        go_on!();
                        let now = get!(reg);
                        if now != get!(reg.wrapping_add(1)) {
                            turns += 1;
                            // Never past the last.
                            set!(reg, now.wrapping_add(1));
                            set!(var, now.wrapping_add(1));
                            jump!(true, to);
                        }
                    }
                    Ins::Repeat(left, a, to) => {
                        let n = get!(a);
                        if n < 0 {
                            leave!()
                        }
                        jump!(n == 0, to);
                        set!(left, n);
                    }
                    Ins::Repeated(left, to) => {
                        go_on!();
                        let n = get!(left) - 1;
                        set!(left, n);
                        turns += 1;
                        jump!(n != 0, to);
                    }
                    Ins::Call(first, callee) => {
                        let call = Called {
                            pc: pc as u32,
                            base: base as u32,
                        };
                        match calls.get_mut(depth) {
                            Some(place) => *place = call,
                            None if depth < deepest => calls.push(call),
                            None => leave!(),
                        }
                        depth += 1;
                        turns += 1;
                        base += first as usize;
                        pc = callee as usize;
                        continue 'frame;
                    }
                    Ins::CallCounted(id) => {
                        go_on!();
                        let crossing = &crossings[id as usize];
                        let needs = &crossing.needs;
                        let (there, held) = (scopes + crossing.scopes, stack + crossing.stack);
                        // The lists must not grow here: their room counts.
                        let frames = frames + depth + 1 + needs.frames;
                        let room = !self.budget.on
                            || frames <= self.frames.capacity()
                                && there + needs.scopes <= self.scopes.capacity()
                                && held + needs.stack <= self.stack.capacity()
                                && !self.budget.due(needs.bytes);
                        if depth >= deepest || !room {
                            leave!()
                        }
                        (scopes, stack) = (there, held);
                        self.budget.add(needs.bytes);
                        let call = Called {
                            pc: pc as u32,
                            base: base as u32,
                        };
                        match calls.get_mut(depth) {
                            Some(place) => *place = call,
                            None => calls.push(call),
                        }
                        depth += 1;
                        turns += 1;
                        base += crossing.base as usize;
                        pc = crossing.to as usize;
                        continue 'frame;
                    }
                    Ins::Return(a, id) => {
                        // Many calls may return in a row, each with ops of its
                        // own to run after that.
                        go_on!();
                        set!(0u8, get!(a));
                        last = id;
                        depth = depth.wrapping_sub(1);
                        let Some(call) = calls.get(depth) else {
                            leave!()
                        };
                        base = call.base as usize;
                        pc = call.pc as usize + 1;
                        if COUNTS {
                            if let Ins::CallCounted(id) = code[pc - 1] {
                                let crossing = &crossings[id as usize];
                                scopes -= crossing.scopes;
                                stack -= crossing.stack;
                                self.budget.free(crossing.needs.bytes);
                            }
                        }
                        continue 'frame;
                    }
                    Ins::ReturnOn(a, id) => {
                        // Many calls may return in a row, each with ops of its
                        // own to run after that.
                        go_on!();
                        set!(0u8, get!(a));
                        note(returns, &mut last, id, self.returned.is_some());
                        depth = depth.wrapping_sub(1);
                        let Some(call) = calls.get(depth) else {
                            leave!()
                        };
                        base = call.base as usize;
                        pc = call.pc as usize + 1;
                        if COUNTS {
                            if let Ins::CallCounted(id) = code[pc - 1] {
                                let crossing = &crossings[id as usize];
                                scopes -= crossing.scopes;
                                stack -= crossing.stack;
                                self.budget.free(crossing.needs.bytes);
                            }
                        }
                        continue 'frame;
                    }
                    Ins::ReturnOut(kind, a, id) => {
                        let value = self.plain_value(kind, get!(a));
                        note(returns, &mut last, id, self.returned.is_some());
                        self.return_out(value);
                        break 'frame End::Returned;
                    }
                    Ins::ReturnTop(id) => {
                        let value = need!(self.stack.pop());
                        note(returns, &mut last, id, self.returned.is_some());
                        self.return_out(value);
                        break 'frame End::Returned;
                    }
                    Ins::Leave | Ins::LeaveFor(_) | Ins::CallLeaf(..) => leave!(),
                    Ins::Note(id) => last = id,
                    _ if PLAIN => leave!(),
                    Ins::CallFramed(id) => {
                        go_on!();
                        let entering = &entering[id as usize];
                        let callee = &units[entering.unit as usize];
                        let (there, held) = (scopes + entering.scopes, stack + entering.stack);
                        if COUNTS {
                            // As for a call without a frame.
                            let needs = &callee.needs;
                            let room = !self.budget.on
                                || frames + depth + 1 + needs.frames <= self.frames.capacity()
                                    && there + needs.scopes <= self.scopes.capacity()
                                    && held + needs.stack <= self.stack.capacity()
                                    && !self.budget.due(needs.bytes);
                            if !room {
                                leave!()
                            }
                        }
                        if depth >= deepest || !self.enter_framed::<COUNTS>(entering, callee, r) {
                            leave!()
                        }
                        if COUNTS {
                            (scopes, stack) = (there, held);
                            self.budget.add(callee.needs.bytes);
                        }
                        let call = Called {
                            pc: pc as u32,
                            base: base as u32,
                        };
                        match calls.get_mut(depth) {
                            Some(place) => *place = call,
                            None => calls.push(call),
                        }
                        depth += 1;
                        turns += 1;
                        base += entering.base as usize;
                        pc = callee.start as usize;
                        continue 'frame;
                    }
                    Ins::Back(..) | Ins::BackTop(_) => {
                        go_on!();
                        let (value, id) = match *ins {
                            Ins::Back(kind, a, id) if depth == 0 => {
                                (Some(self.plain_value(kind, get!(a))), id)
                            }
                            Ins::Back(_, a, id) => {
                                set!(0u8, get!(a));
                                (None, id)
                            }
                            Ins::BackTop(id) => (Some(need!(self.stack.pop())), id),
                            _ => leave!(),
                        };
                        note(returns, &mut last, id, self.returned.is_some());
                        if depth == 0 {
                            // It was entered by a door of its own.
                            self.return_out(need!(value));
                            break 'frame End::Returned;
                        }
                        self.leave_framed(value);
                        depth -= 1;
                        let call = need!(calls.get(depth));
                        base = call.base as usize;
                        pc = call.pc as usize + 1;
                        if COUNTS {
                            if let Ins::CallFramed(id) = code[pc - 1] {
                                let entering = &entering[id as usize];
                                scopes -= entering.scopes;
                                stack -= entering.stack;
                                let needs = &units[entering.unit as usize].needs;
                                self.budget.free(needs.bytes);
                            }
                        }
                        continue 'frame;
                    }
                    Ins::Room(count) => {
                        if !self.loop_room(count) {
                            leave!()
                        }
                    }
                    Ins::Lendable(var) => {
                        let plain = match self.slots.get(self.base + var as usize) {
                            Some(Slot {
                                value: Some(Value::Ref { name, path, .. }),
                                ..
                            }) => path.is_empty() && name.len() <= LOAN_NAME,
                            Some(slot) => self.var_names[slot.name as usize].len() <= LOAN_NAME,
                            None => false,
                        };
                        if !plain {
                            leave!()
                        }
                    }
                    Ins::Ops(id) => {
                        let group = &groups[id as usize];
                        let went =
                            self.run_part::<COUNTS>(group.from as usize, group.until as usize);
                        if went != group.until as usize {
                            let jump = group.jumps.iter().find(|(ip, _)| *ip as usize == went);
                            match jump {
                                Some((_, to)) => jump!(true, *to),
                                None => break 'frame End::Part(id as usize, went),
                            }
                        }
                    }
                    Ins::Read(id) => {
                        let group = &groups[id as usize];
                        let read = self.funcs[func].fast.read(group.read);
                        match self.read_in_place::<COUNTS>(read, group.from as usize) {
                            Some(went) if went == group.until as usize => {}
                            Some(went) => {
                                let mut jumps = group.jumps.iter();
                                match jumps.find(|(ip, _)| *ip as usize == went) {
                                    Some((_, to)) => jump!(true, *to),
                                    None => break 'frame End::Part(id as usize, went),
                                }
                            }
                            None => break 'frame End::Part(id as usize, group.from as usize),
                        }
                    }
                    Ins::Text(id) => {
                        let text = &texts[id as usize];
                        let mut whole = String::new();
                        if COUNTS {
                            // The room that the ops give it.
                            if self.budget.due(4 * text_size(text.len() as u64)) {
                                leave!()
                            }
                            whole.push_str(text);
                            self.budget.add(text_held(&whole));
                        } else {
                            // Room for a short value costs no more than none.
                            whole.reserve_exact(text.len().max(24));
                            whole.push_str(text);
                        }
                        self.stack.push(Value::Str(whole));
                    }
                    Ins::AddText(_) | Ins::AddPlain(..) if COUNTS => {
                        // No plain value has a longer text.
                        let len = match *ins {
                            Ins::AddText(id) => texts[id as usize].len(),
                            _ => LONGEST_TEXT,
                        };
                        let Some(Value::Str(whole)) = self.stack.last() else {
                            leave!()
                        };
                        let held = text_held(whole);
                        if self
                            .budget
                            .due(text_size(len as u64) + most_grown(whole, len))
                        {
                            leave!()
                        }
                        let value = match *ins {
                            Ins::AddPlain(kind, a) => self.plain_value(kind, get!(a)),
                            _ => Value::Bool(false),
                        };
                        let Some(Value::Str(whole)) = self.stack.last_mut() else {
                            leave!()
                        };
                        // In one piece each, as the ops do.
                        match (*ins, value) {
                            (Ins::AddText(id), _) => whole.push_str(&texts[id as usize]),
                            (_, Value::Int(n)) => push_int(whole, n),
                            (_, value) => whole.push_str(&display_value(&value)),
                        }
                        let more = text_held(whole).saturating_sub(held);
                        self.budget.add(more);
                    }
                    Ins::AddText(id) => {
                        let Some(Value::Str(whole)) = self.stack.last_mut() else {
                            leave!()
                        };
                        whole.push_str(&texts[id as usize]);
                    }
                    Ins::AddPlain(kind, a) => {
                        let Some(Value::Str(whole)) = self.stack.last_mut() else {
                            leave!()
                        };
                        match kind {
                            Kind::Int => push_int(whole, get!(a)),
                            Kind::Bool => {
                                whole.push_str(if get!(a) != 0 { "true" } else { "false" })
                            }
                            Kind::Float => {
                                let value = Value::Float(f64::from_bits(get!(a) as u64));
                                whole.push_str(&display_value(&value));
                            }
                            kind => {
                                let value = self.plain_value(kind, get!(a));
                                let Some(Value::Str(whole)) = self.stack.last_mut() else {
                                    leave!()
                                };
                                whole.push_str(&display_value(&value));
                            }
                        }
                    }
                    Ins::AddTop if COUNTS => {
                        let [.., Value::Str(whole), value] = &self.stack[..] else {
                            leave!()
                        };
                        let len = match value {
                            Value::Str(text) => text.len(),
                            _ => LONGEST_TEXT,
                        };
                        // A longer one costs more steps than its ops.
                        let bytes = text_size(len as u64) + most_grown(whole, len);
                        if len >= 1024 || self.budget.due(bytes) {
                            leave!()
                        }
                        let held = text_held(whole) + least_extra(value);
                        if !self.show_last() {
                            leave!()
                        }
                        if let Some(Value::Str(whole)) = self.stack.last() {
                            let now = text_held(whole);
                            self.budget.add(now.saturating_sub(held));
                            self.budget.free(held.saturating_sub(now));
                        }
                    }
                    Ins::AddTop => {
                        if !self.show_last() {
                            leave!()
                        }
                    }
                    Ins::Show(id) => {
                        let shown = shown[id as usize];
                        let value = self.plain_value(shown.kind, get!(shown.at));
                        let slot = Slot {
                            value: Some(value),
                            name: shown.local.name,
                            mutable: shown.local.mutable,
                            bound: true,
                        };
                        self.put_slot(shown.at, slot);
                    }
                    Ins::Get(kind, to, var) => {
                        let value = behind!(var);
                        set!(to, need!(value.and_then(|value| kind.cell(value))));
                    }
                    Ins::Part(kind, to, var, path) => {
                        let whole = need!(behind!(var));
                        let part = part_of(whole, &paths[path as usize]);
                        set!(to, need!(part.and_then(|part| kind.cell(part))));
                    }
                    Ins::PartAt(kind, to, var, index, path) => {
                        let Some(Value::Array(items)) = behind!(var) else {
                            leave!()
                        };
                        let item = usize::try_from(get!(index)).ok();
                        let item = need!(item.and_then(|index| items.get(index)));
                        let part = part_of(item, &paths[path as usize]);
                        set!(to, need!(part.and_then(|part| kind.cell(part))));
                    }
                    Ins::PartWhole(kind, to, var, path) => {
                        let whole = need!(behind!(var));
                        let part = part_of(whole, &paths[path as usize]);
                        let cell = need!(part.and_then(|part| kind.cell(part)));
                        let steps = need!(self.copy_not_made(whole));
                        self.steps += steps;
                        set!(to, cell);
                    }
                    Ins::IfNotVariant(var, id, to) => {
                        let variant = &variants[id as usize];
                        let whole = need!(behind!(var));
                        let is = need!(is_variant(whole, variant, paths));
                        jump!(!is, to);
                    }
                    Ins::IfNotVariantWhole(var, id, to) => {
                        let variant = &variants[id as usize];
                        let whole = need!(behind!(var));
                        let is = need!(is_variant(whole, variant, paths));
                        let steps = need!(self.copy_not_made(whole));
                        self.steps += steps;
                        jump!(!is, to);
                    }
                    Ins::SetPart(kind, var, a, path) => {
                        let value = self.plain_value(kind, get!(a));
                        if !self.set_part(var, None, &paths[path as usize], value) {
                            leave!()
                        }
                    }
                    Ins::SetPartAt(kind, var, index, a, path) => {
                        let value = self.plain_value(kind, get!(a));
                        let index = need!(usize::try_from(get!(index)).ok());
                        if !self.set_part(var, Some(index), &paths[path as usize], value) {
                            leave!()
                        }
                    }
                    Ins::Make(id) => {
                        let made = &makes[id as usize];
                        let bytes = places(made.sources.len());
                        if COUNTS && self.budget.due(bytes) {
                            leave!()
                        }
                        let from = need!(self.stack.len().checked_sub(made.stacked));
                        let mut fields = Vec::with_capacity(made.sources.len());
                        let mut at = from;
                        for source in &made.sources {
                            fields.push(match *source {
                                Source::Reg(kind, reg) => self.plain_value(kind, get!(reg)),
                                Source::Cell(kind, cell) => self.plain_value(kind, cell),
                                Source::Stack => {
                                    at += 1;
                                    std::mem::replace(&mut self.stack[at - 1], Value::Bool(false))
                                }
                            });
                        }
                        self.stack.truncate(from);
                        if COUNTS {
                            self.budget.add(bytes);
                        }
                        self.stack.push(Value::Struct {
                            shape: Rc::clone(&made.shape),
                            fields: Fields(fields),
                        });
                    }
                    Ins::Try => {
                        let Some(Value::Struct { shape, fields }) = self.stack.last_mut() else {
                            leave!()
                        };
                        if !matches!(shape.name.as_str(), "Option.Some" | "Result.Ok") {
                            leave!()
                        }
                        let bytes = VALUE_BYTES + BLOCK_BYTES;
                        let value = need!(fields.pop());
                        if COUNTS {
                            self.budget.free(bytes);
                        }
                        self.replace_top(value);
                    }
                    Ins::ReadPlain(kind, to, id) => {
                        let group = &groups[id as usize];
                        let read = self.funcs[func].fast.read(group.read);
                        match self.read_plain::<COUNTS>(read, kind) {
                            Some(cell) => set!(to, cell),
                            None => break 'frame End::Part(id as usize, group.from as usize),
                        }
                    }
                    Ins::GetOrText(kind, to, var, key, fallback) => {
                        // The key is a text again once it was looked for.
                        let at = self.base + key as usize;
                        let text = match self.slots.get_mut(at) {
                            Some(Slot {
                                value: Some(Value::Str(text)),
                                ..
                            }) => std::mem::take(text),
                            _ => leave!(),
                        };
                        let text = MapKey::Str(text);
                        let found = match behind!(var) {
                            Some(Value::Map(map)) => match map.get(&text) {
                                Some(value) => kind.cell(value),
                                None => Some(get!(fallback)),
                            },
                            _ => None,
                        };
                        if let (Some(slot), MapKey::Str(text)) = (self.slots.get_mut(at), text) {
                            slot.value = Some(Value::Str(text));
                        }
                        set!(to, need!(found));
                    }
                    Ins::InsertAt(kind, var, a) => {
                        let value = self.plain_value(kind, get!(a));
                        if !matches!(
                            self.stack.last(),
                            Some(Value::Str(_) | Value::Int(_) | Value::Date(_))
                        ) || !matches!(self.behind_mut(var), Some(Value::Map(_)))
                        {
                            leave!()
                        }
                        let key = need!(self.stack.pop().and_then(MapKey::from_value));
                        if let Some(Value::Map(map)) = self.behind_mut(var) {
                            if let Some(old) = map.insert(key, value) {
                                let_go(old);
                            }
                        }
                    }
                    Ins::InsertTop(var, key) => {
                        let keyed = match &self.stack[..] {
                            _ if key != NONE => true,
                            [.., Value::Str(_) | Value::Int(_) | Value::Date(_), _] => true,
                            _ => false,
                        };
                        if !keyed || !matches!(self.behind_mut(var), Some(Value::Map(_))) {
                            leave!()
                        }
                        let value = need!(self.stack.pop());
                        let key = if key == NONE {
                            need!(self.stack.pop().and_then(MapKey::from_value))
                        } else {
                            MapKey::Int(get!(key))
                        };
                        if let Some(Value::Map(map)) = self.behind_mut(var) {
                            map.insert(key, value);
                        }
                    }
                    Ins::Move(var) => {
                        let at = self.base + var as usize;
                        let slot = need!(self.slots.get_mut(at));
                        if matches!(slot.value, None | Some(Value::Ref { .. })) {
                            leave!()
                        }
                        let value = need!(slot.value.take());
                        self.stack.push(value);
                        if COUNTS {
                            // As the op does.
                            self.budget.free(VALUE_BYTES);
                        }
                    }
                    Ins::Copy(var) => {
                        let value = need!(behind!(var)).clone();
                        self.stack.push(value);
                    }
                    Ins::Lend(var) => {
                        let loan = self.loan_of(var as usize, !COUNTS);
                        if COUNTS && self.budget.on {
                            let held = extra(&loan);
                            if self.budget.due(held) {
                                leave!()
                            }
                            self.budget.add(held);
                        }
                        self.stack.push(loan);
                    }
                    Ins::GetOr(kind, to, var, key, fallback) => {
                        let Some(Value::Map(map)) = behind!(var) else {
                            leave!()
                        };
                        let found = match map.get(&MapKey::Int(get!(key))) {
                            Some(value) => need!(kind.cell(value)),
                            None => get!(fallback),
                        };
                        set!(to, found);
                    }
                    Ins::Has(to, var, key) => {
                        let key = MapKey::Int(get!(key));
                        let found = match behind!(var) {
                            Some(Value::Map(map)) => map.contains_key(&key),
                            Some(Value::Set(set)) => set.contains(&key),
                            _ => leave!(),
                        };
                        set!(to, i64::from(found));
                    }
                    Ins::InsertKey(kind, var, key, a) => {
                        let value = self.plain_value(kind, get!(a));
                        let key = MapKey::Int(get!(key));
                        let Some(Value::Map(map)) = self.behind_mut(var) else {
                            leave!()
                        };
                        if let Some(old) = map.insert(key, value) {
                            let_go(old);
                        }
                    }
                    Ins::InsertItem(to, var, key) => {
                        let key = MapKey::Int(get!(key));
                        let Some(Value::Set(set)) = self.behind_mut(var) else {
                            leave!()
                        };
                        set!(to, i64::from(set.insert(key)));
                    }
                    Ins::Take(kind, to) => {
                        set!(
                            to,
                            need!(self.stack.last().and_then(|value| kind.cell(value)))
                        );
                        self.stack.pop();
                    }
                    Ins::Put(kind, a, below) => {
                        let value = self.plain_value(kind, get!(a));
                        let at = need!(self.stack.len().checked_sub(below as usize));
                        self.stack.insert(at, value);
                    }
                    Ins::Owned => {
                        if matches!(self.stack.last(), None | Some(Value::Ref { .. })) {
                            leave!()
                        }
                    }
                    Ins::Drop => {
                        if let Some(value) = self.stack.pop() {
                            if COUNTS {
                                self.budget.free(least_extra(&value));
                            }
                            let_go(value);
                        }
                    }
                    Ins::Bind(id) => {
                        if COUNTS {
                            let at = self.base + shown[id as usize].at as usize;
                            self.uncount_value(at);
                        }
                        let shown = shown[id as usize];
                        let value = need!(self.stack.pop());
                        let slot = Slot {
                            value: Some(value),
                            name: shown.local.name,
                            mutable: shown.local.mutable,
                            bound: true,
                        };
                        self.put_slot(shown.at, slot);
                    }
                    Ins::Assign(var) | Ins::AssignPlain(_, var, _)
                        if COUNTS && !self.owned(var) =>
                    {
                        leave!()
                    }
                    Ins::Assign(var) => {
                        let value = need!(self.stack.pop());
                        if COUNTS {
                            self.uncount_value(self.base + var as usize);
                        }
                        if let Err(value) = self.assign_behind(var, value) {
                            self.stack.push(value);
                            leave!()
                        }
                    }
                    Ins::AssignPlain(kind, var, a) => {
                        let value = self.plain_value(kind, get!(a));
                        if COUNTS {
                            self.uncount_value(self.base + var as usize);
                        }
                        if self.assign_behind(var, value).is_err() {
                            leave!()
                        }
                    }
                    Ins::Clear(from) => {
                        let from = self.base + from as usize;
                        while self.slots.len() > from {
                            if COUNTS {
                                self.uncount_value(self.slots.len() - 1);
                            }
                            if let Some(value) = self.slots.pop().and_then(|slot| slot.value) {
                                let_go(value);
                            }
                        }
                    }
                    Ins::Len(to, var) => {
                        let len = match behind!(var) {
                            Some(Value::Array(items)) => items.len(),
                            Some(Value::Str(text)) => text.chars().count(),
                            _ => leave!(),
                        };
                        set!(to, len as i64);
                    }
                    Ins::Element(kind, to, var, index) => {
                        let Some(Value::Array(items)) = behind!(var) else {
                            leave!()
                        };
                        let item = usize::try_from(get!(index)).ok();
                        let item = need!(item.and_then(|index| items.get(index)));
                        set!(to, need!(kind.cell(item)));
                    }
                    Ins::SetElement(kind, var, index, a) => {
                        need!(behind!(var));
                        let value = self.plain_value(kind, get!(a));
                        let index = need!(usize::try_from(get!(index)).ok());
                        let items = need!(self.array_behind(var, true));
                        *need!(items.get_mut(index)) = value;
                    }
                    Ins::Push(kind, var, a) => {
                        let value = self.plain_value(kind, get!(a));
                        if COUNTS && !self.may_push(var) {
                            leave!()
                        }
                        need!(self.array_behind(var, false)).push(value);
                    }
                    Ins::PushTop(var) => {
                        if COUNTS && !self.may_push(var) {
                            leave!()
                        }
                        let value = need!(self.stack.pop());
                        match self.array_behind(var, false) {
                            Some(items) => items.push(value),
                            None => {
                                self.stack.push(value);
                                leave!()
                            }
                        }
                    }
                    Ins::Array(count) | Ins::Tuple(count)
                        if COUNTS && self.budget.due(places(count as usize)) =>
                    {
                        leave!()
                    }
                    Ins::Array(count) => {
                        let items = need!(self.last_operands(count as usize));
                        self.budget.add(places(count as usize));
                        self.stack.push(Value::Array(items));
                    }
                    Ins::Tuple(count) => {
                        let items = need!(self.last_operands(count as usize));
                        self.budget.add(places(count as usize));
                        let shape = self.tuple_shape(count as usize);
                        self.stack.push(Value::Struct {
                            shape,
                            fields: Fields(items),
                        });
                    }
                    Ins::Walk(id, ops) => {
                        let walk = self.funcs[func].fast.walk(id);
                        if need!(self.walk_in_place(walk, 0)) == ops as usize {
                            pc += 1;
                        }
                    }
                    Ins::Over(id) => {
                        if COUNTS && self.budget.due(LOOP) {
                            leave!()
                        }
                        let (var, index_var, count) = loops[id as usize];
                        match self.stack.last() {
                            // Those in registers are not in `Vm::loops`.
                            Some(Value::Array(items)) => {
                                if COUNTS && !items.is_empty() && !self.loop_room(count) {
                                    leave!()
                                }
                            }
                            _ => leave!(),
                        }
                        let Some(Value::Array(items)) = self.stack.pop() else {
                            leave!()
                        };
                        if !items.is_empty() {
                            self.push_loop(Loop::For {
                                items,
                                index: 0,
                                var,
                                index_var,
                                keys: None,
                                gone: 0,
                            });
                            pc += 1;
                        }
                    }
                    Ins::Turn(kind, to, index_to) => {
                        let (value, index) = need!(self.turn_value(index_to));
                        set!(to, need!(kind.cell(value)));
                        if index_to != NONE {
                            set!(index_to, index as i64);
                        }
                    }
                    Ins::TurnLent(index_to, id) if self.turn_again(shown[id as usize].at) => {
                        if let (true, Some(Loop::ForLoan { index, .. })) =
                            (index_to != NONE, self.loops.last())
                        {
                            set!(index_to, *index as i64);
                        }
                    }
                    Ins::TurnOther(index_to, id) | Ins::TurnLent(index_to, id) => {
                        let (value, index) = if COUNTS {
                            let positions =
                                matches!(self.loops.last(), Some(Loop::For { keys: None, .. }));
                            if index_to != NONE && !positions {
                                leave!()
                            }
                            need!(self.turn_item(|_, _, _| true))
                        } else {
                            let lends = matches!(*ins, Ins::TurnLent(..));
                            need!(self.turn_taken(index_to, lends))
                        };
                        if index_to != NONE {
                            set!(index_to, index as i64);
                        }
                        let shown = shown[id as usize];
                        let slot = Slot {
                            value: Some(value),
                            name: shown.local.name,
                            mutable: false,
                            bound: true,
                        };
                        self.put_slot(shown.at, slot);
                    }
                    Ins::NextTurn(to) => {
                        go_on!();
                        let again = match self.loops.last_mut() {
                            Some(Loop::For { items, index, .. }) => {
                                *index += 1;
                                *index < items.len()
                            }
                            Some(Loop::ForLoan { len, index, .. }) => {
                                *index += 1;
                                *index < *len
                            }
                            Some(Loop::Range {
                                current,
                                last,
                                step,
                                ..
                            }) => {
                                let again = *current != *last;
                                if again {
                                    *current = current.wrapping_add(*step);
                                }
                                again
                            }
                            _ => leave!(),
                        };
                        if again {
                            turns += 1;
                            jump!(true, to);
                        }
                        self.pop_loop();
                    }
                    Ins::Step(kind, to, index_to, next) => {
                        let Some((value, index)) = self.next_value(index_to) else {
                            // The last turn, or not one for here.
                            match self.at_last() {
                                true => self.pop_loop(),
                                false => leave!(),
                            }
                            pc += 1;
                            continue;
                        };
                        set!(to, need!(kind.cell(value)));
                        if index_to != NONE {
                            set!(index_to, index as i64);
                        }
                        if let Some(
                            Loop::For { index: now, .. } | Loop::ForLoan { index: now, .. },
                        ) = self.loops.last_mut()
                        {
                            *now = index;
                        }
                        turns += 1;
                        jump!(true, next);
                    }
                    Ins::EndLoop => self.pop_loop(),
                }
                pc += 1;
            }
        };
        calls.truncate(depth);
        *at = base;
        *count = turns;
        *returned = last;
        end
    }

    /// The steps of a copy of `value` that is not made, but charged: `None` when
    /// a limit may be met, and the ops must do it.
    #[inline(always)]
    fn copy_not_made(&self, value: &Value) -> Option<u64> {
        let (steps, bytes) = self.copied(value);
        let near = self.steps + steps >= self.max_steps || self.budget.due(bytes);
        (!near).then_some(steps)
    }

    /// Write a plain value to a field of the variable, or of its element at
    /// `index`. `false` when that is not allowed or not there.
    fn set_part(&mut self, var: u8, index: Option<usize>, path: &[FieldAt], value: Value) -> bool {
        let at = self.base + var as usize;
        let (owner, start) = match self.slots.get(at) {
            Some(Slot {
                value: Some(Value::Ref { slot, path, .. }),
                bound: true,
                ..
            }) => {
                if self.value_of_var(u32::from(var)).is_none() {
                    return false;
                }
                (*slot, path.shared())
            }
            Some(slot) if slot.bound && slot.mutable => (at, Steps::default()),
            _ => return false,
        };
        let Some(mut target) = self.value_at_mut(owner, &start) else {
            return false;
        };
        if let Some(index) = index {
            let Value::Array(items) = target else {
                return false;
            };
            let Some(item) = items.get_mut(index) else {
                return false;
            };
            target = item;
        }
        for field in path {
            let Value::Struct { shape, fields } = target else {
                return false;
            };
            let Some(found) = field.position(shape).and_then(|at| fields.get_mut(at)) else {
                return false;
            };
            target = found;
        }
        // A plain value for a plain one.
        if !plain(target) && !matches!(target, Value::Struct { fields, .. } if fields.is_empty()) {
            return false;
        }
        *target = value;
        true
    }

    /// Add the text of the value on top of the operand stack to the text below
    /// it.
    fn show_last(&mut self) -> bool {
        let [.., Value::Str(whole), value] = &mut self.stack[..] else {
            return false;
        };
        match value {
            Value::Str(text) => whole.push_str(text),
            Value::Int(n) => push_int(whole, *n),
            Value::Bool(b) => whole.push_str(if *b { "true" } else { "false" }),
            Value::Decimal(d) => whole.push_str(&d.to_text()),
            Value::Money(_) | Value::Date(_) => whole.push_str(&display_value(value)),
            _ => return false,
        }
        self.stack.pop();
        true
    }

    /// The frame of a function that is called with one, and its arguments that
    /// are not in registers. `false`, and nothing is done, when one is not
    /// there.
    fn enter_framed<const COUNTS: bool>(
        &mut self,
        entering: &Entering,
        callee: &Unit,
        regs: &[i64; WINDOW],
    ) -> bool {
        let base = self.base + entering.slots;
        let Some(mut from) = self.stack.len().checked_sub(entering.stacked) else {
            return false;
        };
        for &(at, name, arg) in &entering.args {
            let value = match arg {
                Arg::Plain(Source::Stack) => {
                    from += 1;
                    std::mem::replace(&mut self.stack[from - 1], Value::Bool(false))
                }
                Arg::Plain(Source::Reg(kind, reg)) => self.plain_value(kind, regs[reg as usize]),
                Arg::Plain(Source::Cell(kind, cell)) => self.plain_value(kind, cell),
                Arg::Loan(var) => {
                    let loan = self.loan_of(var as usize, !COUNTS);
                    if COUNTS && self.budget.on {
                        self.budget.add(extra(&loan));
                    }
                    loan
                }
            };
            let slot = Slot {
                value: Some(value),
                name,
                mutable: false,
                bound: true,
            };
            self.put_at(base + at as usize, slot);
        }
        while self.slots.len() < base {
            self.slots.push(Slot::unbound());
        }
        self.stack.truncate(self.stack.len() - entering.stacked);
        self.push_frame(Frame {
            func: callee.func as usize,
            ip: 0,
            scope_base: self.scopes.len(),
            base,
            stack_base: self.stack.len(),
            loops: Loops::at(self.loops.len()),
            call_span: Some(entering.span),
            kind: None,
            again: 0,
        });
        true
    }

    /// Leave the running frame, that of a function that was called with one.
    /// `value`: what it returns on the operand stack.
    fn leave_framed(&mut self, value: Option<Value>) {
        let depth = self.frames.len() - 1;
        let stack = self.frames[depth].stack_base;
        if self.budget.on {
            for at in self.base..self.slots.len() {
                self.uncount_value(at);
            }
        }
        while self.slots.len() > self.base {
            if let Some(value) = self.slots.pop().and_then(|slot| slot.value) {
                let_go(value);
            }
        }
        self.leave_frame(depth);
        self.stack.truncate(stack);
        self.stack.extend(value);
    }

    /// Leave the frame of the region, which returns `value`.
    fn return_out(&mut self, value: Value) {
        let depth = self.frames.len() - 1;
        let frame = &self.frames[depth];
        let (scopes, stack) = (frame.scope_base, frame.stack_base);
        if self.budget.on {
            for at in self.base..self.slots.len() {
                self.uncount_value(at);
            }
        }
        self.leave_frame(depth);
        // The rest of them is in what the region needs, which goes as a whole.
        self.drop_scopes(scopes);
        self.stack.truncate(stack);
        self.stack.push(value);
    }

    /// Make room for `count` loops in the running frame, as
    /// [`Vm::push_loop`] does. `false`, and nothing is done, when the memory
    /// must be counted first.
    fn loop_room(&mut self, count: u32) -> bool {
        let room = self.frames.last().map_or(0, |frame| frame.loops.room);
        if count > room {
            let more = (room * 2).max(4);
            let bytes = u64::from(more - room) * LOOP_BYTES;
            if self.budget.due(bytes) {
                return false;
            }
            self.budget.add(bytes);
            if let Some(frame) = self.frames.last_mut() {
                frame.loops.room = more;
            }
        }
        true
    }

    /// Put a variable of the running frame at its position.
    #[inline(always)]
    fn put_slot(&mut self, at: Reg, slot: Slot) {
        self.put_at(self.base + at as usize, slot);
    }

    #[inline(always)]
    fn put_at(&mut self, at: usize, slot: Slot) {
        while self.slots.len() < at {
            self.slots.push(Slot::unbound());
        }
        match self.slots.get_mut(at) {
            Some(found) => *found = slot,
            None => self.slots.push(slot),
        }
    }

    /// Take what the value of a variable holds out of the memory estimate,
    /// before it goes. The place of one that was moved out was taken out then,
    /// and is with the rest of the variable in what the region needs.
    fn uncount_value(&mut self, at: usize) {
        match self.slots.get(at) {
            Some(Slot {
                value: Some(value), ..
            }) => self.budget.free(least_extra(value)),
            Some(slot) if slot.bound => self.budget.add(VALUE_BYTES),
            _ => {}
        }
    }

    /// Whether a variable holds its own value, which may be assigned.
    fn owned(&self, var: u8) -> bool {
        self.slots
            .get(self.base + var as usize)
            .is_some_and(|slot| {
                slot.bound && slot.mutable && !matches!(slot.value, None | Some(Value::Ref { .. }))
            })
    }

    /// Whether the array that a variable holds or lends may grow without a
    /// count of the memory; then the room it will take is counted.
    fn may_push(&mut self, var: u8) -> bool {
        let Some(Value::Array(items)) = self.value_of_var(u32::from(var)) else {
            return false;
        };
        let room = items.capacity();
        if items.len() < room {
            return true;
        }
        // Twice the room, or that of a first block, and its own bytes.
        let bytes = room.max(4) as u64 * VALUE_BYTES + BLOCK_BYTES;
        if self.budget.due(bytes) {
            return false;
        }
        self.budget.add(bytes);
        true
    }

    /// Assign to a variable that holds its own value or lends another. When
    /// that is an error, the value comes back.
    fn assign_behind(&mut self, var: u8, value: Value) -> Result<(), Value> {
        let at = self.base + var as usize;
        let (owner, path) = match self.slots.get_mut(at) {
            Some(Slot {
                value: Some(Value::Ref { slot, path, .. }),
                bound: true,
                ..
            }) => (*slot, path.clone()),
            Some(slot) if slot.bound && slot.mutable => {
                if let Some(old) = slot.value.replace(value) {
                    let_go(old);
                }
                return Ok(());
            }
            _ => return Err(value),
        };
        match self.value_at_mut(owner, &path) {
            Some(target) => {
                *target = value;
                Ok(())
            }
            None => Err(value),
        }
    }

    /// The value that a variable holds or lends, to change what is in it.
    fn behind_mut(&mut self, var: u8) -> Option<&mut Value> {
        let at = self.base + var as usize;
        let (owner, path) = match &self.slots.get(at)?.value {
            Some(Value::Ref { slot, path, .. }) => (*slot, path.clone()),
            _ => (at, Steps::default()),
        };
        self.value_at_mut(owner, &path)
    }

    /// The array that a variable holds or lends, to change it. `assigned`:
    /// an element of it, which a variable that holds it must allow.
    #[inline(always)]
    fn array_behind(&mut self, var: u8, assigned: bool) -> Option<&mut Vec<Value>> {
        let at = self.base + var as usize;
        let owner = match self.slots.get(at)? {
            Slot {
                value: Some(Value::Array(_)),
                mutable,
                ..
            } => {
                if assigned && !mutable {
                    return None;
                }
                at
            }
            Slot {
                value: Some(Value::Ref { slot, path, .. }),
                ..
            } => {
                if !path.is_empty() {
                    let (slot, path) = (*slot, path.clone());
                    return match self.value_at_mut(slot, &path)? {
                        Value::Array(items) => Some(items),
                        _ => None,
                    };
                }
                *slot
            }
            _ => return None,
        };
        match self.slots.get_mut(owner)?.value.as_mut()? {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }

    /// The last `count` operands, in a list with room for them and no more.
    fn last_operands(&mut self, count: usize) -> Option<Vec<Value>> {
        let from = self.stack.len().checked_sub(count)?;
        let mut items = Vec::with_capacity(count);
        items.extend(self.stack.drain(from..));
        Some(items)
    }

    /// The value of the next turn of a loop and its index, which must be a
    /// position when a register wants it.
    #[inline(always)]
    fn turn_value(&self, index_to: Reg) -> Option<(&Value, usize)> {
        match self.loops.last()? {
            Loop::ForLoan {
                slot,
                path,
                index,
                keys: None,
                reads: true,
                ..
            } => match self.value_at(*slot, path)? {
                Value::Array(items) => Some((items.get(*index)?, *index)),
                _ => None,
            },
            Loop::For {
                items, index, keys, ..
            } => {
                if keys.is_some() && index_to != NONE {
                    return None;
                }
                Some((items.get(*index)?, *index))
            }
            _ => None,
        }
    }

    /// [`Vm::turn_value`] of the turn after this one.
    #[inline(always)]
    fn next_value(&self, index_to: Reg) -> Option<(&Value, usize)> {
        let (items, index, keys) = match self.loops.last()? {
            Loop::ForLoan {
                slot,
                path,
                index,
                keys: None,
                reads: true,
                ..
            } => match self.value_at(*slot, path)? {
                Value::Array(items) => (items, *index, false),
                _ => return None,
            },
            Loop::For {
                items, index, keys, ..
            } => (items, *index, keys.is_some()),
            _ => return None,
        };
        if keys && index_to != NONE {
            return None;
        }
        Some((items.get(index + 1)?, index + 1))
    }

    /// Whether the running loop is in its last turn.
    fn at_last(&self) -> bool {
        match self.loops.last() {
            Some(Loop::For { items, index, .. }) => index + 1 >= items.len(),
            Some(Loop::ForLoan { len, index, .. }) => index + 1 >= *len,
            _ => false,
        }
    }

    /// The next element of an array that is walked where it is, when the
    /// variable at `at` still holds the loan of the one before: that loan
    /// becomes one of the next.
    #[inline(always)]
    fn turn_again(&mut self, at: Reg) -> bool {
        let Some(Loop::ForLoan {
            slot: owner,
            path: walked,
            index,
            keys: None,
            reads: true,
            ..
        }) = self.loops.last()
        else {
            return false;
        };
        let Some(Slot {
            value: Some(Value::Ref { slot, path, .. }),
            ..
        }) = self.slots.get_mut(self.base + at as usize)
        else {
            return false;
        };
        // The array is not changed while it is walked.
        let count = walked.len() + 1;
        slot == owner
            && path.len() == count
            && path[..count - 1] == walked[..]
            && path.turn_to(count, *index)
    }

    /// The same for a value that is not plain, which is moved, copied, or
    /// lent as [`super::super::hot`] does.
    /// `lends`: also where a copy would be as cheap.
    fn turn_taken(&mut self, index_to: Reg, lends: bool) -> Option<(Value, usize)> {
        if let Some(Loop::For {
            items, index, keys, ..
        }) = self.loops.last_mut()
        {
            if keys.is_some() && index_to != NONE {
                return None;
            }
            // No turn after this one looks at it.
            let item = items.get_mut(*index)?;
            return Some((std::mem::replace(item, Value::Bool(false)), *index));
        }
        let Loop::ForLoan {
            slot,
            owner,
            path,
            index,
            keys: None,
            reads,
            ..
        } = self.loops.last()?
        else {
            return None;
        };
        let plain = lends
            && matches!(self.value_at(*slot, path)?, Value::Array(items)
                if items.get(*index).is_some_and(plain));
        let value = self.element_of(*slot, owner, path, *index, *reads && (!lends || plain))?;
        Some((value, *index))
    }
}

/// Whether a part of `whole` is that variant.
#[inline(always)]
fn is_variant(whole: &Value, variant: &VariantOf, paths: &[Vec<FieldAt>]) -> Option<bool> {
    let Some(Value::Struct { shape, .. }) = part_of(whole, &paths[variant.path as usize]) else {
        return None;
    };
    Some(Rc::ptr_eq(shape, &variant.shape) || shape.name == variant.shape.name)
}

/// Make room for the registers of a function that begin at `base`.
#[cold]
#[inline(never)]
fn more(regs: &mut Vec<i64>, base: usize) {
    regs.resize((base + WINDOW) * 2, 0);
}

/// Remember which `return` ran last ([`Vm::note_return`]).
#[inline(always)]
fn note(returns: &[crate::span::Span], last: &mut u32, id: u32, before: bool) {
    let passes_on = returns
        .get(id as usize)
        .is_some_and(|span| crate::prelude::in_prelude(span.start.line));
    if !(passes_on && (before || *last != NO_RETURN)) {
        *last = id;
    }
}
