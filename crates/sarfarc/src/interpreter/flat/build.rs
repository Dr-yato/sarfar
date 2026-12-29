//! From ops to instructions.
//!
//! The ops of a region or a leaf are gone through once, block by block, with
//! what the operand stack and the variables would hold ([`State`]). A
//! literal, a variable, or a comparison on the operand stack makes no
//! instruction until something uses it, so `x % 2 == 0` and the jump after
//! it are two. Where blocks meet, what is on the operand stack is in one
//! place for all of them ([`Builder::settle`]); where they do not agree,
//! which code that the checker passed does not do, the later one leaves.

mod amounts;
mod calls;
mod effects;
mod ops;
mod parts;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::mem::{size_of, size_of_val};
use std::rc::Rc;

use super::super::hot::Hot;
use super::super::ops::{Loop, Op, PathOp};
use super::super::reads;
use super::super::slots::Var;
use super::super::value::Value;
use super::super::{CompiledFn, Vm};
use super::{
    kinds_of, Captured, Cost, Crossing, Door, Entry, Flat, Group, Head, Ins, Kind, Local, Needs,
    Operand, Point, Reg, Shown, State, Test, Turns, Unit, NESTED, NONE, NO_HEAD, WINDOW,
};
use crate::ast::{BinOp, Builtin};
use crate::span::Span;
use amounts::wanted_currency;
pub(in crate::interpreter) use effects::effect;
use effects::{each_reg, opposite, plain, result_of, target, turned, useful};

/// The most instructions of a leaf whose code is put in its caller's.
const SMALL: usize = 20;
/// The most ops that are compiled at once.
const LARGEST: usize = 4000;

/// How many leaves may be compiled at once, each for a call in the one before:
/// each takes some of this thread's stack.
const DEEPEST: usize = 64;

/// The unit of a door, until its unit is made.
const NO_UNIT: u32 = u32::MAX;

/// Compile the region whose head is `head`, where the running frame is.
/// `None` when it is not one that can be.
pub(super) fn region(vm: &Vm, flat: &mut Flat, head: Head) -> Option<u32> {
    let func = vm.funcs.get(head.func as usize)?;
    let from = head.ip as usize;
    // A loop, up to its last jump back, or the whole function.
    let until = match from {
        0 => func.code.len(),
        _ => *Facts::of(vm, flat, head.func)?.ends.get(&from)?,
    };
    if until - from > LARGEST {
        return None;
    }
    let frame = vm.frames.last()?;
    if frame.kind.is_some() || frame.func != head.func as usize {
        return None;
    }
    let mut builder = Builder::new(vm, flat, head.func, (from, until), false)?;
    let base = frame.base;
    let mut state = State::default();
    for slot in vm.slots.get(base..)? {
        if !slot.bound {
            return None;
        }
        let at = state.locals.len();
        let plain = slot.value.as_ref().and_then(Kind::of_value);
        state.locals.push(Local {
            name: slot.name,
            mutable: slot.mutable,
            plain: plain.filter(|_| !builder.facts.lent.contains(&(at as u32, slot.name))),
            reg: u8::try_from(at).ok()?,
            currency: builder.facts.currency_of(at as u32, slot.name),
        });
    }
    for scope in &vm.scopes[frame.scope_base..] {
        state
            .scopes
            .push(((scope.start - base) as u32, scope.bound as u32));
    }
    state.stack = vec![Entry::Real; vm.stack.len() - frame.stack_base];
    let loops = &vm.loops[frame.loops.base as usize..];
    state.loops = vec![Turns::Real; loops.len()];
    if let (Some(Op::ForNext { body }), Some(Loop::Range { step: 1, var, .. })) =
        (func.code.get(until - 1), loops.last())
    {
        if *body == from {
            let reg = builder.loop_reg(loops.len() - 1)?;
            *state.loops.last_mut()? = Turns::Range(reg, *var);
        }
    }
    if let (Some(Op::RepeatNext { body, .. }), Some(Loop::Repeat { .. })) =
        (func.code.get(until - 1), loops.last())
    {
        if *body == from {
            *state.loops.last_mut()? = Turns::Repeat(builder.loop_reg(loops.len() - 1)?);
        }
    }
    builder.look(&state)?;
    let closures = builder.closures.clone();
    let first = builder.flat.code.len();
    let doors = builder.flat.doors.len();
    let entry = state.clone();
    let made = builder.build(state);
    // The leaves are all made now, too.
    let Flat {
        code,
        units,
        at,
        points,
        crossings,
        ..
    } = flat;
    for (pc, ins) in code.iter_mut().enumerate().skip(first) {
        let Ins::CallLeaf(base, leaf) = *ins else {
            continue;
        };
        let leaf = &units[leaf as usize];
        if !vm.metered() {
            *ins = Ins::Call(base, leaf.start);
            continue;
        }
        let point = &points[at[pc] as usize];
        let state = &point.state;
        crossings.push(Crossing {
            to: leaf.start,
            base,
            scopes: state.scopes.len(),
            // Without those that go to the call.
            stack: state.stack.len() - point.gives as usize,
            needs: leaf.needs,
        });
        *ins = Ins::CallCounted(crossings.len() as u32 - 1);
    }
    let made = made?;
    // A region that has nothing to run but ops gains nothing.
    if !code[made.start as usize..].iter().any(useful) {
        return None;
    }
    let plain = code[made.start as usize..].iter().all(plain);
    let unit = units.len() as u32;
    for door in &mut flat.doors[doors..] {
        if door.unit == NO_UNIT {
            door.unit = unit;
        }
    }
    let door = flat.doors.len() as u32;
    flat.doors.push(Door {
        unit,
        ip: head.ip,
        start: made.start,
        bytes: vm.state_bytes(&entry),
        state: entry,
    });
    flat.units.push(Unit {
        plain,
        door,
        closures,
        ..made
    });
    Some(unit)
}

/// The leaf of the function at `func` for arguments of these kinds, where one
/// that is not plain has none. One that can have all it needs in registers has
/// no frame. The first `captured` of them are what a closure captured: no call
/// looks at the currency of those, so nothing is known of it.
fn leaf(
    vm: &Vm,
    flat: &mut Flat,
    func: u32,
    kinds: &[Option<Kind>],
    captured: usize,
) -> Option<u32> {
    let key = (func, kinds.to_vec());
    if let Some(found) = flat.leaves.get(&key) {
        return *found;
    }
    if flat.making >= DEEPEST {
        return None;
    }
    let compiled = vm.funcs.get(func as usize)?;
    let facts = Facts::of(vm, flat, func)?;
    let id = flat.units.len() as u32;
    let mut state = State {
        scopes: vec![(0, kinds.len() as u32)],
        ..State::default()
    };
    // One that is lent has a place, where loans find it.
    let lent = |var: &Var| facts.lent.contains(&(var.at, var.name));
    for (reg, (var, kind)) in compiled.params.iter().zip(kinds).enumerate() {
        state.locals.push(Local {
            name: var.name,
            mutable: false,
            plain: kind.filter(|kind| *kind != Kind::Nothing && !lent(var)),
            reg: u8::try_from(reg).ok()?,
            currency: facts
                .currency_of(var.at, var.name)
                .filter(|_| reg >= captured),
        });
    }
    let needs = Needs {
        bytes: vm.state_bytes(&state),
        frames: 0,
        scopes: 1,
        stack: 0,
    };
    let params = state
        .locals
        .iter()
        .map(|local| (local.plain, local.currency))
        .collect();
    // Until it is made, and if it cannot be, it leaves at its first op.
    flat.units.push(Unit {
        start: flat.code.len() as u32,
        gives: compiled.gives,
        needs,
        func,
        params,
        head: NO_HEAD,
        ..Unit::default()
    });
    flat.code.push(Ins::Leave);
    flat.costs.push(Cost::default());
    flat.at.push(flat.points.len() as u32);
    flat.points.push(Point {
        func,
        ip: 0,
        gives: 0,
        inside: None,
        state: state.clone(),
    });
    flat.leaves.insert(key.clone(), Some(id));
    flat.making += 1;
    let simple = compiled.simple_params
        && compiled.params.len() == kinds.len()
        && compiled.ensures.is_none()
        && compiled.code.len() <= LARGEST;
    let all = state.locals.iter().all(|local| local.plain.is_some());
    let mut made = None;
    if simple && all {
        made = one_leaf(vm, flat, func, &state, None);
    }
    if made.is_none() && simple && framed(compiled) {
        flat.units[id as usize].framed = true;
        made = one_leaf(vm, flat, func, &state, Some(id));
    }
    flat.making -= 1;
    let Some(unit) = made else {
        flat.leaves.insert(key, None);
        return None;
    };
    let known = &mut flat.units[id as usize];
    *known = Unit {
        params: std::mem::take(&mut known.params),
        framed: known.framed,
        func,
        ..unit
    };
    Some(id)
}

/// The code of a leaf: one with registers only, or one with a frame, which is
/// the unit `framed`.
fn one_leaf(
    vm: &Vm,
    flat: &mut Flat,
    func: u32,
    state: &State,
    framed: Option<u32>,
) -> Option<Unit> {
    let compiled = &vm.funcs[func as usize];
    let doors = flat.doors.len();
    let mut builder = Builder::new(vm, flat, func, (0, compiled.code.len()), framed.is_none())?;
    builder.framed = framed.is_some();
    builder.gives = compiled.gives;
    let unit = builder.build(state.clone())?;
    match framed {
        Some(id) => {
            for door in &mut flat.doors[doors..] {
                // Those of leaves made for its calls are theirs already.
                if door.unit == NO_UNIT {
                    door.unit = id;
                }
            }
            // One that nothing is gained in is called by the ops.
            let code = &flat.code[unit.start as usize..unit.end as usize];
            code.iter().any(useful).then_some(unit)
        }
        None => {
            let code = &flat.code[unit.start as usize..unit.end as usize];
            let fits = code.iter().all(plain) && unit.gives.is_some();
            fits.then_some(unit)
        }
    }
}

/// Whether a function may be called with a frame from code in registers. The
/// loops of one that calls what it was given are compiled for each function
/// that they are given (`Builder::look`), and those of the prelude for each
/// kind of element.
fn framed(compiled: &CompiledFn) -> bool {
    let prelude = |span: &Span| crate::prelude::in_prelude(span.start.line);
    let mut returns = compiled.code.iter().filter_map(|op| match op {
        Op::Return { span } => Some(span),
        _ => None,
    });
    let generic = returns.next().is_some_and(prelude);
    !compiled.code.iter().enumerate().any(|(ip, op)| match op {
        Op::CallValue { .. } => true,
        Op::For { .. } | Op::ForRange { .. } | Op::Repeat { .. } => generic,
        Op::Jump(to) => generic && *to <= ip,
        _ => false,
    })
}

/// What the ops of a function say of all of it. It is looked for once: a
/// function may have many loops, and each is compiled on its own.
pub(super) struct Facts {
    kinds: HashMap<u32, Kind>,
    /// Variables that are lent somewhere, by position and name.
    lent: HashSet<(u32, u32)>,
    /// Variables whose value is moved out of them somewhere.
    taken: HashSet<(u32, u32)>,
    /// The currency that the type of a variable names, by its place in the
    /// table, where the ops look for it (v0.93).
    currencies: HashMap<(u32, u32), Option<u8>>,
    /// Ops that some jump goes to.
    targets: HashSet<usize>,
    /// The end of each loop, after its last jump back, by where it begins.
    ends: HashMap<usize, usize>,
    /// How many variables there are at once, and how many loops, at the most.
    top: usize,
    max_loops: usize,
}

impl Facts {
    /// The currency of the amounts in a variable, if its type names one.
    fn currency_of(&self, at: u32, name: u32) -> Option<u8> {
        self.currencies.get(&(at, name)).copied().flatten()
    }

    fn of(vm: &Vm, flat: &mut Flat, func: u32) -> Option<Rc<Facts>> {
        if let Some(facts) = flat.facts.get(&func) {
            return Some(Rc::clone(facts));
        }
        let facts = Rc::new(Facts::find(vm.funcs.get(func as usize)?));
        flat.facts.insert(func, Rc::clone(&facts));
        Some(facts)
    }

    fn find(compiled: &CompiledFn) -> Facts {
        let mut lent = HashSet::new();
        let mut taken = HashSet::new();
        let mut targets = HashSet::new();
        let mut ends = HashMap::new();
        let (mut top, mut max_loops) = (compiled.params.len(), 0);
        let mut see = |var: &Var| {
            if var.at & Var::GLOBAL == 0 {
                top = top.max(var.at as usize + 1);
            }
        };
        for (ip, op) in compiled.code.iter().enumerate() {
            if let Op::Jump(to) | Op::ForNext { body: to } | Op::RepeatNext { body: to, .. } = op {
                if *to <= ip {
                    ends.insert(*to, ip + 1);
                }
            }
            if let Op::Load {
                var, take: true, ..
            } = op
            {
                taken.insert((var.at, var.name));
            }
            match op {
                Op::Borrow { var, .. } | Op::Snapshot { var, .. } => {
                    see(var);
                    lent.insert((var.at, var.name));
                }
                Op::Load { var, .. }
                | Op::Bind { var, .. }
                | Op::Assign { var, .. }
                | Op::ReadPlace { var, .. }
                | Op::PlaceAssign { var, .. } => see(var),
                Op::For {
                    var, index, after, ..
                } => {
                    see(var);
                    index.iter().for_each(&mut see);
                    targets.insert(*after);
                    max_loops += 1;
                }
                Op::ForRange { var, after, .. } => {
                    see(var);
                    targets.insert(*after);
                    max_loops += 1;
                }
                Op::Repeat { after, .. } => {
                    targets.insert(*after);
                    max_loops += 1;
                }
                Op::Jump(to)
                | Op::JumpIfFalse { target: to, .. }
                | Op::JumpIfTrue { target: to, .. }
                | Op::ForNext { body: to }
                | Op::RepeatNext { body: to, .. } => {
                    targets.insert(*to);
                }
                _ => {}
            }
        }
        let mut currencies: HashMap<(u32, u32), Option<u8>> = HashMap::new();
        for pair in compiled.code.windows(2) {
            let (var, wanted) = match pair {
                [Op::Load { var, .. }, check] => (var, wanted_currency(check)),
                [check, Op::Bind { var, .. } | Op::Assign { var, .. }] => {
                    (var, wanted_currency(check))
                }
                _ => continue,
            };
            // Two variables with one name and one place may differ.
            if let Some(wanted) = wanted {
                currencies
                    .entry((var.at, var.name))
                    .and_modify(|known| *known = known.filter(|known| *known == wanted))
                    .or_insert(Some(wanted));
            }
        }
        // The state of a loop needs two registers.
        let max_loops = max_loops.min(16);
        Facts {
            kinds: kinds_of(compiled),
            lent,
            taken,
            currencies,
            targets,
            ends,
            top,
            max_loops,
        }
    }
}

/// A place to go on: where, with what, and its number until its position is
/// known.
struct Block {
    state: State,
    label: u32,
}

/// The kind of a loop's variable, its register, and that of the index.
type Bound = (Kind, Reg, Reg);

/// A place to leave, at the end of the code: at which op, with what, and
/// how many steps it gives back.
struct Leaving {
    label: u32,
    ip: usize,
    state: State,
    own: u16,
}

/// A jump on the way to another, at the end of the code: what it puts in a
/// register, the variables that go, and the steps of the ops passed over.
struct Way {
    label: u32,
    clears: Option<Reg>,
    makes: Option<(Reg, i32)>,
    to: u32,
    steps: u16,
    /// What was where before.
    state: State,
}

struct Builder<'b, 'a> {
    vm: &'b Vm<'a>,
    flat: &'b mut Flat,
    code: &'a [Op],
    hot: &'a [Hot],
    facts: Rc<Facts>,
    range: (usize, usize),
    /// Whether it is a leaf without a frame, or one that has one.
    leaf: bool,
    framed: bool,
    /// Whether the run counts steps or memory: then only what it costs is
    /// known here is compiled, and the paths for counted runs are used.
    counts: bool,
    func: u32,
    gives: Option<Kind>,
    closures: Vec<Captured>,
    /// The instructions, the position in `points` of each, those, and what
    /// each costs.
    out: Vec<Ins>,
    at: Vec<u32>,
    costs: Vec<Cost>,
    /// The steps of ops that no instruction has paid for yet, and what the
    /// op being compiled charges when that is not one for each op it covers:
    /// so many wherever it goes on, and so many more when it does not jump.
    /// With [`Builder::charged`] it has charged them itself.
    pending: u16,
    own: Option<(u16, u16)>,
    charged: bool,
    points: Vec<Point>,
    /// What is known of the arrays that variables hold: the kind of their
    /// elements.
    items: HashMap<u8, Kind>,
    /// The kinds of plain values behind variables that are not plain.
    behind: HashMap<u8, Kind>,
    /// The currencies of the amounts in registers, where they are known: in
    /// this block, until another value goes there (v0.93).
    coins: HashMap<Reg, u8>,
    /// What the ops hold of texts besides what is in the state, while the op
    /// being compiled is run.
    text_bytes: u64,
    /// Variables that are assigned in this code, or bound, by position.
    changed: HashSet<u32>,
    state: State,
    blocks: HashMap<usize, Block>,
    todo: BTreeSet<usize>,
    /// The position of each label.
    labels: Vec<Option<u32>>,
    leaves: Vec<Leaving>,
    ways: Vec<Way>,
    /// The groups that this code runs.
    groups: Vec<u32>,
    /// Where it is entered again: the label, the op, and with what.
    doors: Vec<(u32, u32, State)>,
    nested: usize,
    /// The most that the ops need where no instruction has a point: scopes
    /// and operands that come and go within one.
    most: Needs,
    /// The body of a loop after its variables were bound: a label and, for a
    /// loop over an array, what binds them.
    turns: HashMap<usize, (u32, Option<Bound>)>,
    /// The variables of loops over arrays that are not plain, by position and
    /// name.
    turning: HashSet<(Reg, u32)>,
    /// Where the registers for loops, and for operands, begin.
    loop_regs: usize,
    max_loops: usize,
    first_free: usize,
    /// The first op whose variables must not be read later than there.
    eager: usize,
    /// The point of the op being compiled, once one is made.
    point: Option<(usize, u32)>,
    ip: usize,
    /// Whether the block ends here.
    ended: bool,
}

/// What to undo when an op cannot be compiled.
struct Mark {
    out: usize,
    points: usize,
    pending: u16,
    leaves: usize,
    ways: usize,
    groups: usize,
    doors: usize,
    state: State,
}

impl<'b, 'a> Builder<'b, 'a> {
    fn new(
        vm: &'b Vm<'a>,
        flat: &'b mut Flat,
        func: u32,
        range: (usize, usize),
        leaf: bool,
    ) -> Option<Builder<'b, 'a>> {
        let compiled = vm.funcs.get(func as usize)?;
        let code: &'a [Op] = &compiled.code;
        let facts = Facts::of(vm, flat, func)?;
        let (top, max_loops) = (facts.top, facts.max_loops);
        let first_free = top + 2 * max_loops;
        if first_free + 32 > WINDOW {
            return None;
        }
        let changed = code
            .get(range.0..range.1)?
            .iter()
            .filter_map(|op| match op {
                Op::Bind { var, .. } | Op::Assign { var, .. } => Some(var.at),
                _ => None,
            });
        Some(Builder {
            vm,
            flat,
            code,
            hot: if vm.metered() {
                &compiled.fast.charged
            } else {
                &compiled.fast.free
            },
            counts: vm.metered(),
            changed: changed.collect(),
            facts,
            range,
            leaf,
            framed: false,
            func,
            gives: None,
            closures: Vec::new(),
            out: Vec::new(),
            at: Vec::new(),
            costs: Vec::new(),
            pending: 0,
            own: None,
            charged: false,
            points: Vec::new(),
            items: HashMap::new(),
            behind: HashMap::new(),
            coins: HashMap::new(),
            text_bytes: 0,
            state: State::default(),
            blocks: HashMap::new(),
            todo: BTreeSet::new(),
            labels: Vec::new(),
            leaves: Vec::new(),
            ways: Vec::new(),
            groups: Vec::new(),
            doors: Vec::new(),
            nested: 0,
            most: Needs::default(),
            turns: HashMap::new(),
            turning: HashSet::new(),
            loop_regs: top,
            max_loops,
            first_free,
            eager: 0,
            point: None,
            ip: 0,
            ended: false,
        })
    }

    /// The registers of the loop at `depth` of the frame's.
    fn loop_reg(&self, depth: usize) -> Option<Reg> {
        // Loops around the region keep their place in `Vm::loops`.
        (depth < self.max_loops).then_some((self.loop_regs + 2 * depth) as Reg)
    }

    /// Look at what the variables hold now that are not plain.
    fn look(&mut self, state: &State) -> Option<()> {
        for (at, local) in state.locals.iter().enumerate() {
            if local.plain.is_some() {
                continue;
            }
            let at = u8::try_from(at).ok()?;
            match self.vm.value_behind(at as usize) {
                Some(Value::Array(items)) => {
                    if let Some(kind) = items.first().and_then(Kind::of_value) {
                        self.items.insert(at, kind);
                    }
                }
                Some(Value::Func(closure)) => {
                    // Calls go to this one only while the variable holds it:
                    // not one that gets another, here or through a loan, and
                    // not one that lends another's.
                    let own = matches!(
                        self.vm.slots.get(self.vm.base + at as usize),
                        Some(slot) if matches!(slot.value, Some(Value::Func(_)))
                    );
                    if !own
                        || self.changed.contains(&u32::from(at))
                        || self.facts.lent.contains(&(u32::from(at), local.name))
                    {
                        continue;
                    }
                    let kinds: Option<Vec<Kind>> =
                        closure.captured.iter().map(Kind::of_value).collect();
                    let Some(kinds) = kinds else { continue };
                    let first = self.first_free;
                    if first + kinds.len() + 32 > WINDOW {
                        continue;
                    }
                    self.first_free += kinds.len();
                    self.closures.push(Captured {
                        at,
                        func: closure.func as u32,
                        kinds,
                        first: first as Reg,
                    });
                }
                Some(value) => {
                    if let Some(kind) = Kind::of_value(value) {
                        self.behind.insert(at, kind);
                    }
                }
                None => {}
            }
        }
        Some(())
    }

    // ------------------------------------------------ the walk

    fn build(mut self, state: State) -> Option<Unit> {
        self.goto(self.range.0, state);
        while let Some(ip) = self.todo.pop_first() {
            let block = &self.blocks[&ip];
            self.state = block.state.clone();
            let label = block.label;
            self.place(label);
            self.block(ip)?;
        }
        for leaving in std::mem::take(&mut self.leaves) {
            self.place(leaving.label);
            self.state = leaving.state;
            self.start(leaving.ip);
            self.emit(Ins::Leave);
            if let Some(cost) = self.costs.last_mut() {
                cost.own = leaving.own;
            }
        }
        for way in std::mem::take(&mut self.ways) {
            self.place(way.label);
            self.start(self.range.0);
            self.pending = way.steps;
            if let Some(from) = way.clears {
                self.state = way.state;
                self.emit(Ins::Clear(from));
            }
            if let Some((reg, value)) = way.makes {
                self.emit(Ins::Int(reg, value));
            }
            self.emit(Ins::Jump(way.to));
        }
        // Where each label is; a jump to a jump goes on to the end.
        let start = self.flat.code.len() as u32;
        let place = |mut label: u32| -> Option<u32> {
            for _ in 0..8 {
                let at = self.labels[label as usize]?;
                match self.out.get(at as usize) {
                    // Unless it pays for ops on the way.
                    Some(Ins::Jump(next))
                        if *next != label && !(self.counts && self.costs[at as usize].all > 0) =>
                    {
                        label = *next
                    }
                    _ => return Some(start + at),
                }
            }
            Some(start + self.labels[label as usize]?)
        };
        let mut placed = Vec::with_capacity(self.out.len());
        for ins in &self.out {
            let mut ins = *ins;
            if let Some(to) = target(&mut ins) {
                *to = place(*to)?;
            }
            match &mut ins {
                Ins::LeaveFor(door) => *door += self.flat.doors.len() as u32,
                Ins::CallFramed(id) => {
                    self.flat.entering[*id as usize].door += self.flat.doors.len() as u32;
                }
                _ => {}
            }
            placed.push(ins);
        }
        let mut doors = Vec::with_capacity(self.doors.len());
        for (label, ip, state) in std::mem::take(&mut self.doors) {
            doors.push(Door {
                unit: NO_UNIT,
                ip,
                start: start + self.labels[label as usize]?,
                bytes: self.vm.state_bytes(&state),
                state,
            });
        }
        self.flat.doors.append(&mut doors);
        for &group in &self.groups {
            for (_, to) in &mut self.flat.groups[group as usize].jumps {
                *to = place(*to)?;
            }
        }
        let first = self.flat.points.len() as u32;
        self.flat.code.extend(placed);
        self.flat.at.extend(self.at.iter().map(|at| first + at));
        // What is needed at each point, with the frames around it.
        let mut each: Vec<Needs> = Vec::with_capacity(self.points.len());
        let mut needs = self.most;
        for point in &self.points {
            let outer = point.inside.map_or(Needs::default(), |at| {
                let mut outer = each[at as usize];
                outer.stack -= self.points[at as usize].gives as usize;
                outer
            });
            let own = Needs {
                bytes: outer.bytes + self.vm.state_bytes(&point.state),
                frames: outer.frames + usize::from(point.inside.is_some()),
                scopes: outer.scopes + point.state.scopes.len(),
                stack: outer.stack + point.state.stack.len(),
            };
            each.push(own);
            needs = needs.max(own);
        }
        self.flat.costs.append(&mut self.costs);
        for cost in &self.flat.costs[start as usize..] {
            self.flat.longest += u64::from(cost.all);
        }
        for point in &mut self.points {
            point.inside = point.inside.map(|at| first + at);
        }
        self.flat.points.append(&mut self.points);
        Some(Unit {
            start,
            end: self.flat.code.len() as u32,
            nested: self.nested,
            needs,
            gives: self.gives,
            head: NO_HEAD,
            ..Unit::default()
        })
    }

    /// The ops from `ip` on, until none follows the last.
    fn block(&mut self, start: usize) -> Option<()> {
        let mut ip = start;
        self.ended = false;
        self.coins.clear();
        // Where an op that several others end was begun, and what to undo to
        // run them as they are.
        let mut fused: Option<(usize, usize, Mark)> = None;
        let mut lazy: Vec<(usize, Mark)> = Vec::new();
        // Up to here no op is taken with those before it.
        let mut alone = 0;
        loop {
            if ip != start && (self.facts.targets.contains(&ip) || ip >= self.range.1) {
                // The op before is done: a value that does not fit in a register
                // leaves for this one.
                self.start(ip);
                self.settle(self.state.stack.len())?;
                let mut state = self.state.clone();
                if let Some(from) = self.before_exit(ip, &mut state) {
                    self.start(ip);
                    self.emit(Ins::Clear(from));
                }
                self.state = state.clone();
                let label = self.goto(ip, state);
                let follows = self.todo.first() == Some(&ip)
                    && self
                        .blocks
                        .get(&ip)
                        .is_some_and(|block| block.label == label);
                // What is owed is paid before others come here.
                if !follows || self.counts && self.pending > 0 {
                    self.start(ip);
                    self.emit(Ins::Jump(label));
                }
                return Some(());
            }
            if self.out.len() > 4 * LARGEST {
                return None;
            }
            self.spend(1)?;
            self.start(ip);
            if fused.as_ref().is_some_and(|(_, end, _)| ip >= *end) {
                fused = None;
            }
            let covers = self.covers(ip).unwrap_or(0);
            if fused.is_none() && covers > 1 && ip >= alone {
                fused = Some((ip, ip + covers, self.mark()));
            }
            lazy.retain(|(_, mark)| mark.state.stack.len() < self.state.stack.len());
            let mark = self.mark();
            let depth = self.state.stack.len();
            let first = self.out.len();
            if let Some(next) = self.op(ip) {
                self.charge(first, next - ip);
                self.reach(ip, next, &mark.state);
                if self.ended {
                    return Some(());
                }
                if self.state.stack.len() > depth
                    && matches!(
                        self.state.stack.last(),
                        Some(Entry::Copy(_) | Entry::Loan(_))
                    )
                {
                    lazy.push((ip, mark));
                }
                ip = next;
                continue;
            }
            self.undo(mark);
            // The ops as they are: from the first of those that one path
            // covers, or from this one.
            let mut again = false;
            if let Some((from, end, mark)) = fused.take() {
                if from < ip {
                    self.undo(mark);
                    self.eager = self.eager.max(end);
                    // What was put off since is no more.
                    lazy.retain(|(at, _)| *at < from);
                    (alone, again) = (end, true);
                    ip = from;
                    self.start(ip);
                }
            }
            let mark = self.mark();
            if let Some(next) = self.group(ip) {
                self.reach(ip, next, &mark.state);
                if self.ended {
                    return Some(());
                }
                ip = next;
                continue;
            }
            self.undo(mark);
            if again {
                continue;
            }
            // A copy that was put off cannot be used here: make it where it
            // was.
            if let Some((from, mark)) = lazy.pop() {
                self.undo(mark);
                self.eager = self.eager.max(ip + 1);
                alone = alone.min(from);
                ip = from;
                continue;
            }
            // Nothing here knows the op.
            if self.leaf && !self.stops(ip) {
                return None;
            }
            self.start(ip);
            if let Some(next) = self.leave_for(ip) {
                ip = next;
                continue;
            }
            self.start(ip);
            self.emit(Ins::Leave);
            return Some(());
        }
    }

    /// Leave for the op at `ip` alone: what follows is entered again after it,
    /// with its result. `None` when that is not known to be its end.
    fn leave_for(&mut self, ip: usize) -> Option<usize> {
        let op = self.code.get(ip)?;
        if self.leaf || ip + 1 >= self.range.1 {
            return None;
        }
        let (pops, pushes) = match op {
            // Its result is there once it returned.
            Op::Call { argc, .. } => (*argc, 1),
            Op::CallValue { argc, .. } => (argc + 1, 1),
            Op::CallDyn { argc, .. } => (*argc, 1),
            Op::MakeSet(count) => (*count, 1),
            Op::MakeMap(count) => (2 * count, 1),
            Op::MakeClosure { count, .. } => (*count, 1),
            Op::Index { .. } | Op::MakeRange { .. } => (2, 1),
            Op::FuncRef { .. } => (0, 1),
            Op::Untuple { count, .. } => (1, *count),
            Op::Unfields { names, .. } => (1, names.len()),
            Op::Echo { .. } => (1, 0),
            Op::JumpIfFalse { .. } | Op::JumpIfTrue { .. } => return None,
            op => effect(op)?,
        };
        let left = self.state.stack.len().checked_sub(pops)?;
        self.spend(2)?;
        self.firm(left)?;
        self.emit(Ins::LeaveFor(self.doors.len() as u32));
        self.state.stack.truncate(left);
        for _ in 0..pushes {
            let kind = self.facts.kinds.get(&(ip as u32)).copied();
            let temp = self.temp(self.state.stack.len())?;
            self.push(match kind.filter(|kind| *kind != Kind::Nothing) {
                Some(kind) => Entry::Reg(kind, temp),
                None => Entry::Real,
            });
        }
        self.door(ip + 1);
        Some(ip + 1)
    }

    /// The code is entered here, too, at the op at `ip`, with everything as it
    /// is now.
    fn door(&mut self, ip: usize) -> u32 {
        self.coins.clear();
        let label = self.label();
        self.place(label);
        self.doors.push((label, ip as u32, self.state.clone()));
        self.point = None;
        self.doors.len() as u32 - 1
    }

    /// Take what `count` instructions need out of [`Flat::room`]: a point of
    /// each.
    fn spend(&mut self, count: usize) -> Option<()> {
        let State {
            locals,
            scopes,
            stack,
            loops,
            checking,
        } = &self.state;
        let point = size_of::<Point>()
            + size_of_val(&locals[..])
            + size_of_val(&scopes[..])
            + size_of_val(&stack[..])
            + size_of_val(&loops[..])
            + size_of_val(&checking[..]);
        self.flat.room = self.flat.room.checked_sub(count * point)?;
        Some(())
    }

    /// Whether the ops at `ip` lead to an end of the program and not back:
    /// then a leaf may leave there, since it does so once.
    fn stops(&self, ip: usize) -> bool {
        for op in &self.code[ip..] {
            match op {
                Op::Fail { .. }
                | Op::Builtin {
                    which: Builtin::Panic,
                    ..
                } => return true,
                Op::Jump(_)
                | Op::JumpIfFalse { .. }
                | Op::JumpIfTrue { .. }
                | Op::Return { .. }
                | Op::ForNext { .. }
                | Op::RepeatNext { .. } => return false,
                _ => {}
            }
        }
        false
    }

    /// Note what the frame needs at the ops from `ip` up to `next`, which
    /// began with `before`.
    fn reach(&mut self, ip: usize, next: usize, before: &State) {
        let text_bytes = std::mem::take(&mut self.text_bytes);
        if !self.counts {
            return;
        }
        let mut stack = before.stack.len();
        let mut most = stack;
        for op in &self.code[ip..next] {
            let (pops, pushes) = effect(op).unwrap_or((0, 0));
            stack = stack.saturating_sub(pops) + pushes;
            most = most.max(stack);
        }
        // A path may do what `unwrap_or` does without its frame, where that
        // frame would find its place.
        let calls = |hot: &Hot| matches!(hot, Hot::Unwrap(_));
        let (frames, scopes) = match self.hot[ip..next].iter().any(calls) {
            true => (1, reads::UNWRAP_SCOPES),
            false => (0, 0),
        };
        for state in [before, &self.state] {
            self.most = self.most.max(Needs {
                bytes: self.vm.state_bytes(state) + text_bytes,
                frames,
                scopes: state.scopes.len() + scopes,
                stack: most.max(state.stack.len()),
            });
        }
    }

    fn mark(&self) -> Mark {
        Mark {
            out: self.out.len(),
            points: self.points.len(),
            pending: self.pending,
            leaves: self.leaves.len(),
            ways: self.ways.len(),
            groups: self.groups.len(),
            doors: self.doors.len(),
            state: self.state.clone(),
        }
    }

    fn undo(&mut self, mark: Mark) {
        self.out.truncate(mark.out);
        self.at.truncate(mark.out);
        self.costs.truncate(mark.out);
        self.pending = mark.pending;
        self.own = None;
        self.charged = false;
        self.points.truncate(mark.points);
        self.leaves.truncate(mark.leaves);
        self.ways.truncate(mark.ways);
        // They may jump to one of those labels, which has no place now.
        self.groups.truncate(mark.groups);
        self.doors.truncate(mark.doors);
        self.state = mark.state;
        self.point = None;
        self.coins.clear();
        self.text_bytes = 0;
    }

    // ------------------------------------------------ places

    fn label(&mut self) -> u32 {
        self.labels.push(None);
        self.labels.len() as u32 - 1
    }

    fn place(&mut self, label: u32) {
        // No jump to the next instruction, but for one that another may skip.
        let count = self.out.len();
        let skipped = |ins: &Ins| matches!(ins, Ins::Walk(..) | Ins::Over(_));
        let jumps = match &self.out[..] {
            [Ins::Jump(to)] => *to == label,
            [.., before, Ins::Jump(to)] => *to == label && !skipped(before),
            _ => false,
        };
        let pays = self.counts && self.costs.last().is_some_and(|cost| cost.all > 0);
        if jumps && !pays && !self.labels.contains(&Some(count as u32)) {
            self.out.pop();
            self.at.pop();
            self.costs.pop();
        }
        self.labels[label as usize] = Some(self.out.len() as u32);
    }

    /// The label of the op at `ip`, reached with `state`, whose operands are
    /// settled.
    fn goto(&mut self, ip: usize, mut state: State) -> u32 {
        if matches!(self.code.get(ip), Some(Op::Exit)) {
            let before = state.clone();
            if let Some(from) = self.before_exit(ip, &mut state) {
                let to = self.goto(ip, state);
                let label = self.label();
                self.ways.push(Way {
                    label,
                    clears: Some(from),
                    makes: None,
                    to,
                    steps: 0,
                    state: before,
                });
                return label;
            }
        }
        let inside = (self.range.0..self.range.1).contains(&ip);
        if inside {
            match self.blocks.get(&ip) {
                Some(block) if block.state == state => return block.label,
                Some(_) => {}
                None => {
                    let label = self.label();
                    self.blocks.insert(ip, Block { state, label });
                    self.todo.insert(ip);
                    return label;
                }
            }
        }
        self.leave_at(ip, state)
    }

    /// A label where the ops go on at `ip`.
    fn leave_at(&mut self, ip: usize, state: State) -> u32 {
        let label = self.label();
        self.leaves.push(Leaving {
            label,
            ip,
            state,
            own: 0,
        });
        label
    }

    // ------------------------------------------------ instructions

    /// The op at `ip` begins: an instruction that leaves goes on there.
    fn start(&mut self, ip: usize) {
        self.ip = ip;
        self.point = None;
    }

    fn emit(&mut self, ins: Ins) {
        match ins {
            // Its registers may be any above the operands.
            Ins::CallLeaf(..) => self.coins.clear(),
            Ins::Turn(_, to, _) | Ins::Step(_, to, ..) => {
                self.coins.remove(&to);
            }
            mut ins => {
                if let Some(to) = result_of(&mut ins) {
                    self.coins.remove(to);
                }
            }
        }
        let point = match self.point {
            Some((ip, point)) if ip == self.ip => point,
            _ => {
                self.points.push(Point {
                    func: self.func,
                    ip: self.ip as u32,
                    gives: 0,
                    inside: None,
                    state: self.state.clone(),
                });
                let point = self.points.len() as u32 - 1;
                self.point = Some((self.ip, point));
                point
            }
        };
        self.out.push(ins);
        self.at.push(point);
        self.costs.push(Cost {
            all: std::mem::take(&mut self.pending),
            own: 0,
        });
    }

    /// The op just compiled covers `ops` ops, and its instructions begin at
    /// `first`: the first of them pays, and one that leaves gives it back.
    fn charge(&mut self, first: usize, ops: usize) {
        let (own, more) = self.own.take().unwrap_or((ops as u16, 0));
        if std::mem::take(&mut self.charged) {
            return;
        }
        match self.costs.get_mut(first..) {
            Some([]) | None => self.pending += own,
            Some(costs) => {
                costs[0].all += own;
                for cost in costs {
                    cost.own = own;
                }
            }
        }
        self.pending += more;
    }

    /// Make the point of this op before its operands are taken.
    fn hold(&mut self) {
        if self.point.is_none() {
            self.points.push(Point {
                func: self.func,
                ip: self.ip as u32,
                gives: 0,
                inside: None,
                state: self.state.clone(),
            });
            self.point = Some((self.ip, self.points.len() as u32 - 1));
        }
    }

    /// The register of the operand at `position`.
    fn temp(&self, position: usize) -> Option<Reg> {
        let reg = self.first_free + position;
        // Some below the end, for the operands of a test.
        (reg + 4 < WINDOW).then_some(reg as Reg)
    }

    fn constant(&mut self, reg: Reg, kind: Kind, cell: i64) {
        match i32::try_from(cell) {
            Ok(small) if kind != Kind::Float => self.emit(Ins::Int(reg, small)),
            _ => {
                self.flat.wide.push(cell);
                self.emit(Ins::Wide(reg, self.flat.wide.len() as u32 - 1));
            }
        }
    }

    /// Bring the plain value `entry` into `reg`.
    fn bring(&mut self, entry: Entry, reg: Reg) -> Option<Kind> {
        Some(match entry {
            Entry::Const(kind, cell) => {
                self.constant(reg, kind, cell);
                kind
            }
            Entry::Reg(kind, from) => {
                if from != reg {
                    self.emit(Ins::Mov(reg, from));
                }
                kind
            }
            Entry::Test(test) => {
                self.compute_test(test, reg)?;
                Kind::Bool
            }
            Entry::Copy(at) => {
                let kind = *self.behind.get(&at)?;
                self.emit(Ins::Get(kind, reg, at));
                kind
            }
            Entry::Real | Entry::Loan(_) => return None,
        })
    }

    /// The register that `entry` is in, or `temp` once it is brought there.
    fn reg(&mut self, entry: Entry, temp: Reg) -> Option<(Kind, Reg)> {
        match entry {
            Entry::Reg(kind, reg) => Some((kind, reg)),
            entry => Some((self.bring(entry, temp)?, temp)),
        }
    }

    fn operand(&mut self, operand: Operand, temp: Reg, kind: Kind) -> Reg {
        match operand {
            Operand::Reg(reg) => reg,
            Operand::Const(cell) => {
                self.constant(temp, kind, cell);
                temp
            }
        }
    }

    fn compute_test(&mut self, test: Test, to: Reg) -> Option<()> {
        let whole = !matches!(test.kind, Kind::Float | Kind::Decimal);
        if let (true, Operand::Reg(a), Operand::Const(cell)) = (whole, test.a, test.b) {
            if let Ok(n) = i32::try_from(cell) {
                self.emit(Ins::TestInt(test.op, to, a, n));
                return Some(());
            }
        }
        // Two registers after the last operand are free.
        let spare = self.temp(self.state.stack.len() + 2)?;
        let a = self.operand(test.a, spare, test.kind);
        let b = self.operand(test.b, spare + 1, test.kind);
        self.emit(match (test.kind, test.op) {
            (Kind::Float, op) => Ins::Float(op, to, a, b),
            (Kind::Decimal, op) => Ins::DecTest(op, to, a, b),
            (_, BinOp::Eq) => Ins::Eq(to, a, b),
            (_, BinOp::NotEq) => Ins::Ne(to, a, b),
            (_, BinOp::Lt) => Ins::Lt(to, a, b),
            (_, BinOp::LtEq) => Ins::Le(to, a, b),
            (_, BinOp::Gt) => Ins::Lt(to, b, a),
            _ => Ins::Le(to, b, a),
        });
        Some(())
    }

    /// Put the first `count` operands where every way to the next op has
    /// them: a plain value in the register of its place.
    fn settle(&mut self, count: usize) -> Option<()> {
        for position in 0..count {
            let entry = self.state.stack[position];
            let temp = self.temp(position)?;
            match entry {
                Entry::Real | Entry::Loan(_) => {}
                Entry::Copy(at) if !self.behind.contains_key(&at) => {}
                Entry::Reg(_, reg) if reg == temp => {}
                entry => {
                    let kind = self.bring(entry, temp)?;
                    self.state.stack[position] = Entry::Reg(kind, temp);
                    // The point of this op has the old places, which still
                    // hold the values.
                }
            }
        }
        Some(())
    }

    /// Before code that may change any variable runs: none of the first `count`
    /// operands is a copy that is not made yet, or reads a variable's register.
    /// `None` when one of them would be, and has to be made where it was.
    fn firm(&mut self, count: usize) -> Option<()> {
        self.settle(count)?;
        self.point = None;
        let copy = |entry: &Entry| matches!(entry, Entry::Copy(_));
        (!self.state.stack[..count].iter().any(copy)).then_some(())
    }

    /// Before the variable `at` changes: whatever still reads its register.
    fn release(&mut self, at: u8) -> Option<()> {
        for position in 0..self.state.stack.len() {
            let reads = |operand: Operand| operand == Operand::Reg(at);
            let entry = self.state.stack[position];
            let uses = match entry {
                Entry::Reg(_, reg) => reg == at,
                Entry::Test(test) => reads(test.a) || reads(test.b),
                Entry::Copy(var) => {
                    if var == at {
                        return None;
                    }
                    false
                }
                _ => false,
            };
            if uses {
                let temp = self.temp(position)?;
                let kind = self.bring(entry, temp)?;
                self.state.stack[position] = Entry::Reg(kind, temp);
            }
        }
        Some(())
    }

    /// Whether a copy of the variable `at` was put off.
    fn pending(&self, at: u8) -> bool {
        self.state.stack.contains(&Entry::Copy(at))
    }

    fn push(&mut self, entry: Entry) {
        self.state.stack.push(entry);
    }

    fn local(&self, var: &Var) -> Option<(u8, Local)> {
        let local = self.state.locals.get(var.at as usize)?;
        Some((u8::try_from(var.at).ok()?, *local))
    }

    /// Take the last `N` operands as plain values: of the kind `like` where
    /// one is on the operand stack, or behind a variable of a kind not known.
    fn take<const N: usize>(&mut self, like: Option<Kind>) -> Option<[Entry; N]> {
        let from = self.state.stack.len().checked_sub(N)?;
        // The last one is on top of the operand stack.
        for position in (from..from + N).rev() {
            let entry = self.state.stack[position];
            let temp = self.temp(position)?;
            let kind = match entry {
                Entry::Real => {
                    let kind = like?;
                    self.emit(Ins::Take(kind, temp));
                    kind
                }
                Entry::Copy(at) => {
                    let kind = self.behind.get(&at).copied().or(like)?;
                    self.emit(Ins::Get(kind, temp, at));
                    kind
                }
                Entry::Loan(_) => return None,
                _ => continue,
            };
            // What follows leaves with the value in the register.
            self.state.stack[position] = Entry::Reg(kind, temp);
            self.point = None;
        }
        self.hold();
        let mut taken = [Entry::Real; N];
        taken.copy_from_slice(&self.state.stack[from..]);
        self.state.stack.truncate(from);
        Some(taken)
    }

    /// The last operand as a plain value ([`Builder::take`]).
    fn plain(&mut self, like: Option<Kind>) -> Option<Entry> {
        self.take::<1>(like).map(|[entry]| entry)
    }

    fn kind(entry: Entry) -> Option<Kind> {
        match entry {
            Entry::Const(kind, _) | Entry::Reg(kind, _) => Some(kind),
            Entry::Test(_) => Some(Kind::Bool),
            _ => None,
        }
    }

    /// The kind of an operand that is known now.
    fn known(&self, from_top: usize) -> Option<Kind> {
        let position = self.state.stack.len().checked_sub(from_top + 1)?;
        match self.state.stack[position] {
            Entry::Copy(at) => self.behind.get(&at).copied(),
            entry => Builder::kind(entry),
        }
    }

    /// An `Exit` that several ways lead to, as after the patterns and the guard
    /// of an arm: it drops the variables of its scope, and one way has bound
    /// more of them than another. They go before it, so that all ways meet it
    /// alike. The answer is the first of them, when one is not in a register.
    fn before_exit(&self, ip: usize, state: &mut State) -> Option<Reg> {
        let Some(Op::Exit) = self.code.get(ip) else {
            return None;
        };
        let scope = state.scopes.last_mut()?;
        let start = scope.0;
        let read = |entry: &Entry| matches!(entry, Entry::Copy(at) | Entry::Loan(at) if u32::from(*at) >= start);
        if scope.1 == 0 || state.stack.iter().any(read) {
            return None;
        }
        scope.1 = 0;
        let from = self.held_from(&state.locals, start as usize);
        state.locals.truncate(start as usize);
        from
    }

    /// The first of the variables from `start` on that is not in a register and
    /// must be dropped when they go. The variable of a loop over an array stays
    /// where it is until the next turn, which may use its loan again
    /// ([`Ins::TurnOther`]), or something else, takes its place.
    fn held_from(&self, locals: &[Local], start: usize) -> Option<Reg> {
        let held = |(at, local): &(usize, &Local)| {
            local.plain.is_none() && !self.turning.contains(&(*at as Reg, local.name))
        };
        let (at, _) = locals.iter().enumerate().skip(start).find(held)?;
        Some(at as Reg)
    }

    /// Jump to the op at `ip` when `entry` is `when`, with the operands that
    /// are left. `keep`: with that value on top of them besides. `steps`: of
    /// ops passed over on the way.
    fn branch(
        &mut self,
        entry: Entry,
        when: bool,
        (ip, keep, steps): (usize, Option<bool>, u16),
    ) -> Option<()> {
        let label = self.way(ip, keep, steps)?;
        self.jump_if(entry, when, label)
    }

    /// The label for a jump to the op at `ip` ([`Builder::branch`]).
    fn way(&mut self, ip: usize, keep: Option<bool>, steps: u16) -> Option<u32> {
        self.settle(self.state.stack.len())?;
        let mut state = self.state.clone();
        let mut makes = None;
        if let Some(value) = keep {
            let temp = self.temp(state.stack.len())?;
            state.stack.push(Entry::Reg(Kind::Bool, temp));
            makes = Some((temp, i32::from(value)));
        }
        let to = self.goto(ip, state);
        Some(if makes.is_some() || steps > 0 && self.counts {
            let label = self.label();
            self.ways.push(Way {
                state: self.state.clone(),
                clears: None,
                label,
                makes,
                to,
                steps,
            });
            label
        } else {
            to
        })
    }

    fn jump_if(&mut self, entry: Entry, when: bool, label: u32) -> Option<()> {
        let test = match entry {
            Entry::Const(Kind::Bool, cell) => {
                if (cell != 0) == when {
                    self.emit(Ins::Jump(label));
                }
                return Some(());
            }
            Entry::Reg(Kind::Bool, reg) => {
                self.emit(if when {
                    Ins::If(reg, label)
                } else {
                    Ins::IfNot(reg, label)
                });
                return Some(());
            }
            Entry::Test(test) => test,
            _ => return None,
        };
        let spare = self.temp(self.state.stack.len() + 2)?;
        if test.kind == Kind::Float {
            self.compute_test(test, spare)?;
            return self.jump_if(Entry::Reg(Kind::Bool, spare), when, label);
        }
        let mut op = if when { test.op } else { opposite(test.op) };
        if test.kind == Kind::Decimal {
            let a = self.operand(test.a, spare, Kind::Decimal);
            let b = self.operand(test.b, spare + 1, Kind::Decimal);
            self.emit(Ins::IfDec(op, a, b, label));
            return Some(());
        }
        let (mut a, mut b) = (test.a, test.b);
        if matches!(a, Operand::Const(_)) {
            std::mem::swap(&mut a, &mut b);
            op = turned(op);
        }
        let a = self.operand(a, spare, Kind::Int);
        if let Operand::Const(cell) = b {
            if let Ok(n) = i16::try_from(cell) {
                self.emit(match op {
                    BinOp::Eq => Ins::IfEqInt(a, n, label),
                    BinOp::NotEq => Ins::IfNeInt(a, n, label),
                    BinOp::Lt => Ins::IfLtInt(a, n, label),
                    BinOp::LtEq => Ins::IfLeInt(a, n, label),
                    BinOp::Gt => Ins::IfGtInt(a, n, label),
                    _ => Ins::IfGeInt(a, n, label),
                });
                return Some(());
            }
        }
        let b = self.operand(b, spare + 1, Kind::Int);
        self.emit(match op {
            BinOp::Eq => Ins::IfEq(a, b, label),
            BinOp::NotEq => Ins::IfNe(a, b, label),
            BinOp::Lt => Ins::IfLt(a, b, label),
            BinOp::LtEq => Ins::IfLe(a, b, label),
            BinOp::Gt => Ins::IfLt(b, a, label),
            _ => Ins::IfLe(b, a, label),
        });
        Some(())
    }

    /// Where a jump to `ip` ends with the `bool` `value` on top of the
    /// operands: past the tests of a value that is known. `None` for the
    /// value when it was used up there. And how many ops that is.
    fn thread(&self, mut ip: usize, mut value: bool) -> (usize, Option<bool>, u16) {
        let mut steps = 0;
        for _ in 0..16 {
            match (self.code.get(ip), self.code.get(ip + 1)) {
                (Some(Op::Not { .. }), _) => {
                    value = !value;
                    ip += 1;
                    steps += 1;
                    continue;
                }
                (Some(Op::JumpIfFalse { target, .. }), _) => {
                    return (if value { ip + 1 } else { *target }, None, steps + 1);
                }
                (Some(Op::JumpIfTrue { target, .. }), _) => {
                    return (if value { *target } else { ip + 1 }, None, steps + 1);
                }
                (Some(Op::Dup), Some(Op::JumpIfFalse { target, .. })) if !value => ip = *target,
                (Some(Op::Dup), Some(Op::JumpIfTrue { target, .. })) if value => ip = *target,
                (Some(Op::Dup), Some(Op::JumpIfFalse { .. } | Op::JumpIfTrue { .. }))
                    if matches!(self.code.get(ip + 2), Some(Op::Pop)) =>
                {
                    return (ip + 3, None, steps + 3);
                }
                _ => break,
            }
            steps += 2;
        }
        (ip, Some(value), steps)
    }
}
