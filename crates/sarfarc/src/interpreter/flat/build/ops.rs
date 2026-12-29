//! The instructions for each op.

use super::super::super::hot::Hot;
use super::super::Calc;
use super::*;

impl<'a> Builder<'_, 'a> {
    /// Compile the op at `ip`, and maybe some after it: where to go on, or
    /// `None` when it has no instruction here.
    pub(super) fn op(&mut self, ip: usize) -> Option<usize> {
        let code: &'a [Op] = self.code;
        let next = ip + 1;
        match &code[ip] {
            Op::Int(n) => self.push(Entry::Const(Kind::Int, *n)),
            Op::Bool(b) => self.push(Entry::Const(Kind::Bool, i64::from(*b))),
            Op::Float(x) => self.push(Entry::Const(Kind::Float, x.to_bits() as i64)),
            Op::Decimal(d) => self.push(Entry::Const(
                Kind::Decimal,
                super::super::amount::of_dec(*d)?,
            )),
            // A variant of an enum whose variants have no fields.
            Op::MakeStruct { name, fields, .. }
                if fields.is_empty()
                    && self.vm.shapes.get(name).is_some_and(|s| s.tag.is_some()) =>
            {
                let tag = self.vm.shapes.get(name)?.tag?;
                self.push(Entry::Const(Kind::Tag, i64::from(tag)));
            }
            Op::IsVariant { key, .. } if self.known(0) == Some(Kind::Tag) => {
                let tag = i64::from(self.vm.shapes.get(key)?.tag?);
                match self.plain(None)? {
                    Entry::Const(_, cell) => {
                        self.push(Entry::Const(Kind::Bool, i64::from(cell == tag)));
                    }
                    entry => {
                        let temp = self.temp(self.state.stack.len())?;
                        let (_, reg) = self.reg(entry, temp)?;
                        let test = Test {
                            op: BinOp::Eq,
                            kind: Kind::Tag,
                            a: Operand::Reg(reg),
                            b: Operand::Const(tag),
                        };
                        self.test(test, ip)?;
                    }
                }
            }
            Op::AssertCurrency { .. } | Op::CheckCurrency { .. } => {
                self.in_currency(wanted_currency(&code[ip])?)?;
            }
            Op::DecimalArith { op, .. } => {
                if self.known(0)? != Kind::Decimal || self.known(1)? != Kind::Decimal {
                    return None;
                }
                self.exact_binary(*op)?;
            }
            Op::MakeTuple(0) => self.push(Entry::Const(Kind::Nothing, 0)),
            Op::Load { .. } | Op::Str(_)
                if matches!(self.hot[ip], Hot::TakeText(..) | Hot::TakeShown(..)) =>
            {
                return None
            }
            Op::Load { var, take, .. } => {
                if !take {
                    if let Some(next) = self.load_part(var, ip) {
                        return Some(next);
                    }
                }
                return self.load(var, *take, ip);
            }
            // A text that goes back to its variable (v0.93).
            Op::Assign { .. } if matches!(self.hot[ip], Hot::PutText(_)) => return None,
            Op::Bind { var, mutable } => self.bind(var, *mutable)?,
            Op::Assign { var, .. } => self.assign(var)?,
            Op::Binary { op, .. } => return self.binary_of(*op, ip),
            Op::Not { .. } => {
                let entry = match self.plain(Some(Kind::Bool))? {
                    Entry::Const(Kind::Bool, cell) => {
                        Entry::Const(Kind::Bool, i64::from(cell == 0))
                    }
                    Entry::Test(test) => Entry::Test(Test {
                        op: opposite(test.op),
                        ..test
                    }),
                    // The jump after it is taken the other way.
                    Entry::Reg(Kind::Bool, reg)
                        if matches!(
                            code.get(next),
                            Some(Op::JumpIfFalse { .. } | Op::JumpIfTrue { .. })
                        ) && !self.facts.targets.contains(&next) =>
                    {
                        Entry::Test(Test {
                            op: BinOp::Eq,
                            kind: Kind::Int,
                            a: Operand::Reg(reg),
                            b: Operand::Const(0),
                        })
                    }
                    Entry::Reg(Kind::Bool, reg) => {
                        let temp = self.temp(self.state.stack.len())?;
                        self.emit(Ins::Not(temp, reg));
                        Entry::Reg(Kind::Bool, temp)
                    }
                    _ => return None,
                };
                self.push(entry);
            }
            Op::Neg { .. } => {
                let entry = self.plain(self.facts.kinds.get(&(ip as u32)).copied())?;
                let temp = self.temp(self.state.stack.len())?;
                let (kind, reg) = self.reg(entry, temp)?;
                self.emit(match kind {
                    Kind::Int => Ins::Neg(temp, reg),
                    Kind::Float => Ins::NegFloat(temp, reg),
                    Kind::Decimal => Ins::Calc(Calc::DecNeg, temp, reg, reg),
                    Kind::Money => Ins::Calc(Calc::MoneyNeg, temp, reg, reg),
                    _ => return None,
                });
                self.push(Entry::Reg(kind, temp));
            }
            Op::Pop => {
                match self.state.stack.last()? {
                    Entry::Real => self.emit(Ins::Drop),
                    _ => self.hold(),
                }
                self.state.stack.pop();
            }
            Op::Deref { .. } => match self.state.stack.last()? {
                Entry::Real if !self.leaf => self.emit(Ins::Owned),
                Entry::Real | Entry::Loan(_) | Entry::Copy(_) => return None,
                _ => {}
            },
            Op::Dup => return self.both(ip),
            Op::Jump(to) => {
                self.settle(self.state.stack.len())?;
                let state = self.state.clone();
                let label = self.goto(*to, state);
                self.emit(if *to <= ip {
                    Ins::Again(label)
                } else {
                    Ins::Jump(label)
                });
                self.ended = true;
            }
            Op::JumpIfFalse { target, .. } | Op::JumpIfTrue { target, .. } => {
                let when = matches!(code[ip], Op::JumpIfTrue { .. });
                let entry = self.plain(Some(Kind::Bool))?;
                self.branch(entry, when, (*target, None, 0))?;
            }
            Op::Enter => {
                let start = self.state.locals.len() as u32;
                self.state.scopes.push((start, 0));
            }
            Op::Exit => {
                let (start, _) = *self.state.scopes.last()?;
                // What was put off is made before its variable goes.
                let read = |entry: &Entry| matches!(entry, Entry::Copy(at) | Entry::Loan(at) if u32::from(*at) >= start);
                if self.state.stack.iter().any(read) {
                    return None;
                }
                if let Some(from) = self.held_from(&self.state.locals, start as usize) {
                    self.emit(Ins::Clear(from));
                }
                self.state.scopes.pop();
                self.state.locals.truncate(start as usize);
                self.items.retain(|at, _| u32::from(*at) < start);
                self.behind.retain(|at, _| u32::from(*at) < start);
            }
            Op::PopLoop => {
                if *self.state.loops.last()? == Turns::Real {
                    self.emit(Ins::EndLoop);
                }
                self.state.loops.pop();
            }
            Op::Repeat { .. } | Op::ForRange { .. } if self.leaf && self.counts => return None,
            Op::Repeat { after, .. } => {
                let entry = self.plain(Some(Kind::Int))?;
                self.settle(self.state.stack.len())?;
                let temp = self.temp(self.state.stack.len())?;
                let (Kind::Int, reg) = self.reg(entry, temp)? else {
                    return None;
                };
                let left = self.loop_reg(self.state.loops.len())?;
                let state = self.state.clone();
                let label = self.goto(*after, state);
                self.emit(Ins::Repeat(left, reg, label));
                self.room();
                self.state.loops.push(Turns::Repeat(left));
            }
            Op::RepeatNext { body, .. } => {
                let Turns::Repeat(left) = *self.state.loops.last()? else {
                    return None;
                };
                self.settle(self.state.stack.len())?;
                let state = self.state.clone();
                let label = self.goto(*body, state);
                self.emit(Ins::Repeated(left, label));
                self.state.loops.pop();
            }
            Op::ForRange {
                var,
                inclusive,
                after,
                ..
            } => {
                let [start, end] = self.take(Some(Kind::Int))?;
                if Builder::kind(end)? != Kind::Int || Builder::kind(start)? != Kind::Int {
                    return None;
                }
                self.settle(self.state.stack.len())?;
                let reg = self.loop_reg(self.state.loops.len())?;
                self.bring(start, reg)?;
                self.bring(end, reg + 1)?;
                let state = self.state.clone();
                let label = self.goto(*after, state);
                self.emit(if *inclusive {
                    Ins::Range(reg, label)
                } else {
                    Ins::RangeBelow(reg, label)
                });
                self.room();
                self.state.loops.push(Turns::Range(reg, *var));
            }
            Op::For {
                var, index, after, ..
            } => {
                // Over the array on the operand stack.
                if self.state.stack.last()? != &Entry::Real {
                    return None;
                }
                self.hold();
                self.state.stack.pop();
                self.settle(self.state.stack.len())?;
                let state = self.state.clone();
                let label = self.goto(*after, state);
                let count = self.state.loops.len() as u32 + 1;
                self.flat.loops.push((*var, *index, count));
                self.emit(Ins::Over(self.flat.loops.len() as u32 - 1));
                self.emit(Ins::Jump(label));
                self.state.loops.push(Turns::Real);
            }
            Op::BindIter { .. } => self.turn(ip)?,
            Op::ForNext { body } => {
                self.settle(self.state.stack.len())?;
                let state = self.state.clone();
                let label = self.goto(*body, state);
                // Straight to where the variable is bound, when the body is
                // this one.
                let same = self
                    .blocks
                    .get(body)
                    .is_some_and(|block| block.label == label);
                // In a run that counts, the ops passed over would cost, too.
                let turn = self.turns.get(body).copied();
                let turn = turn.filter(|_| same && !self.counts);
                match *self.state.loops.last()? {
                    Turns::Range(reg, var) => match turn {
                        Some((bound, _)) => {
                            self.emit(Ins::Next(reg, u8::try_from(var.at).ok()?, bound))
                        }
                        None => self.emit(Ins::Next(reg, reg, label)),
                    },
                    Turns::Real => match turn {
                        Some((bound, Some((kind, value, index)))) => {
                            self.emit(Ins::Step(kind, value, index, bound));
                        }
                        _ => self.emit(Ins::NextTurn(label)),
                    },
                    Turns::Repeat(_) => return None,
                }
                self.state.loops.pop();
            }
            Op::Borrow { var, path, .. } if path.is_empty() && !self.leaf => {
                let (at, local) = self.local(var)?;
                if local.plain.is_some() {
                    return None;
                }
                if ip < self.eager {
                    self.emit(Ins::Lend(at));
                    self.push(Entry::Real);
                } else {
                    if self.counts {
                        self.emit(Ins::Lendable(at));
                    }
                    self.push(Entry::Loan(at));
                }
            }
            // `for x in &order.lines`: the whole walk is one instruction.
            Op::ReadPlace { .. }
                if !self.leaf && !self.counts && matches!(self.hot[ip], Hot::Walk(_)) =>
            {
                return self.walk(ip);
            }
            Op::ReadPlace { var, path, .. }
                if !self.leaf
                    && var.at & Var::GLOBAL == 0
                    && matches!(path.last(), Some(PathOp::Field(_))) =>
            {
                self.read_part(var, path, ip)?;
            }
            Op::PlaceAssign { var, path, .. }
                if !self.leaf && matches!(path.last(), Some(PathOp::Field(_))) =>
            {
                self.write_part(var, path)?;
            }
            Op::MakeStruct {
                name,
                fields,
                base: false,
                ..
            } if !self.leaf => self.make(name, fields)?,
            Op::Try { .. } if !self.leaf => self.unwrap(ip)?,
            Op::ReadPlace { var, path, .. } => {
                if !matches!(path[..], [PathOp::Index]) {
                    return None;
                }
                let (at, local) = self.local(var)?;
                let kind = self.facts.kinds.get(&(ip as u32)).or(self.items.get(&at));
                let kind = *kind?;
                if local.plain.is_some() || kind == Kind::Nothing {
                    return None;
                }
                let index = self.plain(Some(Kind::Int))?;
                let temp = self.temp(self.state.stack.len())?;
                let (Kind::Int, index) = self.reg(index, temp)? else {
                    return None;
                };
                self.emit(Ins::Element(kind, temp, at, index));
                self.push(Entry::Reg(kind, temp));
            }
            Op::PlaceAssign { var, path, .. } => {
                if !matches!(path[..], [PathOp::Index]) || !self.vm.invariants.is_empty() {
                    return None;
                }
                let (at, local) = self.local(var)?;
                self.known(0)?;
                if local.plain.is_some() || self.known(1)? != Kind::Int || self.pending(at) {
                    return None;
                }
                let [index, value] = self.take(None)?;
                let temp = self.temp(self.state.stack.len())?;
                let (_, index) = self.reg(index, temp)?;
                let (kind, value) = self.reg(value, temp + 1)?;
                if kind == Kind::Nothing {
                    return None;
                }
                self.emit(Ins::SetElement(kind, at, index, value));
            }
            Op::Builtin { which, argc, .. } => return self.builtin(*which, *argc, ip),
            Op::Str(_) if self.known(0) == Some(Kind::Decimal) => return self.money_of(ip),
            Op::Str(text) if !self.leaf => return self.text(text, ip),
            Op::Stringify { .. } => {
                if !matches!(self.code.get(next), Some(Op::Concat { .. })) || self.leaf {
                    return None;
                }
                match *self.state.stack.last()? {
                    Entry::Real => {
                        self.hold();
                        self.state.stack.pop();
                        self.emit(Ins::AddTop);
                    }
                    _ => {
                        let kind = self.known(0)?;
                        // The op looks at the cap on the output first.
                        let capped = kind == Kind::Float
                            && (self.vm.max_output != u64::MAX || self.vm.audited());
                        if kind == Kind::Nothing || capped {
                            return None;
                        }
                        let entry = self.plain(None)?;
                        let temp = self.temp(self.state.stack.len())?;
                        let (kind, reg) = self.reg(entry, temp)?;
                        self.emit(Ins::AddPlain(kind, reg));
                    }
                }
                if self.state.stack.last()? != &Entry::Real {
                    return None;
                }
                return Some(next + 1);
            }
            Op::MakeArray(count) => {
                self.show_top(*count)?;
                self.emit(Ins::Array(u32::try_from(*count).ok()?));
                let left = self.state.stack.len() - count;
                self.state.stack.truncate(left);
                self.push(Entry::Real);
            }
            Op::MakeTuple(count) => {
                self.show_top(*count)?;
                self.emit(Ins::Tuple(u32::try_from(*count).ok()?));
                let left = self.state.stack.len() - count;
                self.state.stack.truncate(left);
                self.push(Entry::Real);
            }
            // `unwrap_or` needs no frame.
            Op::Call { .. } if matches!(self.hot[ip], Hot::Unwrap(_)) => return None,
            Op::Call { name, argc, .. } => {
                let func = *self.vm.names.get(name)? as u32;
                self.call(func, *argc, None)?;
            }
            Op::CallValue { argc, .. } => {
                let position = self.state.stack.len().checked_sub(argc + 1)?;
                let Entry::Copy(at) = self.state.stack[position] else {
                    return None;
                };
                let found = self.closures.iter().find(|closure| closure.at == at);
                let closure = found?.clone();
                self.call(closure.func, *argc, Some(closure))?;
            }
            Op::Return { span } => {
                if self.vm.funcs[self.func as usize].ensures.is_some() {
                    return None;
                }
                if self.framed {
                    self.back(*span)?;
                    return Some(next);
                }
                self.flat.returns.push(*span);
                let id = self.flat.returns.len() as u32 - 1;
                if *self.state.stack.last()? == Entry::Real {
                    if self.leaf {
                        return None;
                    }
                    self.emit(Ins::ReturnTop(id));
                    self.ended = true;
                    return Some(next);
                }
                let entry = self.plain(None)?;
                let temp = self.temp(self.state.stack.len())?;
                let (kind, reg) = self.reg(entry, temp)?;
                if self.leaf {
                    if *self.gives.get_or_insert(kind) != kind {
                        return None;
                    }
                    self.emit(if crate::prelude::in_prelude(span.start.line) {
                        Ins::ReturnOn(reg, id)
                    } else {
                        Ins::Return(reg, id)
                    });
                } else {
                    self.emit(Ins::ReturnOut(kind, reg, id));
                }
                self.ended = true;
            }
            Op::ContractBegin(_) => {
                if self.vm.audited() {
                    return None;
                }
                self.hold();
                self.state.checking.push(ip as u32);
            }
            Op::ContractCheck(_) => {
                self.must(ip)?;
                self.state.checking.pop();
            }
            Op::Assert { eq: false, .. } => {
                self.must(ip)?;
                self.push(Entry::Const(Kind::Bool, 1));
            }
            _ => return None,
        }
        Some(next)
    }

    /// `return` in a leaf that has a frame: what it gives is in a register when
    /// its type says so, and else on the operand stack.
    fn back(&mut self, span: Span) -> Option<()> {
        self.flat.returns.push(span);
        let id = self.flat.returns.len() as u32 - 1;
        match self.gives {
            Some(kind) => {
                let entry = self.plain(Some(kind))?;
                let temp = self.temp(self.state.stack.len())?;
                let (found, reg) = self.reg(entry, temp)?;
                if found != kind {
                    return None;
                }
                self.emit(Ins::Back(kind, reg, id));
            }
            None => {
                match *self.state.stack.last()? {
                    Entry::Real => {}
                    Entry::Copy(at) if !self.behind.contains_key(&at) && !self.counts => {
                        self.emit(Ins::Copy(at));
                        self.state.stack.pop();
                        self.push(Entry::Real);
                        self.point = None;
                    }
                    _ => self.show_top(1)?,
                }
                self.emit(Ins::BackTop(id));
            }
        }
        self.ended = true;
        Some(())
    }

    /// A literal text, or a part of one with values in it, and the texts that
    /// follow it at once.
    pub(super) fn text(&mut self, text: &str, ip: usize) -> Option<usize> {
        let adds = |ip: usize| match (self.code.get(ip), self.code.get(ip + 1)) {
            (Some(Op::Str(text)), Some(Op::Concat { .. })) if !self.facts.targets.contains(&ip) => {
                Some(text)
            }
            _ => None,
        };
        let part = adds(ip).is_some() && self.state.stack.last() == Some(&Entry::Real);
        let (mut whole, mut next) = (text.to_string(), if part { ip + 2 } else { ip + 1 });
        while let Some(more) = adds(next) {
            // Where memory counts, the room depends on the pieces.
            if self.counts && (part || !whole.is_empty()) {
                break;
            }
            whole.push_str(more);
            next += 2;
        }
        // A longer one costs more steps than its ops.
        if self.counts && whole.len() >= 1024 {
            return None;
        }
        // One that is alone is a copy with no more room than it needs.
        if self.counts && next == ip + 1 && !whole.is_empty() {
            return None;
        }
        self.flat.room = self.flat.room.checked_sub(whole.len())?;
        self.flat.texts.push(whole);
        let id = self.flat.texts.len() as u32 - 1;
        if part {
            self.emit(Ins::AddText(id));
        } else {
            self.emit(Ins::Text(id));
            self.push(Entry::Real);
        }
        Some(next)
    }

    /// The frame's list of loops has room for one more, which counts.
    pub(super) fn room(&mut self) {
        if self.counts {
            let count = self.state.loops.len() as u32 + 1;
            self.emit(Ins::Room(count));
        }
    }

    /// Leave at `ip` unless the `bool` on top is true, and drop it.
    pub(super) fn must(&mut self, ip: usize) -> Option<()> {
        if self.known(0) != Some(Kind::Bool) {
            return None;
        }
        self.settle(self.state.stack.len() - 1)?;
        let entry = *self.state.stack.last()?;
        let mut state = self.state.clone();
        // The test is not kept for the op: it is false there.
        *state.stack.last_mut()? = Entry::Const(Kind::Bool, 0);
        let label = self.leave_at(ip, state);
        // The op is paid for, and will run after all.
        if let Some(leave) = self.leaves.last_mut() {
            leave.own = 1;
        }
        let entry = match entry {
            Entry::Copy(_) => self.plain(Some(Kind::Bool))?,
            entry => {
                self.hold();
                self.state.stack.pop();
                entry
            }
        };
        self.jump_if(entry, false, label)
    }

    pub(super) fn load(&mut self, var: &Var, take: bool, ip: usize) -> Option<usize> {
        if var.at & Var::GLOBAL != 0 {
            let slot = self.vm.slots.get((var.at & !Var::GLOBAL) as usize)?;
            let value = slot.value.as_ref()?;
            let kind = Kind::of_value(value)?;
            self.push(Entry::Const(kind, kind.cell(value)?));
            return Some(ip + 1);
        }
        let (at, local) = self.local(var)?;
        match local.plain {
            Some(_) if self.counts && take => return None,
            Some(kind) => self.push(Entry::Reg(kind, local.reg)),
            None => {
                // What a copy costs is for the ops to say: that of a function
                // value is a step, as of a number.
                if self.counts {
                    let known = self.closures.iter().any(|closure| closure.at == at);
                    if take || !known || ip < self.eager {
                        return None;
                    }
                    self.push(Entry::Copy(at));
                    return Some(ip + 1);
                }
                // `for x in xs`: the whole walk is one instruction.
                if let Some(next) = self.walk(ip) {
                    return Some(next);
                }
                if self.leaf {
                    return None;
                }
                if take {
                    if self.pending(at) {
                        return None;
                    }
                    self.emit(Ins::Move(at));
                    self.push(Entry::Real);
                } else if ip < self.eager {
                    self.emit(Ins::Copy(at));
                    self.push(Entry::Real);
                } else {
                    self.push(Entry::Copy(at));
                }
            }
        }
        Some(ip + 1)
    }

    pub(super) fn bind(&mut self, var: &Var, mutable: bool) -> Option<()> {
        let at = u8::try_from(var.at).ok()?;
        let count = self.state.locals.len();
        let start = self.state.scopes.last()?.0 as usize;
        if at as usize > count || (at as usize) < start {
            return None;
        }
        let like = self
            .facts
            .kinds
            .get(&(self.ip as u32).checked_sub(1)?)
            .copied();
        let lent = self.facts.lent.contains(&(var.at, var.name));
        let plain = match self.state.stack.last()? {
            Entry::Real => like.filter(|_| !lent),
            Entry::Copy(at) => {
                let behind = self.behind.get(at).copied().or(like);
                if behind.is_none() && !self.matched_in_place(var, self.ip) {
                    return None;
                }
                behind.filter(|_| !lent)
            }
            Entry::Loan(_) => return None,
            entry => Builder::kind(*entry).filter(|_| !lent),
        };
        // What a variable that is lent holds, all the same.
        let behind = match self.state.stack.last()? {
            Entry::Real => like,
            Entry::Copy(at) => self.behind.get(at).copied().or(like),
            entry => Builder::kind(*entry),
        };
        let old = self.state.locals.get(at as usize).copied();
        if (old.is_some_and(|old| old.plain.is_none())) != plain.is_none() && old.is_some() {
            return None;
        }
        let local = Local {
            name: var.name,
            mutable,
            plain,
            reg: at,
            currency: self.facts.currency_of(var.at, var.name),
        };
        if plain.is_some() {
            self.release_but_top(at)?;
            let entry = self.plain(like)?;
            self.keep_currency(entry, local)?;
            self.bring_into(entry, at)?;
        } else {
            if self.pending(at) || self.state.stack.contains(&Entry::Loan(at)) {
                return None;
            }
            if let Entry::Copy(from) = *self.state.stack.last()? {
                if !self.behind.contains_key(&from) && self.matched_in_place(var, self.ip) {
                    self.emit(Ins::Lend(from));
                    self.state.stack.pop();
                    self.push(Entry::Real);
                    self.point = None;
                }
            }
            self.show_top(1)?;
            self.flat.shown.push(Shown {
                at,
                kind: Kind::Nothing,
                local,
            });
            self.emit(Ins::Bind(self.flat.shown.len() as u32 - 1));
            self.state.stack.pop();
        }
        match self.state.locals.get_mut(at as usize) {
            Some(old) => *old = local,
            None => {
                self.state.locals.push(local);
                self.state.scopes.last_mut()?.1 += 1;
            }
        }
        self.items.remove(&at);
        self.behind.remove(&at);
        if let (None, Some(kind)) = (plain, behind) {
            self.behind.insert(at, kind);
        }
        Some(())
    }

    /// [`Builder::release`], but not of the top operand, which is what the
    /// variable gets.
    pub(super) fn release_but_top(&mut self, at: u8) -> Option<()> {
        self.hold();
        let top = self.state.stack.pop()?;
        let released = self.release(at);
        self.state.stack.push(top);
        released
    }

    /// Bring a value into the register of a variable: where it is made, when
    /// the instruction before this one made it.
    pub(super) fn bring_into(&mut self, entry: Entry, at: u8) -> Option<()> {
        if let Entry::Reg(_, reg) = entry {
            let last = self.out.len();
            let placed = self.labels.contains(&Some(last as u32));
            let spare = reg as usize >= self.first_free;
            if spare && !placed {
                if let Some(to) = self.out.last_mut().and_then(result_of) {
                    if *to == reg {
                        *to = at;
                        // Its currency goes with it, known or not.
                        match self.coins.remove(&reg) {
                            Some(currency) => self.coins.insert(at, currency),
                            None => self.coins.remove(&at),
                        };
                        return Some(());
                    }
                }
            }
        }
        self.bring(entry, at)?;
        Some(())
    }

    pub(super) fn assign(&mut self, var: &Var) -> Option<()> {
        let (at, local) = self.local(var)?;
        if let Some(kind) = local.plain {
            if !local.mutable {
                return None;
            }
            self.release_but_top(at)?;
            let entry = self.plain(Some(kind))?;
            if Builder::kind(entry)? != kind {
                return None;
            }
            self.keep_currency(entry, local)?;
            return self.bring_into(entry, at);
        }
        self.release_but_top(at)?;
        match self.state.stack.last()? {
            Entry::Real => {
                self.emit(Ins::Assign(at));
                self.state.stack.pop();
            }
            Entry::Loan(_) => return None,
            Entry::Copy(from) if !self.behind.contains_key(from) => return None,
            _ => {
                let entry = self.plain(None)?;
                let temp = self.temp(self.state.stack.len())?;
                let (kind, reg) = self.reg(entry, temp)?;
                self.emit(Ins::AssignPlain(kind, at, reg));
            }
        }
        Some(())
    }

    /// The value `entry` goes to the variable `local`: when its type names a
    /// currency, the amount is in that one, or the code leaves.
    fn keep_currency(&mut self, entry: Entry, local: Local) -> Option<()> {
        let Some(wanted) = local.currency else {
            return Some(());
        };
        if Builder::kind(entry)? != Kind::Money || self.currency(entry) == Some(wanted) {
            return Some(());
        }
        let Entry::Reg(_, reg) = entry else {
            return None;
        };
        self.emit(Ins::Currency(reg, wanted));
        self.coins.insert(reg, wanted);
        Some(())
    }

    /// An operator, by the kinds of its operands: where to go on.
    fn binary_of(&mut self, op: BinOp, ip: usize) -> Option<usize> {
        let exact = |kind: Option<Kind>| matches!(kind, Some(Kind::Decimal | Kind::Money));
        let gives = self.facts.kinds.get(&(ip as u32)).copied();
        let (left, right) = (self.known(1), self.known(0));
        if !(exact(left) || exact(right) || exact(gives)) {
            self.binary(op, ip)?;
            return Some(ip + 1);
        }
        // Of the two, one says what the other is.
        let like = match (op, left.or(right)) {
            (BinOp::Mul, Some(Kind::Money)) => Some(Kind::Int),
            (BinOp::Mul, Some(Kind::Int)) => Some(Kind::Money),
            (_, known) => known.or(gives),
        };
        let both = self.take::<2>(like)?;
        both.into_iter().for_each(|entry| self.push(entry));
        let tests = matches!(
            op,
            BinOp::Eq | BinOp::NotEq | BinOp::Lt | BinOp::LtEq | BinOp::Gt | BinOp::GtEq
        );
        match (self.known(1)?, self.known(0)?) {
            (Kind::Money, Kind::Money) if tests => return self.compare_money(op, ip),
            (Kind::Decimal, Kind::Decimal) if tests => self.binary(op, ip)?,
            _ => self.exact_binary(op)?,
        }
        Some(ip + 1)
    }

    pub(super) fn binary(&mut self, op: BinOp, ip: usize) -> Option<()> {
        // Of the two, one says what the other is.
        let tests = matches!(
            op,
            BinOp::Eq | BinOp::NotEq | BinOp::Lt | BinOp::LtEq | BinOp::Gt | BinOp::GtEq
        );
        // A number and an amount may meet in `*`, but then the result is no
        // plain value.
        let gives = self.facts.kinds.get(&(ip as u32)).copied();
        let like = if tests {
            self.known(0).or(self.known(1))
        } else {
            gives.or(self.known(0).filter(|_| self.known(1).is_some()))
        };
        let [a, b] = self.take(like)?;
        let kind = Builder::kind(a)?;
        if Builder::kind(b)? != kind || kind == Kind::Nothing {
            return None;
        }
        // Of these only what follows may be done: `a < b`.
        if !tests && matches!(kind, Kind::Date | Kind::Tag) {
            return None;
        }
        let position = self.state.stack.len();
        let temp = self.temp(position)?;
        let spare = self.temp(position + 1)?;
        if tests {
            if matches!(kind, Kind::Bool | Kind::Tag) && !matches!(op, BinOp::Eq | BinOp::NotEq) {
                return None;
            }
            let mut side = |entry: Entry, temp: Reg| {
                Some(match entry {
                    Entry::Const(_, cell) => Operand::Const(cell),
                    entry => Operand::Reg(self.reg(entry, temp)?.1),
                })
            };
            let test = Test {
                op,
                kind,
                a: side(a, temp)?,
                b: side(b, spare)?,
            };
            return self.test(test, ip);
        }
        if kind == Kind::Bool {
            return None;
        }
        if kind == Kind::Float {
            let (_, a) = self.reg(a, temp)?;
            let (_, b) = self.reg(b, spare)?;
            self.emit(Ins::Float(op, temp, a, b));
            self.push(Entry::Reg(kind, temp));
            return Some(());
        }
        let small = |entry: Entry| match entry {
            Entry::Const(_, cell) => i32::try_from(cell).ok(),
            _ => None,
        };
        let with = match (op, small(a), small(b)) {
            (BinOp::Add, _, Some(n)) => Some((a, Ins::AddInt(temp, 0, n))),
            (BinOp::Add, Some(n), _) => Some((b, Ins::AddInt(temp, 0, n))),
            (BinOp::Sub, _, Some(n)) if n != i32::MIN => Some((a, Ins::AddInt(temp, 0, -n))),
            (BinOp::Mul, _, Some(n)) => Some((a, Ins::MulInt(temp, 0, n))),
            (BinOp::Mul, Some(n), _) => Some((b, Ins::MulInt(temp, 0, n))),
            (BinOp::Div, _, Some(n)) if !self.vm.audited() && n != 0 && n != -1 => Some((
                a,
                if n > 0 && n & (n - 1) == 0 {
                    Ins::DivBits(temp, 0, n.trailing_zeros() as u8)
                } else {
                    Ins::DivInt(temp, 0, n)
                },
            )),
            (BinOp::Rem, _, Some(n)) if n != 0 && n != -1 => Some((
                a,
                if n > 0 && n & (n - 1) == 0 {
                    Ins::RemBits(temp, 0, n.trailing_zeros() as u8)
                } else {
                    Ins::RemInt(temp, 0, n)
                },
            )),
            _ => None,
        };
        let ins = match with {
            Some((of, ins)) => {
                let (_, of) = self.reg(of, temp)?;
                match ins {
                    Ins::AddInt(to, _, n) => Ins::AddInt(to, of, n),
                    Ins::MulInt(to, _, n) => Ins::MulInt(to, of, n),
                    Ins::DivInt(to, _, n) => Ins::DivInt(to, of, n),
                    Ins::RemInt(to, _, n) => Ins::RemInt(to, of, n),
                    Ins::DivBits(to, _, n) => Ins::DivBits(to, of, n),
                    Ins::RemBits(to, _, n) => Ins::RemBits(to, of, n),
                    _ => return None,
                }
            }
            None => {
                let (_, a) = self.reg(a, temp)?;
                let (_, b) = self.reg(b, spare)?;
                match op {
                    BinOp::Add => Ins::Add(temp, a, b),
                    BinOp::Sub => Ins::Sub(temp, a, b),
                    BinOp::Mul => Ins::Mul(temp, a, b),
                    BinOp::Div if self.vm.audited() => Ins::DivWhole(temp, a, b),
                    BinOp::Div => Ins::Div(temp, a, b),
                    BinOp::Rem => Ins::Rem(temp, a, b),
                    _ => return None,
                }
            }
        };
        self.emit(ins);
        self.push(Entry::Reg(Kind::Int, temp));
        Some(())
    }

    /// A test of plain values, which cannot fail: it is made when it is used,
    /// if that is at once.
    pub(super) fn test(&mut self, test: Test, ip: usize) -> Option<()> {
        let next = match self.code.get(ip + 1) {
            Some(Op::Dup | Op::Not { .. }) => self.code.get(ip + 2),
            Some(Op::ContractCheck(_) | Op::Assert { eq: false, .. }) => None,
            next => next,
        };
        let at_once = matches!(next, Some(Op::JumpIfFalse { .. } | Op::JumpIfTrue { .. }))
            || matches!(
                self.code.get(ip + 1),
                Some(Op::ContractCheck(_) | Op::Assert { eq: false, .. })
            );
        if at_once && !self.facts.targets.contains(&(ip + 1)) {
            self.push(Entry::Test(test));
        } else {
            let temp = self.temp(self.state.stack.len())?;
            self.compute_test(test, temp)?;
            self.push(Entry::Reg(Kind::Bool, temp));
        }
        Some(())
    }

    /// `&&` and `||`: the left side is on the stack.
    pub(super) fn both(&mut self, ip: usize) -> Option<usize> {
        let when = match self.code.get(ip + 1)? {
            Op::JumpIfFalse { .. } => false,
            Op::JumpIfTrue { .. } => true,
            _ => return None,
        };
        let (Op::JumpIfFalse { target, .. } | Op::JumpIfTrue { target, .. }) = &self.code[ip + 1]
        else {
            return None;
        };
        let inner =
            self.facts.targets.contains(&(ip + 1)) || self.facts.targets.contains(&(ip + 2));
        if inner || !matches!(self.code.get(ip + 2)?, Op::Pop) {
            return None;
        }
        let entry = self.plain(Some(Kind::Bool))?;
        let way = self.thread(*target, when);
        self.branch(entry, when, way)?;
        // The `Pop` runs only when it does not jump.
        self.own = Some((2, 1));
        Some(ip + 3)
    }

    pub(super) fn builtin(&mut self, which: Builtin, argc: usize, ip: usize) -> Option<usize> {
        let next = ip + 1;
        if self.exact_builtin(which, argc).is_some() {
            return Some(next);
        }
        let known = matches!(
            which,
            Builtin::Push | Builtin::Min | Builtin::Max | Builtin::Abs
        );
        if self.counts && !known {
            return None;
        }
        match (which, argc) {
            (Builtin::Len, 1) => {
                let Entry::Copy(at) = *self.state.stack.last()? else {
                    return None;
                };
                self.hold();
                self.state.stack.pop();
                let temp = self.temp(self.state.stack.len())?;
                self.emit(Ins::Len(temp, at));
                self.push(Entry::Reg(Kind::Int, temp));
            }
            (Builtin::Push, 2) => {
                let count = self.state.stack.len();
                let Entry::Loan(at) = *self.state.stack.get(count.checked_sub(2)?)? else {
                    return None;
                };
                if self.pending(at) {
                    return None;
                }
                if *self.state.stack.last()? == Entry::Real {
                    self.hold();
                    self.state.stack.pop();
                    self.emit(Ins::PushTop(at));
                } else {
                    self.known(0)?;
                    let entry = self.plain(None)?;
                    let temp = self.temp(self.state.stack.len())?;
                    let (kind, reg) = self.reg(entry, temp)?;
                    if kind == Kind::Nothing {
                        return None;
                    }
                    self.emit(Ins::Push(kind, at, reg));
                    self.items.entry(at).or_insert(kind);
                }
                self.state.stack.pop();
                // The new length, which is nearly never used.
                if matches!(self.code.get(next), Some(Op::Pop))
                    && !self.facts.targets.contains(&next)
                {
                    return Some(next + 1);
                }
                let temp = self.temp(self.state.stack.len())?;
                // This never leaves: the variable holds an array.
                self.emit(Ins::Len(temp, at));
                self.push(Entry::Reg(Kind::Int, temp));
            }
            (Builtin::Min | Builtin::Max, 2) => {
                if self.known(0)? != Kind::Int || self.known(1)? != Kind::Int {
                    return None;
                }
                let [a, b] = self.take(None)?;
                let temp = self.temp(self.state.stack.len())?;
                let (_, a) = self.reg(a, temp)?;
                let (_, b) = self.reg(b, temp + 1)?;
                self.emit(if which == Builtin::Min {
                    Ins::Min(temp, a, b)
                } else {
                    Ins::Max(temp, a, b)
                });
                self.push(Entry::Reg(Kind::Int, temp));
            }
            (Builtin::MapGet, 2) => return self.get_or(ip),
            (Builtin::MapHas | Builtin::SetHas, 2) => {
                let at = self.key_of(2)?;
                let [_, key] = self.take_key(None)?;
                let temp = self.temp(self.state.stack.len())?;
                let (_, key) = self.reg(key, temp)?;
                self.emit(Ins::Has(temp, at, key));
                self.push(Entry::Reg(Kind::Bool, temp));
            }
            (Builtin::SetInsert, 2) => {
                let at = self.key_of(2)?;
                if self.pending(at) {
                    return None;
                }
                let [_, key] = self.take_key(None)?;
                let temp = self.temp(self.state.stack.len())?;
                let (_, key) = self.reg(key, temp)?;
                self.emit(Ins::InsertItem(temp, at, key));
                self.push(Entry::Reg(Kind::Bool, temp));
            }
            // What was there before is nearly never used.
            (Builtin::MapInsert, 3)
                if matches!(self.code.get(next), Some(Op::Pop))
                    && !self.facts.targets.contains(&next) =>
            {
                self.insert()?;
                return Some(next + 1);
            }
            (Builtin::Abs, 1) => {
                if self.known(0)? != Kind::Int {
                    return None;
                }
                let a = self.plain(None)?;
                let temp = self.temp(self.state.stack.len())?;
                let (_, a) = self.reg(a, temp)?;
                self.emit(Ins::Abs(temp, a));
                self.push(Entry::Reg(Kind::Int, temp));
            }
            _ => return None,
        }
        Some(next)
    }

    /// The variable of the map or the set that is the first of the last
    /// `argc` operands, when the key after it is an `int` that is known.
    pub(super) fn key_of(&self, argc: usize) -> Option<u8> {
        let first = self.state.stack.len().checked_sub(argc)?;
        let (Entry::Loan(at) | Entry::Copy(at)) = self.state.stack[first] else {
            return None;
        };
        (self.known(argc - 2)? == Kind::Int).then_some(at)
    }

    /// The operands after that variable, which stays as it is.
    pub(super) fn take_key<const N: usize>(&mut self, like: Option<Kind>) -> Option<[Entry; N]> {
        let first = self.state.stack.len().checked_sub(N)?;
        for position in first + 1..first + N {
            if let Entry::Copy(at) = self.state.stack[position] {
                let kind = self.behind.get(&at).copied().or(like)?;
                let temp = self.temp(position)?;
                self.emit(Ins::Get(kind, temp, at));
                self.state.stack[position] = Entry::Reg(kind, temp);
                self.point = None;
            }
        }
        self.hold();
        let mut taken = [Entry::Real; N];
        taken.copy_from_slice(&self.state.stack[first..]);
        self.state.stack.truncate(first);
        Some(taken)
    }

    /// `m.insert(key, value)` whose result is dropped.
    pub(super) fn insert(&mut self) -> Option<()> {
        let first = self.state.stack.len().checked_sub(3)?;
        let (Entry::Loan(at) | Entry::Copy(at)) = self.state.stack[first] else {
            return None;
        };
        // Neither the key nor the value may be a copy of the map.
        if self.state.stack[..first].contains(&Entry::Copy(at)) {
            return None;
        }
        let real = |entry: &Entry| *entry == Entry::Real;
        let count = first + 2;
        // A text that a variable holds is copied now.
        if let Entry::Copy(key) = self.state.stack[first + 1] {
            if !self.behind.contains_key(&key) {
                if real(&self.state.stack[count]) {
                    return None;
                }
                self.emit(Ins::Copy(key));
                self.state.stack[first + 1] = Entry::Real;
                self.point = None;
            }
        }
        if let Entry::Copy(value) = self.state.stack[count] {
            if !self.behind.contains_key(&value) {
                self.emit(Ins::Copy(value));
                self.state.stack[count] = Entry::Real;
                self.point = None;
            }
        }
        // Each operand is in a variable's register or in that of its place,
        // so what is not in one yet goes to that of its place.
        let (for_key, for_value) = (self.temp(first + 1)?, self.temp(count)?);
        let key_real = real(&self.state.stack[first + 1]);
        if !key_real && self.known(1)? != Kind::Int {
            return None;
        }
        if real(&self.state.stack[count]) {
            self.hold();
            let key = if key_real {
                NONE
            } else {
                self.reg(self.state.stack[first + 1], for_key)?.1
            };
            self.emit(Ins::InsertTop(at, key));
        } else {
            if self.known(0)? == Kind::Nothing {
                return None;
            }
            self.hold();
            let (kind, value) = self.reg(self.state.stack[count], for_value)?;
            if key_real {
                self.emit(Ins::InsertAt(kind, at, value));
            } else {
                let (_, key) = self.reg(self.state.stack[first + 1], for_key)?;
                self.emit(Ins::InsertKey(kind, at, key, value));
            }
        }
        self.state.stack.truncate(first);
        Some(())
    }

    /// `m.get(key).unwrap_or(fallback)` with plain values, or with a text of
    /// a variable as the key.
    pub(super) fn get_or(&mut self, ip: usize) -> Option<usize> {
        let text = match self.state.stack.last()? {
            Entry::Copy(key) if !self.behind.contains_key(key) => Some(*key),
            _ => None,
        };
        let at = match text {
            Some(_) => match self.state.stack.iter().rev().nth(1)? {
                Entry::Loan(at) | Entry::Copy(at) => *at,
                _ => return None,
            },
            None => self.key_of(2)?,
        };
        // The fallback, the call, and what follows a call.
        let call = ip + 2;
        if self.flat.ensures
            || !matches!(self.hot.get(call)?, Hot::Unwrap(_))
            || (ip + 1..=call).any(|at| self.facts.targets.contains(&at))
        {
            return None;
        }
        let fallback = match self.code.get(ip + 1)? {
            Op::Int(n) => Entry::Const(Kind::Int, *n),
            Op::Bool(b) => Entry::Const(Kind::Bool, i64::from(*b)),
            Op::Float(x) => Entry::Const(Kind::Float, x.to_bits() as i64),
            Op::Load { var, .. } if var.at & Var::GLOBAL == 0 => {
                let (_, local) = self.local(var)?;
                Entry::Reg(local.plain?, local.reg)
            }
            _ => return None,
        };
        if let Some(text) = text {
            self.hold();
            let count = self.state.stack.len() - 2;
            self.state.stack.truncate(count);
            let (temp, spare) = (self.temp(count)?, self.temp(count + 1)?);
            let (kind, fallback) = self.reg(fallback, spare)?;
            self.emit(Ins::GetOrText(kind, temp, at, text, fallback));
            self.push(Entry::Reg(kind, temp));
            return Some(call + 1);
        }
        let [_, key] = self.take_key(None)?;
        // The key may be in the register after the first.
        let position = self.state.stack.len();
        let (temp, spare) = (self.temp(position)?, self.temp(position + 2)?);
        let (_, key) = self.reg(key, temp)?;
        let (kind, fallback) = self.reg(fallback, spare)?;
        self.emit(Ins::GetOr(kind, temp, at, key, fallback));
        self.push(Entry::Reg(kind, temp));
        Some(call + 1)
    }

    /// The variables of the next turn of a `for` loop.
    pub(super) fn turn(&mut self, ip: usize) -> Option<()> {
        let start = self.state.locals.len();
        match *self.state.loops.last()? {
            Turns::Range(reg, var) => {
                let at = u8::try_from(var.at).ok()?;
                if at as usize != start || self.facts.lent.contains(&(var.at, var.name)) {
                    return None;
                }
                self.emit(Ins::Mov(at, reg));
                self.state.locals.push(Local {
                    name: var.name,
                    mutable: false,
                    plain: Some(Kind::Int),
                    reg: at,
                    currency: None,
                });
                self.state.scopes.last_mut()?.1 += 1;
                let bound = self.label();
                self.place(bound);
                if ip > 0 && matches!(self.code[ip - 1], Op::Enter) {
                    self.turns.insert(ip - 1, (bound, None));
                }
            }
            Turns::Real => {
                let (var, index) = self.loop_vars(ip)?;
                let first = start + usize::from(index.is_some());
                if var.at as usize != first
                    || index.is_some_and(|index| index.at as usize != start)
                    || index.is_some_and(|index| self.facts.lent.contains(&(index.at, index.name)))
                {
                    return None;
                }
                let at = u8::try_from(var.at).ok()?;
                let kind = self.facts.kinds.get(&(ip as u32)).copied();
                let kind = kind.or_else(|| self.walked_kind(ip));
                // `for x in &mut xs` lends each element.
                let (at_for, _) = self.for_op(ip)?;
                let lends = matches!(
                    self.code.get(at_for.checked_sub(1)?),
                    Some(Op::Borrow { .. })
                );
                let behind = kind;
                let kind =
                    kind.filter(|_| !lends && !self.facts.lent.contains(&(var.at, var.name)));
                let index_at = match index {
                    Some(index) => u8::try_from(index.at).ok()?,
                    None => NONE,
                };
                match kind {
                    Some(kind) => {
                        self.emit(Ins::Turn(kind, at, index_at));
                        let bound = self.label();
                        self.place(bound);
                        if matches!(self.code[ip - 1], Op::Enter) {
                            let turn = Some((kind, at, index_at));
                            self.turns.insert(ip - 1, (bound, turn));
                        }
                    }
                    // A run that counts copies the element, or moves it. An
                    // audited one leaves that to the ops, so that the memory is
                    // counted when it always was.
                    None if self.counts && (lends || self.vm.audited()) => return None,
                    None => {
                        if !self.counts {
                            self.turning.insert((at, var.name));
                        }
                        self.flat.shown.push(Shown {
                            at,
                            kind: Kind::Nothing,
                            local: Local {
                                name: var.name,
                                mutable: false,
                                plain: None,
                                reg: at,
                                currency: None,
                            },
                        });
                        let shown = self.flat.shown.len() as u32 - 1;
                        let taken = self.facts.taken.contains(&(var.at, var.name));
                        self.emit(if taken || self.counts {
                            Ins::TurnOther(index_at, shown)
                        } else {
                            Ins::TurnLent(index_at, shown)
                        });
                    }
                }
                if let Some(index) = index {
                    self.state.locals.push(Local {
                        name: index.name,
                        mutable: false,
                        plain: Some(Kind::Int),
                        reg: index_at,
                        currency: None,
                    });
                }
                self.state.locals.push(Local {
                    name: var.name,
                    mutable: false,
                    plain: kind,
                    reg: at,
                    currency: None,
                });
                self.state.scopes.last_mut()?.1 += 1 + u32::from(index.is_some());
                if let (None, Some(kind)) = (kind, behind) {
                    self.behind.insert(at, kind);
                }
            }
            Turns::Repeat(_) => return None,
        }
        Some(())
    }

    /// The `for` op whose turn begins at `ip`.
    pub(super) fn for_op(&self, ip: usize) -> Option<(usize, &'a Op)> {
        let at = ip.checked_sub(2)?;
        let op = self.code.get(at)?;
        matches!(op, Op::For { .. }).then_some((at, op))
    }

    pub(super) fn loop_vars(&self, ip: usize) -> Option<(Var, Option<Var>)> {
        match self.for_op(ip)?.1 {
            Op::For { var, index, .. } => Some((*var, *index)),
            _ => None,
        }
    }

    /// The kind of the elements of the array that the loop at `ip` walks,
    /// from what is known of the variable.
    pub(super) fn walked_kind(&self, ip: usize) -> Option<Kind> {
        let (at, _) = self.for_op(ip)?;
        match self.code.get(at.checked_sub(1)?)? {
            Op::Load { var, .. } => self.items.get(&u8::try_from(var.at).ok()?).copied(),
            _ => None,
        }
    }

    /// `for x in &xs` from the op that brings `xs`: all of it.
    pub(super) fn walk(&mut self, ip: usize) -> Option<usize> {
        let Hot::Walk(id) = self.hot[ip] else {
            return None;
        };
        let ops = self.covers(ip)?;
        let body = ip + ops;
        let Op::For { after, .. } = self.code[body - 1] else {
            return None;
        };
        self.show(ip, body)?;
        self.settle(self.state.stack.len())?;
        let state = self.state.clone();
        let label = self.goto(after, state);
        self.emit(Ins::Walk(id, u16::try_from(ops).ok()?));
        self.emit(Ins::Jump(label));
        self.state.loops.push(Turns::Real);
        Some(body)
    }
}
