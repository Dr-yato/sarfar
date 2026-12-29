//! `decimal`, `money`, and days in registers (v0.93): the operators and the
//! built-ins that take plain values and give one. The instructions do what
//! [`super::super::amount`] says, and leave where that has no answer.

use super::super::amount;
use super::super::{Calc, CalcRound};
use super::*;
use crate::currency::{CurrencyCheck, Shape};
use crate::decimal::{Rounding, MAX_SCALE};
use crate::money::currency_at;

/// What an operand is, when an amount is in one currency only.
pub(super) fn checked_currency(check: &CurrencyCheck) -> Option<u8> {
    match check.shapes.get(check.root)? {
        Shape::Money(code) => currency_at(code),
        _ => None,
    }
}

/// The currency that an op looks for in the amount on top of the operands.
pub(super) fn wanted_currency(op: &Op) -> Option<u8> {
    match op {
        Op::AssertCurrency {
            code, each: false, ..
        } => currency_at(code),
        Op::CheckCurrency { check, .. } => checked_currency(check),
        _ => None,
    }
}

impl<'a> Builder<'_, 'a> {
    /// The currency that the amount `entry` is known to be in.
    pub(super) fn currency(&self, entry: Entry) -> Option<u8> {
        match entry {
            Entry::Const(Kind::Money, cell) => Some(amount::currency_of(cell)),
            Entry::Reg(Kind::Money, reg) => self.coins.get(&reg).copied().or_else(|| {
                let own = |local: &&Local| local.plain == Some(Kind::Money) && local.reg == reg;
                self.state.locals.iter().find(own)?.currency
            }),
            _ => None,
        }
    }

    /// The amount on top must be in the currency at `wanted`.
    pub(super) fn in_currency(&mut self, wanted: u8) -> Option<()> {
        if self.known(0)? != Kind::Money {
            return None;
        }
        let entry = self.plain(None)?;
        match self.currency(entry) {
            Some(known) if known == wanted => {}
            Some(_) => return None,
            None => {
                let Entry::Reg(_, reg) = entry else {
                    return None;
                };
                self.emit(Ins::Currency(reg, wanted));
                self.coins.insert(reg, wanted);
            }
        }
        self.push(entry);
        Some(())
    }

    /// The result of an instruction that made an amount in `temp`, in the
    /// currency at `currency` when that is known.
    fn made_money(&mut self, temp: Reg, currency: Option<u8>) {
        match currency {
            Some(at) => self.coins.insert(temp, at),
            None => self.coins.remove(&temp),
        };
        self.push(Entry::Reg(Kind::Money, temp));
    }

    /// `+ - * / %` on two `decimal`s or amounts, or an amount times an `int`.
    pub(super) fn exact_binary(&mut self, op: BinOp) -> Option<()> {
        let kinds = (self.known(1)?, self.known(0)?);
        let [a, b] = self.take(None)?;
        let temp = self.temp(self.state.stack.len())?;
        let in_one = self.currency(a).or(self.currency(b));
        let (_, x) = self.reg(a, temp)?;
        let (_, y) = self.reg(b, temp + 1)?;
        let money = |ins| (ins, Kind::Money);
        let dec = |ins| (ins, Kind::Decimal);
        let (ins, kind) = match (kinds, op) {
            ((Kind::Decimal, Kind::Decimal), op) => dec(match op {
                BinOp::Add => Ins::DecAdd(temp, x, y),
                BinOp::Sub => Ins::DecSub(temp, x, y),
                BinOp::Mul => Ins::DecMul(temp, x, y),
                BinOp::Div => Ins::Calc(Calc::DecDiv, temp, x, y),
                BinOp::Rem => Ins::Calc(Calc::DecRem, temp, x, y),
                _ => return None,
            }),
            ((Kind::Money, Kind::Money), BinOp::Add) => money(Ins::MoneyAdd(temp, x, y)),
            ((Kind::Money, Kind::Money), BinOp::Sub) => money(Ins::MoneySub(temp, x, y)),
            ((Kind::Money, Kind::Int), BinOp::Mul) => money(Ins::MoneyTimes(temp, x, y)),
            ((Kind::Int, Kind::Money), BinOp::Mul) => money(Ins::MoneyTimes(temp, y, x)),
            _ => return None,
        };
        self.emit(ins);
        if kind == Kind::Money {
            self.made_money(temp, in_one);
        } else {
            self.push(Entry::Reg(kind, temp));
        }
        Some(())
    }

    /// Two amounts compared, which is an error when their currencies differ,
    /// and the jump on the result: where to go on.
    pub(super) fn compare_money(&mut self, op: BinOp, ip: usize) -> Option<usize> {
        let [a, b] = self.take(None)?;
        let temp = self.temp(self.state.stack.len())?;
        let (_, x) = self.reg(a, temp)?;
        let (_, y) = self.reg(b, temp + 1)?;
        let jump = match self.code.get(ip + 1) {
            _ if self.facts.targets.contains(&(ip + 1)) => None,
            Some(Op::JumpIfFalse { target, .. }) => Some((opposite(op), *target)),
            Some(Op::JumpIfTrue { target, .. }) => Some((op, *target)),
            _ => None,
        };
        let Some((op, target)) = jump else {
            self.emit(Ins::MoneyTest(op, temp, x, y));
            self.push(Entry::Reg(Kind::Bool, temp));
            return Some(ip + 1);
        };
        // The operands of the test are above those that are left.
        self.settle(self.state.stack.len())?;
        let state = self.state.clone();
        let label = self.goto(target, state);
        self.emit(Ins::IfMoney(op, x, y, label));
        Some(ip + 2)
    }

    /// The literal text that the ops from `ip` on bring, and where it ends.
    fn literal_text(&self, ip: usize) -> Option<(&'a str, usize)> {
        let code: &'a [Op] = self.code;
        let (text, end) = match code.get(ip..)? {
            [Op::Str(first), Op::Str(text), Op::Concat { .. }, ..] if first.is_empty() => {
                (text, ip + 3)
            }
            [Op::Str(text), ..] => (text, ip + 1),
            _ => return None,
        };
        let inner = (ip + 1..=end).any(|at| self.facts.targets.contains(&at));
        (!inner).then_some((text, end))
    }

    /// `money(d, "EUR")` and `money(d, "EUR", rounding)`, from the text of the
    /// currency on: where to go on.
    pub(super) fn money_of(&mut self, ip: usize) -> Option<usize> {
        let (text, next) = self.literal_text(ip)?;
        let code: &'a [Op] = self.code;
        let (rounding, next) = match code.get(next)? {
            Op::MakeStruct { name, fields, .. } if fields.is_empty() => {
                let rounding = Rounding::from_name(name.strip_prefix("Rounding.")?)?;
                (Some(rounding), next + 1)
            }
            _ => (None, next),
        };
        let Some(Op::Builtin {
            which: Builtin::Money,
            argc,
            ..
        }) = code.get(next)
        else {
            return None;
        };
        // Each rounding is a record in an audit log.
        if *argc != 2 + usize::from(rounding.is_some())
            || rounding.is_some() && self.vm.audited()
            || self.facts.targets.contains(&next)
        {
            return None;
        }
        let currency = currency_at(text)?;
        if self.known(0)? != Kind::Decimal {
            return None;
        }
        let entry = self.plain(None)?;
        // What the ops hold of the text at the most.
        self.text_bytes = 128;
        if let Entry::Const(_, cell) = entry {
            if let Some(cell) = amount::money_of(cell, currency, rounding) {
                self.push(Entry::Const(Kind::Money, cell));
                return Some(next + 1);
            }
        }
        let temp = self.temp(self.state.stack.len())?;
        let (_, reg) = self.reg(entry, temp)?;
        self.emit(Ins::MoneyOf(rounding, temp, reg, currency));
        self.made_money(temp, Some(currency));
        Some(next + 1)
    }

    /// The rounding that is `from_top` operands below the top.
    fn rounding(&self, from_top: usize) -> Option<Rounding> {
        let position = self.state.stack.len().checked_sub(from_top + 1)?;
        let Entry::Const(Kind::Tag, cell) = self.state.stack[position] else {
            return None;
        };
        let shape = self.vm.tags.get(usize::try_from(cell).ok()?)?;
        Rounding::from_name(shape.name.strip_prefix("Rounding.")?)
    }

    /// A number of places, written as a literal.
    fn places(&self, from_top: usize) -> Option<u8> {
        let position = self.state.stack.len().checked_sub(from_top + 1)?;
        match self.state.stack[position] {
            Entry::Const(Kind::Int, n) => {
                u8::try_from(n).ok().filter(|n| u32::from(*n) <= MAX_SCALE)
            }
            _ => None,
        }
    }

    /// A built-in of `decimal`s, amounts, and days.
    pub(super) fn exact_builtin(&mut self, which: Builtin, argc: usize) -> Option<()> {
        // Every other one gives the same with an audit log and without.
        let rounds = matches!(
            which,
            Builtin::RoundTo | Builtin::Mul | Builtin::Div | Builtin::Prorate
        );
        if rounds && self.vm.audited() {
            return None;
        }
        let kind = |from_top: usize| self.known(from_top);
        let first = kind(argc.checked_sub(1)?)?;
        // How many operands go to registers, the first ones.
        let (taken, make): (usize, Make) = match (which, argc, first) {
            (Builtin::ToDecimal, 1, Kind::Int) => (1, |t, r, _| (Ins::DecOfInt(t, r[0]), DEC)),
            (Builtin::Amount, 1, Kind::Money) => (1, |t, r, _| (Ins::Amount(t, r[0]), DEC)),
            (Builtin::RoundTo, 2, Kind::Decimal) => (1, |t, r, how| {
                (Ins::DecRound(Rounding::HalfUp, t, r[0], how.places), DEC)
            }),
            (Builtin::RoundTo, 3, Kind::Decimal) => (1, |t, r, how| {
                (Ins::DecRound(how.rounding, t, r[0], how.places), DEC)
            }),
            (Builtin::RoundTo, 3, Kind::Money) => (1, |t, r, how| {
                let what = CalcRound::MoneyRound;
                let places = how.places;
                (
                    Ins::CalcRound(what, how.rounding, t, r[0], r[0], places),
                    SAME,
                )
            }),
            (Builtin::Mul, 3, Kind::Money) => (2, |t, r, how| {
                (Ins::MoneyMul(how.rounding, t, r[0], r[1]), SAME)
            }),
            (Builtin::Div, 3, Kind::Money) => (2, |t, r, how| {
                let what = CalcRound::MoneyDiv;
                (Ins::CalcRound(what, how.rounding, t, r[0], r[1], 0), SAME)
            }),
            (Builtin::Mul, 4, Kind::Decimal) => (2, |t, r, how| {
                let (what, places) = (CalcRound::DecMul, how.places);
                (
                    Ins::CalcRound(what, how.rounding, t, r[0], r[1], places),
                    DEC,
                )
            }),
            (Builtin::Div, 4, Kind::Decimal) => (2, |t, r, how| {
                let (what, places) = (CalcRound::DecDiv, how.places);
                (
                    Ins::CalcRound(what, how.rounding, t, r[0], r[1], places),
                    DEC,
                )
            }),
            (Builtin::Prorate, 4, Kind::Money) => (3, |t, r, how| {
                let what = CalcRound::Prorate;
                (
                    Ins::CalcRound(what, how.rounding, t, r[0], r[1], r[2]),
                    SAME,
                )
            }),
            (Builtin::Abs, 1, Kind::Decimal) => (1, |t, r, _| one(Calc::DecAbs, t, r, DEC)),
            (Builtin::Abs, 1, Kind::Money) => (1, |t, r, _| one(Calc::MoneyAbs, t, r, SAME)),
            (Builtin::Sign, 1, Kind::Decimal) => (1, |t, r, _| one(Calc::DecSign, t, r, INT)),
            (Builtin::Sign, 1, Kind::Money) => (1, |t, r, _| one(Calc::MoneySign, t, r, INT)),
            (Builtin::Min, 2, Kind::Decimal) => (2, |t, r, _| two(Calc::DecMin, t, r, DEC)),
            (Builtin::Max, 2, Kind::Decimal) => (2, |t, r, _| two(Calc::DecMax, t, r, DEC)),
            (Builtin::Min, 2, Kind::Money) => (2, |t, r, _| two(Calc::MoneyMin, t, r, SAME)),
            (Builtin::Max, 2, Kind::Money) => (2, |t, r, _| two(Calc::MoneyMax, t, r, SAME)),
            (Builtin::Year, 1, Kind::Date) => (1, |t, r, _| one(Calc::Year, t, r, INT)),
            (Builtin::Month, 1, Kind::Date) => (1, |t, r, _| one(Calc::Month, t, r, INT)),
            (Builtin::Day, 1, Kind::Date) => (1, |t, r, _| one(Calc::Day, t, r, INT)),
            (Builtin::Weekday, 1, Kind::Date) => (1, |t, r, _| one(Calc::Weekday, t, r, INT)),
            (Builtin::DaysBetween, 2, Kind::Date) => (2, |t, r, _| two(Calc::Days, t, r, INT)),
            (Builtin::AddDays, 2, Kind::Date) => (2, |t, r, _| two(Calc::AddDays, t, r, DATE)),
            _ => return None,
        };
        // The others are written in the program.
        let mut how = How {
            rounding: Rounding::HalfUp,
            places: 0,
        };
        let named = rounds && (which, argc) != (Builtin::RoundTo, 2);
        if named {
            how.rounding = self.rounding(0)?;
        }
        if which == Builtin::RoundTo || argc == 4 && which != Builtin::Prorate {
            how.places = self.places(usize::from(named))?;
        }
        // Each of the kind it must be.
        let same = matches!(which, Builtin::Min | Builtin::Max | Builtin::DaysBetween)
            || first == Kind::Decimal;
        let whole = matches!(which, Builtin::AddDays | Builtin::Prorate);
        for i in 1..taken {
            let found = kind(argc - 1 - i)?;
            let fits = if same {
                found == first
            } else if whole {
                found == Kind::Int
            } else {
                matches!(found, Kind::Decimal | Kind::Int)
            };
            if !fits {
                return None;
            }
        }
        self.settle_none(argc)?;
        let from = self.state.stack.len() - argc;
        self.hold();
        let args: Vec<Entry> = self.state.stack.drain(from..).collect();
        let currency = self.currency(args[0]);
        let temp = self.temp(from)?;
        let mut regs = [0; 3];
        for i in 0..taken {
            let at = self.temp(from + i)?;
            let mut entry = args[i];
            // Above every operand: they stay as they are when it leaves.
            let spare = self.temp(from + argc + i)?;
            // An amount times or by an `int`: by a `decimal` without places.
            let number = i == 1 && first == Kind::Money && !same && !whole;
            if number && Builder::kind(entry)? == Kind::Int {
                entry = match entry {
                    Entry::Const(_, n) => Entry::Const(Kind::Decimal, amount::dec_of_int(n)?),
                    entry => {
                        let (_, reg) = self.reg(entry, at)?;
                        self.emit(Ins::DecOfInt(spare, reg));
                        Entry::Reg(Kind::Decimal, spare)
                    }
                };
            }
            regs[i] = self.reg(entry, at)?.1;
        }
        let (ins, gives) = make(temp, regs, how);
        self.emit(ins);
        match gives {
            Gives::Same if first == Kind::Money => self.made_money(temp, currency),
            Gives::Same => self.push(Entry::Reg(first, temp)),
            Gives::A(kind) => self.push(Entry::Reg(kind, temp)),
        }
        Some(())
    }

    /// Bring the copies among the last `count` operands into registers, so
    /// that each is a plain value whose place is known.
    fn settle_none(&mut self, count: usize) -> Option<()> {
        let from = self.state.stack.len().checked_sub(count)?;
        for position in from..self.state.stack.len() {
            match self.state.stack[position] {
                Entry::Copy(at) => {
                    let kind = *self.behind.get(&at)?;
                    let temp = self.temp(position)?;
                    self.emit(Ins::Get(kind, temp, at));
                    self.state.stack[position] = Entry::Reg(kind, temp);
                    self.point = None;
                }
                Entry::Real | Entry::Loan(_) => return None,
                _ => {}
            }
        }
        Some(())
    }
}

/// What a built-in is told by literals.
struct How {
    rounding: Rounding,
    places: u8,
}

/// The instruction for a result register and those of the operands, and what
/// it makes.
type Make = fn(Reg, [Reg; 3], How) -> (Ins, Gives);

enum Gives {
    A(Kind),
    /// The kind of the first operand, an amount in its currency.
    Same,
}

const DEC: Gives = Gives::A(Kind::Decimal);
const INT: Gives = Gives::A(Kind::Int);
const DATE: Gives = Gives::A(Kind::Date);
const SAME: Gives = Gives::Same;

fn one(calc: Calc, to: Reg, regs: [Reg; 3], gives: Gives) -> (Ins, Gives) {
    (Ins::Calc(calc, to, regs[0], regs[0]), gives)
}

fn two(calc: Calc, to: Reg, regs: [Reg; 3], gives: Gives) -> (Ins, Gives) {
    (Ins::Calc(calc, to, regs[0], regs[1]), gives)
}
