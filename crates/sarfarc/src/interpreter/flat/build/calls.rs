//! Calls of leaves, leaves whose code is put in their caller's, and ops that
//! a region runs as they are.

use super::super::super::hot::Hot;
use super::super::{Arg, Entering, Source};
use super::*;

impl<'a> Builder<'_, 'a> {
    /// Call the leaf for the function at `func`: its arguments go to its
    /// first registers, after what the closure captured.
    pub(super) fn call(&mut self, func: u32, argc: usize, closure: Option<Captured>) -> Option<()> {
        let from = self.state.stack.len().checked_sub(argc)?;
        let mut kinds: Vec<Option<Kind>> = closure.as_ref().map_or(Vec::new(), |closure| {
            closure.kinds.iter().copied().map(Some).collect()
        });
        for i in (0..argc).rev() {
            kinds.push(self.known(i));
        }
        let captured = kinds.len() - argc;
        let unit = leaf(self.vm, self.flat, func, &kinds, captured)?;
        // Each amount in the currency that the type of its parameter names.
        for i in 0..argc {
            let (_, wanted) = self.flat.units[unit as usize].params[captured + i];
            let (Some(wanted), Some(Kind::Money)) = (wanted, kinds[captured + i]) else {
                continue;
            };
            let entry = self.state.stack[from + i];
            match self.currency(entry) {
                Some(known) if known == wanted => {}
                None if matches!(entry, Entry::Reg(..)) => {
                    let Entry::Reg(_, reg) = entry else {
                        return None;
                    };
                    self.emit(Ins::Currency(reg, wanted));
                    self.coins.insert(reg, wanted);
                }
                _ => return None,
            }
        }
        if self.flat.units[unit as usize].framed {
            return self.call_framed(unit, argc, closure);
        }
        let gives = self.flat.units[unit as usize].gives?;
        self.hold();
        if self.inline(unit, gives, argc, closure.as_ref()).is_some() {
            return Some(());
        }
        let taken = argc + usize::from(closure.is_some());
        let result = self.temp(from + argc - taken)?;
        // In place when each argument is above what was captured; else above
        // all of them.
        let in_place = (0..argc).all(|i| {
            let there = self.temp(from + i);
            match self.state.stack[from + i] {
                Entry::Reg(_, reg) => Some(reg) == there || (reg as usize) < self.first_free,
                Entry::Test(_) => false,
                _ => true,
            }
        });
        let base = if in_place && captured == taken - argc {
            result as usize
        } else if in_place && captured == 0 {
            result as usize + 1
        } else {
            self.temp(from + argc + 2)? as usize
        };
        if base + kinds.len() + 4 >= WINDOW {
            return None;
        }
        if let Some(closure) = &closure {
            for i in 0..captured {
                self.emit(Ins::Mov((base + i) as Reg, closure.first + i as Reg));
            }
        }
        for i in 0..argc {
            let entry = self.state.stack[from + i];
            self.bring(entry, (base + captured + i) as Reg)?;
        }
        // The arguments are the call's from here on.
        self.points.push(Point {
            func: self.func,
            ip: self.ip as u32,
            gives: u8::try_from(taken).ok()?,
            inside: None,
            state: self.state.clone(),
        });
        self.point = Some((self.ip, self.points.len() as u32 - 1));
        self.emit(Ins::CallLeaf(base as Reg, unit));
        let left = self.state.stack.len() - taken;
        self.state.stack.truncate(left);
        if base != result as usize && gives != Kind::Nothing {
            self.after(self.ip + 1, Entry::Reg(gives, base as Reg));
            self.emit(Ins::Mov(result, base as Reg));
        }
        self.point = None;
        self.push(if gives == Kind::Nothing {
            Entry::Const(gives, 0)
        } else {
            Entry::Reg(gives, result)
        });
        Some(())
    }

    /// Call a leaf that has a frame: what is plain goes to its registers, and
    /// what is not to the places of its variables.
    fn call_framed(&mut self, unit: u32, argc: usize, closure: Option<Captured>) -> Option<()> {
        if self.leaf {
            return None;
        }
        let first = self.out.len();
        let from = self.state.stack.len().checked_sub(argc)?;
        let taken = argc + usize::from(closure.is_some());
        let captured = closure.as_ref().map_or(0, |closure| closure.kinds.len());
        let params: Vec<_> = self.flat.units[unit as usize].params.clone();
        // It may change what it is lent.
        self.firm(self.state.stack.len() - taken)?;
        // A copy that was put off is made now, if nothing lies above it.
        for position in from..self.state.stack.len() {
            let plain = params.get(captured + position - from)?.0.is_some();
            let Entry::Copy(at) = self.state.stack[position] else {
                continue;
            };
            if plain || self.behind.contains_key(&at) {
                let temp = self.temp(position)?;
                let kind = self.bring(Entry::Copy(at), temp)?;
                self.state.stack[position] = Entry::Reg(kind, temp);
            } else {
                if self.counts || self.state.stack[position..].contains(&Entry::Real) {
                    return None;
                }
                self.emit(Ins::Copy(at));
                self.state.stack[position] = Entry::Real;
            }
            self.point = None;
        }
        let result = self.temp(from + argc - taken)?;
        // Above every operand, so that each is as it is until the call.
        let base = self.temp(from + argc + 2)? as usize;
        if base + params.len() + 4 >= WINDOW {
            return None;
        }
        let func = &self.vm.funcs[self.flat.units[unit as usize].func as usize];
        let (mut args, mut stacked) = (Vec::new(), 0);
        for (i, kind) in closure.iter().flat_map(|c| c.kinds.iter().enumerate()) {
            let from = closure.as_ref()?.first + i as Reg;
            if params[i].0.is_some() {
                self.emit(Ins::Mov((base + i) as Reg, from));
            } else {
                // One that the closure lends is a variable there.
                let arg = Arg::Plain(Source::Reg(*kind, from));
                args.push((u8::try_from(i).ok()?, func.params[i].name, arg));
            }
        }
        for i in 0..argc {
            let entry = self.state.stack[from + i];
            let at = captured + i;
            if params[at].0.is_some() {
                self.bring(entry, (base + at) as Reg)?;
                continue;
            }
            let arg = match entry {
                Entry::Real => {
                    stacked += 1;
                    Arg::Plain(Source::Stack)
                }
                Entry::Loan(var) => Arg::Loan(var),
                Entry::Reg(kind, reg) => Arg::Plain(Source::Reg(kind, reg)),
                Entry::Const(kind, cell) if kind != Kind::Nothing => {
                    Arg::Plain(Source::Cell(kind, cell))
                }
                _ => return None,
            };
            args.push((u8::try_from(at).ok()?, func.params[at].name, arg));
        }
        let span = self.code[self.ip].span()?;
        // The arguments are the call's from here on.
        self.spend(2)?;
        self.points.push(Point {
            func: self.func,
            ip: self.ip as u32,
            gives: u8::try_from(taken).ok()?,
            inside: None,
            state: self.state.clone(),
        });
        self.point = Some((self.ip, self.points.len() as u32 - 1));
        let id = self.flat.entering.len();
        self.flat.entering.push(Entering {
            unit,
            base: base as Reg,
            slots: self.state.locals.len(),
            args,
            stacked,
            span,
            door: self.doors.len() as u32,
            scopes: self.state.scopes.len(),
            stack: self.state.stack.len() - taken,
        });
        self.emit(Ins::CallFramed(id as u32));
        // It is paid for: what follows leaves after it.
        self.charged = true;
        self.costs[first].all += 1;
        for cost in &mut self.costs[first..] {
            cost.own = 1;
        }
        let left = self.state.stack.len() - taken;
        self.state.stack.truncate(left);
        let next = self.ip + 1;
        let gives = self.flat.units[unit as usize].gives;
        match gives {
            Some(Kind::Nothing) => self.push(Entry::Const(Kind::Nothing, 0)),
            Some(kind) => {
                self.after(next, Entry::Reg(kind, base as Reg));
                self.emit(Ins::Mov(result, base as Reg));
                self.push(Entry::Reg(kind, result));
            }
            None => {
                self.push(Entry::Real);
                self.start(next);
                // What a function of any type gives here.
                let kind = self.facts.kinds.get(&(next as u32 - 1)).copied();
                if let Some(kind) = kind.filter(|kind| *kind != Kind::Nothing) {
                    self.emit(Ins::Take(kind, result));
                    self.state.stack.pop();
                    self.push(Entry::Reg(kind, result));
                }
            }
        }
        self.door(next);
        Some(())
    }

    /// Put the code of a small leaf here in place of a call. `None` when it
    /// is not one, and then nothing has changed.
    pub(super) fn inline(
        &mut self,
        unit: u32,
        gives: Kind,
        argc: usize,
        closure: Option<&Captured>,
    ) -> Option<()> {
        let Unit {
            start,
            end,
            nested,
            needs,
            ..
        } = self.flat.units[unit as usize];
        let range = start as usize..end as usize;
        if range.is_empty() || range.len() > SMALL || nested >= NESTED {
            return None;
        }
        let from = self.state.stack.len().checked_sub(argc)?;
        let first = closure.map_or(from, |_| from - 1);
        let captured = closure.map_or(0, |closure| closure.kinds.len());
        let result = self.temp(first)?;
        // Its other registers come after the operands.
        let base = self.temp(from + argc)? as usize;
        let params = captured + argc;
        let mut highest = params;
        let mut simple = true;
        for ins in &self.flat.code[range.clone()] {
            simple &= !matches!(
                ins,
                Ins::Again(_)
                    | Ins::Next(..)
                    | Ins::Repeated(..)
                    | Ins::Call(..)
                    | Ins::CallLeaf(..)
                    | Ins::CallCounted(..)
            );
            simple &= !(self.flat.ensures && matches!(ins, Ins::ReturnOn(..)));
            let mut ins = *ins;
            each_reg(&mut ins, &mut |reg| highest = highest.max(*reg as usize));
        }
        if !simple || base + highest + 8 >= WINDOW {
            return None;
        }
        self.spend(range.len())?;
        // An argument that is in a register is read there: a function never
        // writes its parameters.
        let mut args = Vec::with_capacity(params);
        if let Some(closure) = closure {
            args.extend((0..captured).map(|i| closure.first + i as Reg));
        }
        for i in 0..argc {
            let there = (base + captured + i) as Reg;
            args.push(match self.state.stack[from + i] {
                Entry::Reg(_, reg) => reg,
                entry => {
                    self.bring(entry, there)?;
                    there
                }
            });
        }
        let taken = argc + usize::from(closure.is_some());
        self.points.push(Point {
            func: self.func,
            ip: self.ip as u32,
            gives: u8::try_from(taken).ok()?,
            inside: None,
            state: self.state.clone(),
        });
        let call = self.points.len() as u32 - 1;
        self.most = self.most.max(Needs {
            bytes: self.vm.state_bytes(&self.state) + needs.bytes,
            frames: 1 + needs.frames,
            scopes: self.state.scopes.len() + needs.scopes,
            stack: from + needs.stack,
        });
        let map = |reg: Reg| match args.get(reg as usize) {
            Some(arg) => *arg,
            None => (base + reg as usize) as Reg,
        };
        let mut labels: HashMap<u32, u32> = HashMap::new();
        let mut points: HashMap<u32, u32> = HashMap::new();
        for pc in range.clone() {
            if let Some(to) = target(&mut self.flat.code[pc].clone()) {
                let to = *to;
                labels.entry(to).or_insert_with(|| self.label());
            }
        }
        let done = self.label();
        let mut jumps = false;
        // The call is paid for from here on, and the leaf's ops are as there.
        self.charged = true;
        self.pending += 1;
        for pc in range {
            let cost = self.flat.costs[pc];
            if let Some(label) = labels.get(&(pc as u32)) {
                self.place(*label);
            }
            let point = self.flat.at[pc];
            self.point = Some((self.ip, self.point_inside(point, call, &map, &mut points)));
            let mut ins = self.flat.code[pc];
            each_reg(&mut ins, &mut |reg| *reg = map(*reg));
            if let Some(to) = target(&mut ins) {
                *to = labels[to];
            }
            match ins {
                Ins::Return(a, id) | Ins::ReturnOn(a, id) => {
                    self.pending += cost.all;
                    if self.flat.ensures {
                        self.emit(Ins::Note(id));
                    }
                    if gives != Kind::Nothing {
                        // Where it was made, if that was just now.
                        let count = self.out.len();
                        let own = a as usize >= base + params;
                        let placed = self.labels.contains(&Some(count as u32));
                        match self.out.last_mut().and_then(result_of) {
                            Some(to) if own && !placed && *to == a => {
                                *to = result;
                                self.coins.remove(&result);
                            }
                            _ => self.emit(Ins::Mov(result, a)),
                        }
                    }
                    // What is owed is paid before others come there.
                    let owes = jumps && self.counts && self.pending > 0;
                    if pc as u32 + 1 != end || owes {
                        jumps = true;
                        self.emit(Ins::Jump(done));
                    }
                }
                ins => {
                    self.pending += cost.all;
                    self.emit(ins);
                    if let Some(last) = self.costs.last_mut() {
                        last.own = cost.own;
                    }
                }
            }
        }
        self.place(done);
        self.nested = self.nested.max(nested + 1);
        let left = self.state.stack.len() - taken;
        self.state.stack.truncate(left);
        self.point = None;
        self.push(if gives == Kind::Nothing {
            Entry::Const(gives, 0)
        } else {
            Entry::Reg(gives, result)
        });
        Some(())
    }

    /// The point at `at` of a leaf whose code is put here, for the call at the
    /// point `call`.
    pub(super) fn point_inside(
        &mut self,
        at: u32,
        call: u32,
        map: &dyn Fn(Reg) -> Reg,
        known: &mut HashMap<u32, u32>,
    ) -> u32 {
        if let Some(found) = known.get(&at) {
            return *found;
        }
        let point = &self.flat.points[at as usize];
        let (func, ip, gives, outer) = (point.func, point.ip, point.gives, point.inside);
        let mut state = point.state.clone();
        for local in &mut state.locals {
            local.reg = map(local.reg);
        }
        for entry in &mut state.stack {
            let side = |operand: &mut Operand| {
                if let Operand::Reg(reg) = operand {
                    *reg = map(*reg);
                }
            };
            match entry {
                Entry::Reg(_, reg) => *reg = map(*reg),
                Entry::Test(test) => {
                    side(&mut test.a);
                    side(&mut test.b);
                }
                _ => {}
            }
        }
        for turns in &mut state.loops {
            if let Turns::Range(reg, _) | Turns::Repeat(reg) = turns {
                *reg = map(*reg);
            }
        }
        let inside = Some(match outer {
            Some(outer) => self.point_inside(outer, call, map, known),
            None => call,
        });
        self.points.push(Point {
            func,
            ip,
            gives,
            inside,
            state,
        });
        let made = self.points.len() as u32 - 1;
        known.insert(at, made);
        made
    }

    /// Instructions from here on leave at `ip`, with `top` on the operands.
    pub(super) fn after(&mut self, ip: usize, top: Entry) {
        let mut state = self.state.clone();
        state.stack.push(top);
        self.points.push(Point {
            func: self.func,
            ip: ip as u32,
            gives: 0,
            inside: None,
            state,
        });
        self.point = Some((self.ip, self.points.len() as u32 - 1));
    }

    // ------------------------------------------------ ops as they are

    /// How many ops the fast path at `ip` covers. `None` when it has none
    /// that a region can run.
    pub(super) fn covers(&self, ip: usize) -> Option<usize> {
        self.vm.funcs[self.func as usize]
            .fast
            .covers(self.code, ip, self.counts)
    }

    /// Show the ops from `ip` to `end` the plain variables that they read, and
    /// those that they assign: what lies there may be another variable's, which
    /// has gone, with its name.
    pub(super) fn show(&mut self, ip: usize, end: usize) -> Option<()> {
        let mut shown = Vec::new();
        for op in &self.code[ip..end] {
            let (Op::Load { var, .. }
            | Op::ReadPlace { var, .. }
            | Op::Borrow { var, .. }
            | Op::Assign { var, .. }
            | Op::PlaceAssign { var, .. }) = op
            else {
                continue;
            };
            if var.at & Var::GLOBAL != 0 {
                continue;
            }
            let (at, local) = self.local(var)?;
            if let Some(kind) = local.plain {
                if !shown.contains(&at) {
                    shown.push(at);
                    self.flat.shown.push(Shown { at, kind, local });
                    self.emit(Ins::Show(self.flat.shown.len() as u32 - 1));
                }
            }
        }
        Some(())
    }

    /// Put the last `count` operands on the operand stack, in their order.
    pub(super) fn show_top(&mut self, count: usize) -> Option<()> {
        let from = self.state.stack.len().checked_sub(count)?;
        for position in from..self.state.stack.len() {
            let entry = self.state.stack[position];
            match entry {
                Entry::Real => continue,
                Entry::Loan(_) => return None,
                Entry::Copy(at) if !self.behind.contains_key(&at) => return None,
                _ => {}
            }
            let temp = self.temp(self.state.stack.len() + 1)?;
            let (kind, reg) = self.reg(entry, temp)?;
            let above = self.state.stack[position + 1..]
                .iter()
                .filter(|entry| **entry == Entry::Real)
                .count();
            self.emit(Ins::Put(kind, reg, u8::try_from(above).ok()?));
            self.state.stack[position] = Entry::Real;
            // From here on it is there.
            self.point = None;
        }
        Some(())
    }

    /// Run the ops that the fast path at `ip` covers as they are.
    pub(super) fn group(&mut self, ip: usize) -> Option<usize> {
        if self.leaf {
            return None;
        }
        let mut until = ip + self.covers(ip)?;
        // A test and its jump may be run at once, whatever comes before them.
        if let (Op::Binary { .. }, Some(Op::JumpIfFalse { .. })) =
            (self.code.get(until - 1)?, self.code.get(until))
        {
            if !matches!(self.hot[ip], Hot::Read(_)) && !self.facts.targets.contains(&until) {
                until += 1;
            }
        }
        if until > self.range.1 {
            return None;
        }
        let ops: &'a [Op] = &self.code[ip..until];
        if (ip + 1..until).any(|at| self.facts.targets.contains(&at)) {
            return None;
        }
        // How many operands they use, and how many they leave.
        let (mut depth, mut lowest) = (0i64, 0i64);
        for op in ops {
            let (pops, pushes) = effect(op)?;
            depth -= pops as i64;
            lowest = lowest.min(depth);
            depth += pushes as i64;
        }
        let used = usize::try_from(-lowest).ok()?;
        let left = usize::try_from(depth - lowest).ok()?;
        // A plain variable that one of them assigns.
        let mut assigned = None;
        for op in ops {
            match op {
                Op::Assign { var, .. } | Op::PlaceAssign { var, .. } => {
                    let (at, local) = self.local(var)?;
                    if let Some(kind) = local.plain {
                        assigned = Some((at, kind));
                    }
                }
                _ => {}
            }
        }
        // A copy that was put off is made before anything may change.
        let writes = ops.iter().any(|op| {
            matches!(
                op,
                Op::Assign { .. }
                    | Op::PlaceAssign { .. }
                    | Op::Borrow { .. }
                    | Op::Builtin { .. }
                    | Op::Load { take: true, .. }
            )
        });
        let kept = self.state.stack.len().checked_sub(used)?;
        let copies = |entry: &Entry| matches!(entry, Entry::Copy(_));
        if writes && self.state.stack[..kept].iter().any(copies) {
            return None;
        }
        let gone = |op: &Op| matches!(op, Op::Load { take: true, var, .. } if self.local(var).is_some_and(|(_, local)| local.plain.is_some()));
        if self.counts && ops.iter().any(gone) {
            return None;
        }
        if let Some((at, _)) = assigned {
            self.release(at)?;
        }
        self.show(ip, until)?;
        self.show_top(used)?;
        self.settle(self.state.stack.len() - used)?;
        let before = self.state.clone();
        let count = self.state.stack.len() - used;
        self.state.stack.truncate(count);
        // One of them may jump: the last.
        let mut jumps = Vec::new();
        if let Some(Op::JumpIfFalse { target, .. } | Op::JumpIfTrue { target, .. }) = ops.last() {
            let state = self.state.clone();
            let label = self.goto(*target, state);
            jumps.push((*target as u32, label));
        }
        let read = match self.hot[ip] {
            Hot::Read(id) => Some(id),
            _ => None,
        };
        self.flat.groups.push(Group {
            read: read.unwrap_or(0),
            from: ip as u32,
            until: until as u32,
            jumps,
            point: Point {
                func: self.func,
                ip: ip as u32,
                gives: 0,
                inside: None,
                state: before,
            },
        });
        let id = self.flat.groups.len() as u32 - 1;
        self.groups.push(id);
        if let (Some(read), 1) = (read, left) {
            let kind = self.facts.kinds.get(&(until as u32 - 1)).copied();
            let read = self.vm.funcs[self.func as usize].fast.read(read);
            if let Some(kind) = kind.filter(|kind| *kind != Kind::Nothing && read.makes_one()) {
                let temp = self.temp(count)?;
                self.emit(Ins::ReadPlain(kind, temp, id));
                self.push(Entry::Reg(kind, temp));
                self.point = None;
                return Some(until);
            }
        }
        self.emit(match read {
            Some(_) => Ins::Read(id),
            None => Ins::Ops(id),
        });
        for _ in 0..left {
            self.push(Entry::Real);
        }
        // What a read makes is never a loan.
        let owned = matches!(self.hot[ip], Hot::Read(_) | Hot::Unwrap(_));
        let last = until - 1;
        let until = match self.code.get(until) {
            Some(Op::Deref { .. })
                if owned && left == 1 && !self.facts.targets.contains(&until) =>
            {
                self.pending += 1;
                until + 1
            }
            _ => until,
        };
        self.start(until);
        if let Some((at, kind)) = assigned {
            // Until then it is where the ops have it.
            self.state.locals[at as usize].plain = None;
            self.emit(Ins::Get(kind, at, at));
            // They look at its currency only where its type names one, and what
            // is known of it may come from another place.
            let wanted = self.state.locals[at as usize].currency;
            if let (Kind::Money, Some(wanted)) = (kind, wanted) {
                self.emit(Ins::Currency(at, wanted));
            }
            self.state.locals[at as usize].plain = Some(kind);
            self.point = None;
        }
        // A plain value that they made is brought into a register at once.
        let kind = self.facts.kinds.get(&(until as u32 - 1));
        let kind = kind.or(self.facts.kinds.get(&(last as u32))).copied();
        let kind = kind.or(match ops.last() {
            Some(Op::Binary {
                op: BinOp::Eq | BinOp::NotEq | BinOp::Lt | BinOp::LtEq | BinOp::Gt | BinOp::GtEq,
                ..
            }) => Some(Kind::Bool),
            _ => None,
        });
        if let (1, Some(kind)) = (left, kind.filter(|kind| *kind != Kind::Nothing)) {
            let temp = self.temp(count)?;
            self.emit(Ins::Take(kind, temp));
            self.state.stack.pop();
            self.push(Entry::Reg(kind, temp));
        }
        self.point = None;
        Some(until)
    }
}
