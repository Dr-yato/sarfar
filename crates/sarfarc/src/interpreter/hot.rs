//! The fast paths of the interpreter (v0.83).
//!
//! Beside its ops, every function has one [`Hot`] for each op: what the run
//! may do there in one go instead, for the common cases, such as a variable
//! and a literal compared and a jump taken on the result, all in one. A fast
//! path is never needed: it runs only when it is certain to succeed and to
//! leave the program exactly as the ops one by one would, and otherwise
//! changes nothing and the op runs as it always did ([`Vm::step`]). So
//! every error, every record of the audit log, and every stop at a limit
//! comes from the ops, and the fast paths know of none of them:
//!
//! - an overflow, a division by zero, an index out of bounds, a moved value,
//!   or a value of another kind than the usual one is left to the ops;
//! - so is a run of ops that would meet the step limit, or that would let
//!   the memory estimate reach the point where everything is counted
//!   ([`Vm::spare`], with the most that any of the ops would have it be):
//!   until then each op only changes two sums, which the fast path changes
//!   at once, the second by what is there more, or less, when it is done
//!   (v0.84);
//! - the operand stack grows only in the ops, and so do the frames and the
//!   scopes when memory is counted: the room they hold counts too.
//!
//! The ops a fast path covers all stay in the code, so a jump into the
//! middle of them finds the rest, and a stop finds its place.
//!
//! A run that counts nothing, without a step limit, a memory limit, or an
//! audit log, has a list of its own since v0.84 ([`Fast::free`]), with paths
//! that leave out the copies the others count (`super::reads`), and a copy of
//! [`Vm::run_hot`] made without the counting. Its step total shows nowhere
//! and is not kept. Runs that count have those paths too since v0.93, charged
//! for each copy that they leave out ([`Fast::charged`]).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::append::{self, More};
use super::budget::{
    self, extra, least_extra, plain, text_held, BINDING_BYTES, SLOT_BYTES, VALUE_BYTES,
};
use super::flat;
use super::ops::{Loop, Op, PathOp};
use super::reads::{self, FieldAt, Reads};
use super::record::{places, text_size};
use super::slots::{table_room, Scope, Slot, Var};
use super::value::{display_value, weight, Fields, Name, RefStep, Shape, Steps, Value};
use super::{CompiledFn, Frame, Loops, Vm};
use crate::ast::{BinOp, Builtin};
use crate::span::Span;

/// A place in the code, or a variable's (see [`Var::at`]).
type At = u32;

/// The fast path at one op. The numbers in the comments are the ops it
/// covers.
#[derive(Clone, Copy)]
pub(super) enum Hot {
    /// None: the op runs.
    No,
    /// A literal.
    Int(i64),
    Bool(bool),
    /// Read or take a variable.
    Load(At),
    Take(At),
    Bind(Var, bool),
    Assign(At),
    /// `a op b` with both on the stack, with `b` a literal (2) or a
    /// variable (2), with `a` a variable and `b` a literal or variable (3).
    Binary(BinOp),
    BinaryInt(BinOp, i64),
    BinaryVar(BinOp, At),
    VarInt(BinOp, At, i64),
    VarVar(BinOp, At, At),
    /// The same, and assign the result to the variable `to` (+1).
    SetVarInt(BinOp, At, At, i64),
    SetVarVar(BinOp, At, At, At),
    /// The same, and jump to `to` when the result is false (+1).
    Test(BinOp, At),
    TestInt(BinOp, i64, At),
    TestVarInt(BinOp, At, i64, At),
    TestVarVar(BinOp, At, At, At),
    Jump(At),
    /// A jump back, to the start of the loop of that number (v0.89, see
    /// `super::flat`). The other jumps back hold it too.
    Again(At, u32),
    JumpIfFalse(At),
    JumpIfTrue(At),
    /// `&&` and `||` (3): keep the left side and jump, or drop it.
    And(At),
    Or(At),
    Pop,
    Not,
    /// Nothing to do: the value on the stack is no loan.
    Deref,
    Enter,
    Exit,
    /// The start (2) and the end (2) of a turn of a `for` loop.
    Turn,
    NextTurn(At, u32),
    Next(At, u32),
    RepeatNext(At, u32),
    /// Read a part of a variable: by the index on the stack, or by fields,
    /// at a position in [`Links::paths`], that many ops.
    Element(At),
    Part(At, u32),
    /// Whether a part is a variant, and jump when it is not.
    IsVariant(At, u32),
    /// Write the element at the index below the value on the stack.
    SetElement(At),
    /// Text (v0.83): push the one at a position in [`Links::texts`], or add
    /// it to the text on the stack (2), or add the value on the stack to
    /// the text below it (2).
    Str(u32),
    Text(u32),
    Show,
    /// Lend a variable, or what it lends.
    Borrow(At),
    /// The length of a variable (2), and `push`.
    Len(At),
    Push,
    /// Build the struct or variant at a position in [`Links::made`].
    Make(u32),
    /// Call a function of the program, by its position.
    Call(u32),
    /// Call the function value below its arguments.
    CallValue(u32),
    Return,
    /// The paths of a run that counts nothing (v0.84), at a position in one
    /// of the lists of [`Reads`]: see `super::reads`. A literal with its
    /// number of ops.
    Read(u32),
    Walk(u32),
    Literal(u32, u32),
    Lend(u32),
    Write(u32),
    Unwrap(u32),
    Checked,
    /// Read a variable whose text comes back to it before anything else looks at
    /// it (v0.93, see `super::append`): its own, or also the one it lends; the same
    /// with an empty text before it (4); and give it back.
    TakeText(At, bool),
    TakeShown(At, bool),
    PutText(At),
}

/// What the fast paths of a function refer to.
#[derive(Default)]
pub(super) struct Links {
    reads: Reads,
    paths: Vec<Path>,
    made: Vec<Made>,
    texts: Vec<String>,
}

/// The fields that lead to a part of a value, and how many ops read it.
struct Path {
    fields: Vec<FieldAt>,
    /// The variant asked for, its shape, and where to go when it is another.
    variant: Option<(String, Option<Rc<Shape>>, At)>,
    ops: u32,
}

/// A struct or variant literal whose fields are all written, none by
/// `..base`, and that has no invariant to check.
struct Made {
    shape: Rc<Shape>,
    /// The field that each value on the stack is for, unless they were
    /// written in the order they are declared in.
    order: Option<Vec<usize>>,
}

/// The fast paths of a function's code.
#[derive(Default)]
pub(super) struct Fast {
    pub(super) hot: Vec<Hot>,
    /// Those of a run that counts, with the paths that are charged for a copy
    /// they do not make (v0.93). An audited run takes them in a region only: the
    /// peak in its log depends on when the memory is counted, and outside of
    /// regions that is when it always was.
    pub(super) charged: Vec<Hot>,
    /// Those of a run without a step limit, a memory limit, or an audit log
    /// (v0.84), which need not make the copies that those count.
    pub(super) free: Vec<Hot>,
    links: Links,
}

/// The names a program's code refers to.
pub(super) struct Program<'a> {
    pub(super) funcs: &'a HashMap<String, usize>,
    pub(super) shapes: &'a HashMap<String, Rc<Shape>>,
    /// Whether a struct has invariants (v0.74).
    pub(super) checked: &'a dyn Fn(&str) -> bool,
    /// The prelude's `unwrap_or`s, by name (v0.84).
    pub(super) unwraps: &'a HashMap<String, Rc<reads::Unwrap>>,
    /// Where each loop begins that some function runs (v0.89), after an
    /// entry for each function.
    pub(super) heads: &'a RefCell<Heads>,
}

impl Program<'_> {
    /// The number of the loop of the function `func` that begins at `ip`.
    fn head(&self, func: usize, ip: usize) -> u32 {
        let mut heads = self.heads.borrow_mut();
        let Heads { list, loops } = &mut *heads;
        *loops.entry((func, ip)).or_insert_with(|| {
            list.push(flat::Head {
                func: func as u32,
                ip: ip as u32,
            });
            list.len() as u32 - 1
        })
    }
}

/// The heads of a program, and the number of each loop's.
pub(super) struct Heads {
    pub(super) list: Vec<flat::Head>,
    loops: HashMap<(usize, usize), u32>,
}

impl Heads {
    /// Those of `funcs` functions, whose loops are not known yet.
    pub(super) fn new(funcs: usize) -> Heads {
        Heads {
            list: (0..funcs as u32)
                .map(|func| flat::Head { func, ip: 0 })
                .collect(),
            loops: HashMap::new(),
        }
    }
}

impl Fast {
    /// How many ops the path at `ip` covers in a run that `counts`, or in one
    /// that does not, or `None` when it has none that goes on in the same frame
    /// (v0.89).
    pub(super) fn covers(&self, code: &[Op], ip: usize, counts: bool) -> Option<usize> {
        let links = &self.links;
        let paths = if counts { &self.charged } else { &self.free };
        Some(match *paths.get(ip)? {
            Hot::Read(id) => links.reads.reads[id as usize].ops(),
            Hot::Walk(id) => links.reads.walks[id as usize].ops(),
            Hot::Lend(id) => links.reads.places[id as usize].ops,
            Hot::Literal(_, ops) => ops as usize,
            Hot::Part(_, path) | Hot::IsVariant(_, path) => links.paths[path as usize].ops as usize,
            Hot::SetVarInt(..) | Hot::SetVarVar(..) => 4,
            Hot::TestVarInt(..) | Hot::TestVarVar(..) => 4,
            Hot::VarInt(..) | Hot::VarVar(..) | Hot::TestInt(..) => 3,
            Hot::BinaryInt(..) | Hot::BinaryVar(..) | Hot::Test(..) => 2,
            Hot::Text(_) | Hot::Show | Hot::Len(_) => 2,
            Hot::TakeShown(..) => 4,
            Hot::And(_) | Hot::Or(_) | Hot::Turn | Hot::NextTurn(..) | Hot::Next(..) => {
                return None
            }
            Hot::RepeatNext(..) | Hot::Jump(_) | Hot::Again(..) => return None,
            Hot::Call(_) | Hot::CallValue(_) | Hot::Return | Hot::No => return None,
            Hot::Enter | Hot::Exit | Hot::Bind(..) => return None,
            _ => match code.get(ip)? {
                Op::MakeArray(_) | Op::MakeTuple(_) => return None,
                _ => 1,
            },
        })
    }

    /// The read at that position.
    pub(super) fn read(&self, id: u32) -> &reads::Read {
        &self.links.reads.reads[id as usize]
    }

    /// The walk of a `for` loop at that position.
    pub(super) fn walk(&self, id: u32) -> &reads::Walk {
        &self.links.reads.walks[id as usize]
    }
}

/// Find the fast paths of `code`.
pub(super) fn link(
    func: usize,
    code: &[Op],
    kinds: &[(u32, flat::Kind)],
    program: &Program,
) -> Fast {
    let mut links = Links::default();
    let hot: Vec<Hot> = (0..code.len())
        .map(|ip| at(&code[ip..], (func, ip), program, &mut links))
        .collect();
    let mut free = hot.clone();
    let mut charged = hot.clone();
    for found in reads::find(code, program, &mut links.reads) {
        free[found.at] = match found.path {
            reads::Path::Read(id) => Hot::Read(id),
            reads::Path::Walk(id) => Hot::Walk(id),
            reads::Path::Literal(id, ops) => Hot::Literal(id, ops),
            reads::Path::Lend(id) => Hot::Lend(id),
            reads::Path::Write(id) => Hot::Write(id),
            reads::Path::Unwrap(id) => Hot::Unwrap(id),
            reads::Path::Checked => Hot::Checked,
        };
        // A copy of an array that a loop walks is there until it ends, so a run
        // that counts makes it.
        if !matches!(found.path, reads::Path::Walk(_)) {
            charged[found.at] = free[found.at];
        }
    }
    append::find(code, kinds, &mut free, &mut charged);
    Fast {
        hot,
        charged,
        free,
        links,
    }
}

/// The fast path at the first of `ops`, which is at `here` in the program:
/// the one that covers the most.
fn at(ops: &[Op], here: (usize, usize), program: &Program, links: &mut Links) -> Hot {
    let head = |to: usize| program.head(here.0, to);
    let load = |i: usize| match ops.get(i) {
        Some(Op::Load {
            var, take: false, ..
        }) => Some(var.at),
        _ => None,
    };
    let int = |i: usize| match ops.get(i) {
        Some(Op::Int(n)) => Some(*n),
        _ => None,
    };
    let binary = |i: usize| match ops.get(i) {
        Some(Op::Binary { op, .. }) => Some(*op),
        _ => None,
    };
    let assign = |i: usize| match ops.get(i) {
        Some(Op::Assign { var, .. }) => Some(var.at),
        _ => None,
    };
    let test = |i: usize| match ops.get(i) {
        Some(Op::JumpIfFalse { target, .. }) => Some(*target as At),
        _ => None,
    };
    match &ops[0] {
        Op::Load {
            var, take: true, ..
        } => Hot::Take(var.at),
        Op::Load { var, .. } => {
            let a = var.at;
            if let Some(op) = binary(1) {
                return Hot::BinaryVar(op, a);
            }
            if let (Some(n), Some(op)) = (int(1), binary(2)) {
                return match (assign(3), test(3)) {
                    (Some(to), _) => Hot::SetVarInt(op, to, a, n),
                    (_, Some(to)) => Hot::TestVarInt(op, a, n, to),
                    _ => Hot::VarInt(op, a, n),
                };
            }
            if let (Some(b), Some(op)) = (load(1), binary(2)) {
                return match (assign(3), test(3)) {
                    (Some(to), _) => Hot::SetVarVar(op, to, a, b),
                    (_, Some(to)) => Hot::TestVarVar(op, a, b, to),
                    _ => Hot::VarVar(op, a, b),
                };
            }
            if let Some(Op::Builtin {
                which: Builtin::Len,
                argc: 1,
                ..
            }) = ops.get(1)
            {
                return Hot::Len(a);
            }
            let fields: Vec<FieldAt> = ops[1..]
                .iter()
                .map_while(|op| match op {
                    Op::Field { name, .. } => Some(FieldAt::new(name)),
                    _ => None,
                })
                .collect();
            let next = 1 + fields.len();
            let id = links.paths.len() as u32;
            if let (Some(Op::IsVariant { key, .. }), Some(to)) = (ops.get(next), test(next + 1)) {
                links.paths.push(Path {
                    ops: fields.len() as u32 + 3,
                    fields,
                    variant: Some((key.clone(), program.shapes.get(key).cloned(), to)),
                });
                return Hot::IsVariant(a, id);
            }
            if fields.is_empty() {
                return Hot::Load(a);
            }
            links.paths.push(Path {
                ops: next as u32,
                fields,
                variant: None,
            });
            Hot::Part(a, id)
        }
        Op::ReadPlace { var, path, .. } => {
            if matches!(path[..], [PathOp::Index]) {
                return Hot::Element(var.at);
            }
            let fields: Option<Vec<FieldAt>> = path
                .iter()
                .map(|step| match step {
                    PathOp::Field(name) => Some(FieldAt::new(name)),
                    PathOp::Index => None,
                })
                .collect();
            match fields {
                Some(fields) => {
                    links.paths.push(Path {
                        fields,
                        variant: None,
                        ops: 1,
                    });
                    Hot::Part(var.at, links.paths.len() as u32 - 1)
                }
                None => Hot::No,
            }
        }
        Op::PlaceAssign { var, path, .. } if matches!(path[..], [PathOp::Index]) => {
            Hot::SetElement(var.at)
        }
        Op::Int(n) => match (binary(1), test(2)) {
            (Some(op), Some(to)) => Hot::TestInt(op, *n, to),
            (Some(op), None) => Hot::BinaryInt(op, *n),
            _ => Hot::Int(*n),
        },
        Op::Bool(b) => Hot::Bool(*b),
        Op::Bind { var, mutable } => Hot::Bind(*var, *mutable),
        Op::Assign { var, .. } => Hot::Assign(var.at),
        Op::Binary { op, .. } => match test(1) {
            Some(to) => Hot::Test(*op, to),
            None => Hot::Binary(*op),
        },
        Op::Jump(to) if *to <= here.1 => Hot::Again(*to as At, head(*to)),
        Op::Jump(to) => Hot::Jump(*to as At),
        Op::JumpIfFalse { target, .. } => Hot::JumpIfFalse(*target as At),
        Op::JumpIfTrue { target, .. } => Hot::JumpIfTrue(*target as At),
        Op::Dup => match (ops.get(1), ops.get(2)) {
            (Some(Op::JumpIfFalse { target, .. }), Some(Op::Pop)) => Hot::And(*target as At),
            (Some(Op::JumpIfTrue { target, .. }), Some(Op::Pop)) => Hot::Or(*target as At),
            _ => Hot::No,
        },
        Op::Pop => Hot::Pop,
        Op::Not { .. } => Hot::Not,
        Op::Deref { .. } => Hot::Deref,
        Op::Enter => match ops.get(1) {
            Some(Op::BindIter { .. }) => Hot::Turn,
            _ => Hot::Enter,
        },
        Op::Exit => match ops.get(1) {
            Some(Op::ForNext { body }) => Hot::NextTurn(*body as At, head(*body)),
            _ => Hot::Exit,
        },
        Op::ForNext { body } => Hot::Next(*body as At, head(*body)),
        Op::RepeatNext { body, .. } => Hot::RepeatNext(*body as At, head(*body)),
        Op::MakeStruct {
            name,
            fields,
            base: false,
            ..
        } if !(program.checked)(name) => {
            let Some(shape) = program.shapes.get(name) else {
                return Hot::No;
            };
            let order: Option<Vec<usize>> =
                fields.iter().map(|field| shape.position(field)).collect();
            let Some(order) = order else {
                return Hot::No;
            };
            let mut all = order.clone();
            all.sort_unstable();
            if !all.into_iter().eq(0..shape.fields.len()) {
                return Hot::No;
            }
            let in_order = order.iter().copied().eq(0..order.len());
            links.made.push(Made {
                shape: Rc::clone(shape),
                order: (!in_order).then_some(order),
            });
            Hot::Make(links.made.len() as u32 - 1)
        }
        Op::Call { name, .. } => match program.funcs.get(name) {
            Some(&func) => Hot::Call(func as u32),
            None => Hot::No,
        },
        Op::CallValue { argc, .. } => Hot::CallValue(*argc as u32),
        Op::Return { .. } => Hot::Return,
        Op::Str(text) => {
            links.texts.push(text.clone());
            let id = links.texts.len() as u32 - 1;
            match ops.get(1) {
                Some(Op::Concat { .. }) => Hot::Text(id),
                _ => Hot::Str(id),
            }
        }
        Op::Stringify { .. } if matches!(ops.get(1), Some(Op::Concat { .. })) => Hot::Show,
        Op::Borrow { var, path, .. } if path.is_empty() => Hot::Borrow(var.at),
        Op::Builtin {
            which: Builtin::Push,
            ..
        } => Hot::Push,
        _ => Hot::No,
    }
}

/// What entering a function adds to the memory estimate: its parameters,
/// each with the place of its value. Its frame and its scope have their
/// places already.
pub(super) fn entry_bytes(params: &[Var], names: &[Name]) -> u64 {
    let bound: u64 = params
        .iter()
        .map(|var| VALUE_BYTES + BINDING_BYTES + names[var.name as usize].len() as u64)
        .sum();
    bound + table_room(params.len()) as u64 * SLOT_BYTES
}

impl<'a> Vm<'a> {
    /// Whether `steps` more steps meet no limit and `bytes` more bytes call
    /// for no count of the memory: then both sums may grow at once.
    #[inline(always)]
    fn spare<const COUNTS: bool>(&self, steps: u64, bytes: u64) -> bool {
        !COUNTS || self.steps + steps < self.max_steps && !self.budget.due(bytes)
    }

    #[inline(always)]
    fn spend<const COUNTS: bool>(&mut self, steps: u64, bytes: u64) {
        if COUNTS {
            self.steps += steps;
            self.budget.add(bytes);
        }
    }

    /// Take what `value` held out of the memory estimate, and drop it.
    #[inline(always)]
    fn discard<const COUNTS: bool>(&mut self, value: Value) {
        if COUNTS && self.budget.on {
            self.budget.free(least_extra(&value));
        }
    }

    /// Whether another scope, and another frame, finds room, or may make
    /// some because no memory is counted.
    #[inline(always)]
    pub(super) fn scope_room<const COUNTS: bool>(&self) -> bool {
        !COUNTS || !self.budget.on || self.scopes.len() < self.scopes.capacity()
    }

    #[inline(always)]
    fn frame_room<const COUNTS: bool>(&self) -> bool {
        !COUNTS
            || !self.budget.on
            || self.scope_room::<COUNTS>() && self.frames.len() < self.frames.capacity()
    }

    /// Room for `n` more values on the operand stack.
    #[inline(always)]
    fn has_room<const COUNTS: bool>(&self, n: usize) -> bool {
        !COUNTS || self.stack.capacity() - self.stack.len() >= n
    }

    #[inline(always)]
    pub(super) fn at(&self, at: At) -> usize {
        Var { at, name: 0 }.slot(self.base)
    }

    /// The `int` a variable holds itself.
    #[inline(always)]
    fn int_at(&self, at: At) -> Option<i64> {
        match self.slots.get(self.at(at))?.value {
            Some(Value::Int(n)) => Some(n),
            _ => None,
        }
    }

    /// The value a variable stands for: its own, or what it lends. A loan
    /// with a long path costs steps to follow, so the ops do.
    #[inline(always)]
    pub(super) fn value_of_var(&self, at: At) -> Option<&Value> {
        match self.slots.get(self.at(at))?.value.as_ref()? {
            Value::Ref { slot, path, .. } => {
                if !short(path) {
                    return None;
                }
                self.value_at(*slot, path)
            }
            value => Some(value),
        }
    }

    /// `a op b` of the two values on top of the stack.
    #[inline(always)]
    fn compute_top(&self, op: BinOp) -> Option<Value> {
        match &self.stack[..] {
            [.., Value::Int(a), Value::Int(b)] => self.compute(op, *a, *b),
            [.., a, b] => self.compute_other(op, a, b),
            _ => None,
        }
    }

    /// `a op b` of numbers that are not `int`s, or a comparison of texts.
    #[inline(never)]
    pub(super) fn compute_other(&self, op: BinOp, a: &Value, b: &Value) -> Option<Value> {
        if let (Value::Str(a), Value::Str(b)) = (a, b) {
            return Some(Value::Bool(match op {
                BinOp::Eq => a == b,
                BinOp::NotEq => a != b,
                BinOp::Lt => a < b,
                BinOp::LtEq => a <= b,
                BinOp::Gt => a > b,
                BinOp::GtEq => a >= b,
                _ => return None,
            }));
        }
        if !(plain(a) && plain(b)) {
            return None;
        }
        // An error is found again, and reported, by the op.
        self.binary(op, a.clone(), b.clone(), Span::point(1, 1))
            .ok()
    }

    #[inline(always)]
    pub(super) fn compute(&self, op: BinOp, a: i64, b: i64) -> Option<Value> {
        Some(match op {
            BinOp::Add => Value::Int(a.checked_add(b)?),
            BinOp::Sub => Value::Int(a.checked_sub(b)?),
            BinOp::Mul => Value::Int(a.checked_mul(b)?),
            BinOp::Rem => Value::Int(a.checked_rem(b)?),
            BinOp::Div => {
                let quotient = a.checked_div(b)?;
                // The audit log records what a division drops (v0.79).
                if self.audited() && a.checked_rem(b)? != 0 {
                    return None;
                }
                Value::Int(quotient)
            }
            _ => Value::Bool(holds(op, a, b)?),
        })
    }

    /// Run until the program ends or an op that has no fast path here must
    /// run: then its position is where the running frame's `ip` is.
    #[inline(always)]
    pub(super) fn run_hot<const COUNTS: bool>(&mut self) {
        self.run_ops::<COUNTS, false>(0, 0);
    }

    /// Run the ops of the running frame from `from` to `until`, which have
    /// fast paths, for a region (`super::flat`), and answer where it goes on:
    /// at `until`, where the last one jumped, or at an op that must run.
    #[inline(never)]
    pub(super) fn run_part<const COUNTS: bool>(&mut self, from: usize, until: usize) -> usize {
        let depth = self.frames.len() - 1;
        self.frames[depth].ip = from;
        self.run_ops::<COUNTS, true>(from, until);
        self.frames[depth].ip
    }

    /// [`Vm::run_hot`], or with `PART` [`Vm::run_part`].
    fn run_ops<const COUNTS: bool, const PART: bool>(&mut self, from: usize, until: usize) {
        let funcs: &'a [CompiledFn] = self.funcs;
        'frame: loop {
            let depth = self.frames.len() - 1;
            // A region left for an op, or for the call that has just returned.
            if !PART && self.frames[depth].again != 0 && self.come_back::<COUNTS>() {
                continue 'frame;
            }
            let func = &funcs[self.frames[depth].func];
            let hot: &'a [Hot] = match COUNTS {
                false => &func.fast.free,
                true if PART || !self.audited() => &func.fast.charged,
                true => &func.fast.hot,
            };
            let links: &'a Links = &func.fast.links;
            let mut ip = self.frames[depth].ip;
            // Leave at the op at `ip`, for the ops to run.
            macro_rules! leave {
                () => {{
                    self.frames[depth].ip = ip;
                    return;
                }};
            }
            // The value of a fast path's condition, or leave.
            macro_rules! need {
                ($value:expr) => {
                    match $value {
                        Some(value) => value,
                        None => leave!(),
                    }
                };
            }
            macro_rules! check {
                ($condition:expr) => {
                    if !$condition {
                        leave!()
                    }
                };
            }
            // A loop goes on at `ip`, where the head `head` is: in registers,
            // when it is often run (v0.89).
            macro_rules! region {
                ($head:expr) => {
                    if !PART && self.warm($head) {
                        self.frames[depth].ip = ip;
                        if self.run_flat($head) {
                            continue 'frame;
                        }
                    }
                };
            }
            loop {
                #[cfg(debug_assertions)]
                self.verify_estimate();
                if PART && !(from..until).contains(&ip) {
                    leave!();
                }
                let Some(op) = hot.get(ip) else { leave!() };
                match *op {
                    Hot::No => leave!(),
                    Hot::Int(n) => {
                        check!(self.has_room::<COUNTS>(1) && self.spare::<COUNTS>(1, 0));
                        self.stack.push(Value::Int(n));
                        self.spend::<COUNTS>(1, 0);
                        ip += 1;
                    }
                    Hot::Bool(b) => {
                        check!(self.has_room::<COUNTS>(1) && self.spare::<COUNTS>(1, 0));
                        self.stack.push(Value::Bool(b));
                        self.spend::<COUNTS>(1, 0);
                        ip += 1;
                    }
                    Hot::Load(at) => {
                        check!(self.load::<COUNTS>(at));
                        ip += 1;
                    }
                    Hot::Take(at) => {
                        check!(self.has_room::<COUNTS>(1) && self.spare::<COUNTS>(1, 0));
                        let at = self.at(at);
                        let slot = need!(self.slots.get_mut(at));
                        check!(!matches!(slot.value, None | Some(Value::Ref { .. })));
                        let value = need!(slot.value.take());
                        self.stack.push(value);
                        self.spend::<COUNTS>(1, 0);
                        // Its place in the variable no longer counts.
                        if COUNTS {
                            self.budget.free(VALUE_BYTES);
                        }
                        ip += 1;
                    }
                    Hot::Bind(var, mutable) => {
                        let at = self.at(var.at);
                        // The usual variable: the next one, new.
                        check!(at == self.slots.len() && !self.stack.is_empty());
                        let bytes = self.binding_bytes::<COUNTS>(var);
                        check!(self.spare::<COUNTS>(1, bytes));
                        let value = need!(self.stack.pop());
                        self.push_slot(var, value, mutable);
                        self.spend::<COUNTS>(1, bytes);
                        ip += 1;
                    }
                    Hot::PutText(to) if self.put_text(to) => ip += 1,
                    Hot::Assign(to) | Hot::PutText(to) => {
                        check!(self.spare::<COUNTS>(1, 0) && !self.stack.is_empty());
                        check!(self.can_set::<COUNTS>(to));
                        let value = need!(self.stack.pop());
                        self.set::<COUNTS>(to, value);
                        self.spend::<COUNTS>(1, 0);
                        ip += 1;
                    }
                    Hot::Binary(BinOp::Add)
                        if (!COUNTS || PART || !self.audited()) && self.add_top::<COUNTS>() =>
                    {
                        ip += 1;
                    }
                    Hot::Binary(op) => {
                        let value = need!(self.compute_top(op));
                        check!(self.spare::<COUNTS>(1, 0));
                        let right = need!(self.stack.pop());
                        self.discard::<COUNTS>(right);
                        self.replace_top(value);
                        self.spend::<COUNTS>(1, 0);
                        ip += 1;
                    }
                    Hot::BinaryInt(op, b) => {
                        let Some(&Value::Int(a)) = self.stack.last() else {
                            leave!()
                        };
                        let value = need!(self.compute(op, a, b));
                        check!(self.has_room::<COUNTS>(1) && self.spare::<COUNTS>(2, 0));
                        self.replace_top(value);
                        self.spend::<COUNTS>(2, 0);
                        ip += 2;
                    }
                    Hot::BinaryVar(BinOp::Add, b)
                        if matches!(self.stack.last(), Some(Value::Str(_)))
                            && (!COUNTS || PART || !self.audited())
                            && self.has_room::<COUNTS>(1)
                            && self.add_text::<COUNTS>(More::Variable(b), (2, 0)) =>
                    {
                        ip += 2;
                    }
                    Hot::BinaryVar(op, b) => {
                        let (Some(&Value::Int(a)), Some(n)) = (self.stack.last(), self.int_at(b))
                        else {
                            if !COUNTS {
                                let value = need!(self.compute_var(op, b));
                                self.replace_top(value);
                                ip += 2;
                                continue;
                            }
                            check!(self.load_other::<COUNTS>(b));
                            ip += 1;
                            continue;
                        };
                        let b = n;
                        let value = need!(self.compute(op, a, b));
                        check!(self.has_room::<COUNTS>(1) && self.spare::<COUNTS>(2, 0));
                        self.replace_top(value);
                        self.spend::<COUNTS>(2, 0);
                        ip += 2;
                    }
                    Hot::VarInt(op, a, b) => {
                        let Some(a) = self.int_at(a) else {
                            check!(self.load_other::<COUNTS>(a));
                            ip += 1;
                            continue;
                        };
                        let value = need!(self.compute(op, a, b));
                        check!(self.has_room::<COUNTS>(2) && self.spare::<COUNTS>(3, 0));
                        self.stack.push(value);
                        self.spend::<COUNTS>(3, 0);
                        ip += 3;
                    }
                    Hot::VarVar(op, a, b) => {
                        let Some((a, b)) = self.int_at(a).zip(self.int_at(b)) else {
                            if !COUNTS {
                                let value = need!(self.compute_vars(op, a, b));
                                self.stack.push(value);
                                ip += 3;
                                continue;
                            }
                            check!(self.load_other::<COUNTS>(a));
                            ip += 1;
                            continue;
                        };
                        let value = need!(self.compute(op, a, b));
                        check!(self.has_room::<COUNTS>(2) && self.spare::<COUNTS>(3, 0));
                        self.stack.push(value);
                        self.spend::<COUNTS>(3, 0);
                        ip += 3;
                    }
                    Hot::SetVarInt(op, to, a, b) => {
                        let a = need!(self.int_at(a));
                        let value = need!(self.compute(op, a, b));
                        check!(self.has_room::<COUNTS>(2) && self.spare::<COUNTS>(4, 0));
                        check!(self.can_set::<COUNTS>(to));
                        self.set::<COUNTS>(to, value);
                        self.spend::<COUNTS>(4, 0);
                        ip += 4;
                    }
                    Hot::SetVarVar(op, to, a, b) => {
                        let Some((a, b)) = self.int_at(a).zip(self.int_at(b)) else {
                            if !COUNTS {
                                check!(self.can_set::<COUNTS>(to));
                                let value = need!(self.compute_vars(op, a, b));
                                self.set::<COUNTS>(to, value);
                                ip += 4;
                                continue;
                            }
                            check!(self.load_other::<COUNTS>(a));
                            ip += 1;
                            continue;
                        };
                        let value = need!(self.compute(op, a, b));
                        check!(self.has_room::<COUNTS>(2) && self.spare::<COUNTS>(4, 0));
                        check!(self.can_set::<COUNTS>(to));
                        self.set::<COUNTS>(to, value);
                        self.spend::<COUNTS>(4, 0);
                        ip += 4;
                    }
                    Hot::Test(op, to) => {
                        let Some(Value::Bool(holds)) = self.compute_top(op) else {
                            leave!()
                        };
                        check!(self.spare::<COUNTS>(2, 0));
                        for _ in 0..2 {
                            let side = need!(self.stack.pop());
                            self.discard::<COUNTS>(side);
                        }
                        self.spend::<COUNTS>(2, 0);
                        ip = if holds { ip + 2 } else { to as usize };
                    }
                    Hot::TestInt(op, b, to) => {
                        let Some(&Value::Int(a)) = self.stack.last() else {
                            leave!()
                        };
                        let holds = need!(holds(op, a, b));
                        check!(self.has_room::<COUNTS>(1) && self.spare::<COUNTS>(3, 0));
                        self.stack.pop();
                        self.spend::<COUNTS>(3, 0);
                        ip = if holds { ip + 3 } else { to as usize };
                    }
                    Hot::TestVarInt(op, a, b, to) => {
                        let Some(a) = self.int_at(a) else {
                            check!(self.load_other::<COUNTS>(a));
                            ip += 1;
                            continue;
                        };
                        let holds = need!(holds(op, a, b));
                        check!(self.has_room::<COUNTS>(2) && self.spare::<COUNTS>(4, 0));
                        self.spend::<COUNTS>(4, 0);
                        ip = if holds { ip + 4 } else { to as usize };
                    }
                    Hot::TestVarVar(op, a, b, to) => {
                        let Some((a, b)) = self.int_at(a).zip(self.int_at(b)) else {
                            if !COUNTS {
                                let Some(Value::Bool(holds)) = self.compute_vars(op, a, b) else {
                                    leave!()
                                };
                                ip = if holds { ip + 4 } else { to as usize };
                                continue;
                            }
                            check!(self.load_other::<COUNTS>(a));
                            ip += 1;
                            continue;
                        };
                        let holds = need!(holds(op, a, b));
                        check!(self.has_room::<COUNTS>(2) && self.spare::<COUNTS>(4, 0));
                        self.spend::<COUNTS>(4, 0);
                        ip = if holds { ip + 4 } else { to as usize };
                    }
                    Hot::Jump(to) => {
                        check!(self.spare::<COUNTS>(1, 0));
                        self.spend::<COUNTS>(1, 0);
                        ip = to as usize;
                    }
                    Hot::Again(to, head) => {
                        check!(self.spare::<COUNTS>(1, 0));
                        self.spend::<COUNTS>(1, 0);
                        ip = to as usize;
                        region!(head);
                    }
                    Hot::JumpIfFalse(to) | Hot::JumpIfTrue(to) => {
                        let Some(&Value::Bool(b)) = self.stack.last() else {
                            leave!()
                        };
                        check!(self.spare::<COUNTS>(1, 0));
                        self.stack.pop();
                        self.spend::<COUNTS>(1, 0);
                        let jump = b == matches!(*op, Hot::JumpIfTrue(_));
                        ip = if jump { to as usize } else { ip + 1 };
                    }
                    Hot::And(to) | Hot::Or(to) => {
                        let Some(&Value::Bool(b)) = self.stack.last() else {
                            leave!()
                        };
                        check!(self.has_room::<COUNTS>(1) && self.spare::<COUNTS>(3, 0));
                        if b == matches!(*op, Hot::Or(_)) {
                            // Decided: the left side is the value.
                            self.spend::<COUNTS>(2, 0);
                            ip = to as usize;
                        } else {
                            self.stack.pop();
                            self.spend::<COUNTS>(3, 0);
                            ip += 3;
                        }
                    }
                    Hot::Pop => {
                        check!(self.spare::<COUNTS>(1, 0) && !self.stack.is_empty());
                        let value = need!(self.stack.pop());
                        self.discard::<COUNTS>(value);
                        self.spend::<COUNTS>(1, 0);
                        ip += 1;
                    }
                    Hot::Not => {
                        let Some(&Value::Bool(b)) = self.stack.last() else {
                            leave!()
                        };
                        check!(self.spare::<COUNTS>(1, 0));
                        self.replace_top(Value::Bool(!b));
                        self.spend::<COUNTS>(1, 0);
                        ip += 1;
                    }
                    Hot::Deref => {
                        check!(!matches!(self.stack.last(), None | Some(Value::Ref { .. })));
                        check!(self.spare::<COUNTS>(1, 0));
                        self.spend::<COUNTS>(1, 0);
                        ip += 1;
                    }
                    Hot::Enter => {
                        check!(self.scope_room::<COUNTS>() && self.spare::<COUNTS>(1, 0));
                        self.push_scope();
                        self.spend::<COUNTS>(1, 0);
                        ip += 1;
                    }
                    Hot::Exit => {
                        check!(self.spare::<COUNTS>(1, 0));
                        self.pop_scope();
                        self.spend::<COUNTS>(1, 0);
                        ip += 1;
                    }
                    Hot::Turn
                        if COUNTS
                            && !self.audited()
                            && matches!(self.loops.last(), Some(Loop::For { .. })) =>
                    {
                        check!(self.turn_charged());
                        ip += 2;
                    }
                    Hot::Turn => {
                        let mut position = None;
                        let (next, base) = (self.slots.len(), self.base);
                        let (var, value) = match self.loops.last_mut() {
                            Some(Loop::Range { current, var, .. }) => (*var, Value::Int(*current)),
                            Some(Loop::For {
                                items,
                                index,
                                var,
                                index_var,
                                keys,
                                ..
                            }) => {
                                // Each takes the next place.
                                let first = next + usize::from(index_var.is_some());
                                check!(var.slot(base) == first);
                                check!(index_var.is_none_or(|var| var.slot(base) == next));
                                let item = need!(items.get_mut(*index));
                                // No turn after this one looks at it. In an
                                // audited run it stays: the list holds it.
                                let give = |item: &mut Value| match item {
                                    item if COUNTS || plain(item) => item.clone(),
                                    item => std::mem::replace(item, Value::Bool(false)),
                                };
                                if let Some(var) = index_var {
                                    let at = match keys {
                                        Some(keys) => {
                                            let key = need!(keys.get_mut(*index));
                                            give(key)
                                        }
                                        None => Value::Int(*index as i64),
                                    };
                                    position = Some((*var, at));
                                }
                                (*var, give(item))
                            }
                            Some(Loop::ForLoan { keys: None, .. }) if !COUNTS => {
                                let Some(Loop::ForLoan {
                                    slot,
                                    owner,
                                    path,
                                    index,
                                    var,
                                    index_var,
                                    reads,
                                    ..
                                }) = self.loops.last()
                                else {
                                    leave!()
                                };
                                let item =
                                    need!(self.element_of(*slot, owner, path, *index, *reads));
                                if let Some(var) = index_var {
                                    position = Some((*var, Value::Int(*index as i64)));
                                }
                                (*var, item)
                            }
                            _ => leave!(),
                        };
                        check!(self.scope_room::<COUNTS>());
                        // The table has room for both from the first on.
                        let mut steps = 2;
                        let mut bytes = table_room(1) as u64 * SLOT_BYTES;
                        let bound = position
                            .iter()
                            .map(|(var, at)| (*var, at))
                            .chain([(var, &value)]);
                        // Each takes the next place.
                        for (next, (var, value)) in (self.slots.len()..).zip(bound) {
                            check!(self.at(var.at) == next);
                            if COUNTS && self.budget.on {
                                let name = self.name_of(var).len() as u64;
                                bytes += VALUE_BYTES + BINDING_BYTES + name + extra(value);
                            }
                            if COUNTS && self.limited() {
                                steps += weight(value);
                            }
                        }
                        check!(self.spare::<COUNTS>(steps, bytes));
                        self.push_scope();
                        if let Some((var, at)) = position {
                            self.push_slot(var, at, false);
                        }
                        self.push_slot(var, value, false);
                        self.spend::<COUNTS>(steps, bytes);
                        ip += 2;
                    }
                    Hot::NextTurn(body, head) | Hot::Next(body, head) => {
                        let ops = if matches!(*op, Hot::Next(..)) { 1 } else { 2 };
                        check!(self.spare::<COUNTS>(ops, 0));
                        let again = match self.loops.last_mut() {
                            Some(Loop::Range {
                                current,
                                last,
                                step,
                                ..
                            }) => {
                                let again = *current != *last;
                                if again {
                                    // Never past `last`.
                                    *current = need!(current.checked_add(*step));
                                }
                                again
                            }
                            Some(Loop::For { items, index, .. }) => {
                                *index += 1;
                                *index < items.len()
                            }
                            Some(Loop::ForLoan { len, index, .. }) => {
                                *index += 1;
                                *index < *len
                            }
                            _ => leave!(),
                        };
                        if ops == 2 {
                            self.pop_scope();
                        }
                        self.spend::<COUNTS>(ops, 0);
                        if again {
                            ip = body as usize;
                            region!(head);
                        } else {
                            self.pop_loop();
                            ip += ops as usize;
                        }
                    }
                    Hot::RepeatNext(body, head) => {
                        check!(self.spare::<COUNTS>(1, 0));
                        let Some(Loop::Repeat { left }) = self.loops.last_mut() else {
                            leave!()
                        };
                        *left -= 1;
                        if *left == 0 {
                            self.pop_loop();
                            ip += 1;
                            self.spend::<COUNTS>(1, 0);
                        } else {
                            ip = body as usize;
                            self.spend::<COUNTS>(1, 0);
                            region!(head);
                        }
                    }
                    Hot::Element(at) => {
                        let Some(&Value::Int(index)) = self.stack.last() else {
                            leave!()
                        };
                        let Some(Value::Array(items)) = self.value_of_var(at) else {
                            leave!()
                        };
                        let item = need!(usize::try_from(index).ok().and_then(|i| items.get(i)));
                        let item = item.clone();
                        let (steps, bytes) = need!(self.copy_cost::<COUNTS>(&item, 1));
                        self.replace_top(item);
                        self.spend::<COUNTS>(steps, bytes);
                        ip += 1;
                    }
                    Hot::Part(at, path) => {
                        let path = &links.paths[path as usize];
                        let whole = need!(self.value_of_var(at));
                        let part = need!(part_of(whole, &path.fields));
                        check!(self.has_room::<COUNTS>(1));
                        let part = part.clone();
                        let (steps, bytes) = if path.ops == 1 || !COUNTS {
                            need!(self.copy_cost::<COUNTS>(&part, u64::from(path.ops)))
                        } else {
                            // The first op copies the whole value, and the
                            // others keep the part of it.
                            let (steps, _) =
                                need!(self.whole_cost::<COUNTS>(whole, u64::from(path.ops)));
                            (
                                steps,
                                if COUNTS && self.budget.on {
                                    extra(&part)
                                } else {
                                    0
                                },
                            )
                        };
                        self.stack.push(part);
                        self.spend::<COUNTS>(steps, bytes);
                        ip += path.ops as usize;
                    }
                    Hot::IsVariant(at, path) => {
                        let path = &links.paths[path as usize];
                        let (key, known, to) = need!(path.variant.as_ref());
                        let whole = need!(self.value_of_var(at));
                        let Some(Value::Struct { shape, .. }) = part_of(whole, &path.fields) else {
                            leave!()
                        };
                        let is = known.as_ref().is_some_and(|known| Rc::ptr_eq(known, shape))
                            || shape.name == *key;
                        check!(self.has_room::<COUNTS>(1));
                        let (steps, bytes) =
                            need!(self.whole_cost::<COUNTS>(whole, u64::from(path.ops)));
                        check!(self.spare::<COUNTS>(steps, bytes));
                        self.spend::<COUNTS>(steps, 0);
                        ip = if is {
                            ip + path.ops as usize
                        } else {
                            *to as usize
                        };
                    }
                    Hot::SetElement(at) => {
                        let [.., Value::Int(index), _] = self.stack[..] else {
                            leave!()
                        };
                        // An invariant may look at what was written.
                        check!(self.invariants.is_empty() && self.spare::<COUNTS>(1, 0));
                        let at = self.at(at);
                        let slot = need!(self.slots.get(at));
                        let lent = match &slot.value {
                            Some(Value::Array(_)) if slot.mutable => None,
                            Some(Value::Ref { slot, path, .. }) if path.is_empty() => Some(*slot),
                            _ => leave!(),
                        };
                        let owner = lent.unwrap_or(at);
                        let index = need!(usize::try_from(index).ok());
                        let room = match self.slots.get(owner).and_then(|slot| slot.value.as_ref())
                        {
                            Some(Value::Array(items)) => items.len(),
                            _ => leave!(),
                        };
                        check!(index < room);
                        let value = need!(self.stack.pop());
                        self.stack.pop();
                        if let Some(Value::Array(items)) = &mut self.slots[owner].value {
                            let old = std::mem::replace(&mut items[index], value);
                            self.discard::<COUNTS>(old);
                        }
                        self.spend::<COUNTS>(1, 0);
                        ip += 1;
                    }
                    Hot::Str(id) => {
                        let text = &links.texts[id as usize];
                        let steps = 1 + self.text_steps(text);
                        let bytes = budget::text_bytes(text);
                        check!(self.has_room::<COUNTS>(1) && self.spare::<COUNTS>(steps, bytes));
                        self.stack.push(Value::Str(text.clone()));
                        self.spend::<COUNTS>(steps, bytes);
                        ip += 1;
                    }
                    Hot::Text(id) => {
                        let text = &links.texts[id as usize];
                        let steps = 2 + self.text_steps(text);
                        check!(self.has_room::<COUNTS>(1));
                        let spare = self.max_steps - self.steps;
                        let due = COUNTS && self.budget.on;
                        let Some(Value::Str(whole)) = self.stack.last() else {
                            leave!()
                        };
                        check!(steps < spare);
                        let held = text_held(whole);
                        if due {
                            let most = budget::text_bytes(text) + most_grown(whole, text.len());
                            check!(self.spare::<COUNTS>(steps, most));
                        }
                        let Some(Value::Str(whole)) = self.stack.last_mut() else {
                            leave!()
                        };
                        whole.push_str(text);
                        let bytes = text_held(whole).saturating_sub(held);
                        self.spend::<COUNTS>(steps, bytes);
                        ip += 2;
                    }
                    Hot::Show => {
                        let (most, held) = match &self.stack[..] {
                            [.., Value::Str(whole), value] if COUNTS => {
                                // The other kinds are shorter than this.
                                let len = match value {
                                    Value::Str(text) => text.len(),
                                    _ => SHORT_TEXT,
                                };
                                // Under a step limit a longer text costs
                                // more steps than its ops.
                                check!(len < 1024);
                                let most = text_size(len as u64) + most_grown(whole, len);
                                (most, text_held(whole))
                            }
                            _ => (0, 0),
                        };
                        check!(self.spare::<COUNTS>(2, most));
                        let [.., Value::Str(whole), value] = &mut self.stack[..] else {
                            leave!()
                        };
                        match value {
                            Value::Str(text) => whole.push_str(text),
                            Value::Int(n) => push_int(whole, *n),
                            Value::Bool(b) => whole.push_str(if *b { "true" } else { "false" }),
                            Value::Decimal(d) => whole.push_str(&d.to_text()),
                            Value::Money(_) | Value::Date(_) => {
                                whole.push_str(&display_value(value))
                            }
                            _ => leave!(),
                        }
                        let bytes = if COUNTS {
                            text_held(whole).saturating_sub(held)
                        } else {
                            0
                        };
                        let shown = need!(self.stack.pop());
                        self.spend::<COUNTS>(2, bytes);
                        self.discard::<COUNTS>(shown);
                        ip += 2;
                    }
                    Hot::Borrow(var) => {
                        check!(self.has_room::<COUNTS>(1));
                        let at = self.at(var);
                        let lent = match need!(self.slots.get(at)) {
                            Slot {
                                value: Some(Value::Ref { slot, name, path }),
                                ..
                            } => {
                                check!(short(path));
                                Value::Ref {
                                    slot: *slot,
                                    name: Rc::clone(name),
                                    path: path.clone(),
                                }
                            }
                            slot => Value::Ref {
                                slot: at,
                                name: Rc::clone(&self.var_names[slot.name as usize]),
                                path: Steps::default(),
                            },
                        };
                        let bytes = if COUNTS && self.budget.on {
                            extra(&lent)
                        } else {
                            0
                        };
                        check!(self.spare::<COUNTS>(1, bytes));
                        self.stack.push(lent);
                        self.spend::<COUNTS>(1, bytes);
                        ip += 1;
                    }
                    Hot::Len(at) => {
                        let value = need!(self.value_of_var(at));
                        let len = match value {
                            Value::Array(items) => items.len(),
                            Value::Str(text) => text.chars().count(),
                            _ => leave!(),
                        };
                        check!(self.has_room::<COUNTS>(1));
                        let (mut steps, bytes) = need!(self.whole_cost::<COUNTS>(value, 2));
                        if let Value::Str(text) = value {
                            // Counting its characters is work too, under a
                            // step limit (`Vm::text_read_weight`).
                            if COUNTS && self.limited() {
                                steps += text.len() as u64 / 256;
                            }
                        }
                        check!(self.spare::<COUNTS>(steps, bytes));
                        self.stack.push(Value::Int(need!(i64::try_from(len).ok())));
                        // The copy whose length it is is gone again.
                        self.spend::<COUNTS>(steps, 0);
                        ip += 2;
                    }
                    Hot::Push => {
                        let [.., Value::Ref { slot, path, .. }, _] = &self.stack[..] else {
                            leave!()
                        };
                        check!(path.is_empty());
                        let owner = *slot;
                        let Some(Slot {
                            value: Some(Value::Array(items)),
                            ..
                        }) = self.slots.get(owner)
                        else {
                            leave!()
                        };
                        let (len, room) = (items.len(), items.capacity());
                        // The room it may grow by, at the most. A first
                        // block's own bytes are less than the loan held,
                        // which stays in the estimate (`least_extra` of it
                        // is not taken off here, nor by the op).
                        let most = if len < room { 0 } else { room.max(4) as u64 };
                        check!(self.spare::<COUNTS>(1, most * VALUE_BYTES));
                        let value = need!(self.stack.pop());
                        let Some(Value::Array(items)) = &mut self.slots[owner].value else {
                            leave!()
                        };
                        items.push(value);
                        let grown = (items.capacity() - room) as u64;
                        self.replace_top(Value::Int(len as i64 + 1));
                        self.spend::<COUNTS>(1, grown * VALUE_BYTES);
                        ip += 1;
                    }
                    Hot::Make(made) => {
                        let made = &links.made[made as usize];
                        let count = made.shape.fields.len();
                        let bytes = places(count);
                        check!(self.spare::<COUNTS>(1, bytes));
                        let from = need!(self.stack.len().checked_sub(count));
                        check!(count > 0 || self.has_room::<COUNTS>(1));
                        let fields: Vec<Value> = match &made.order {
                            None => self.stack.drain(from..).collect(),
                            Some(order) => {
                                let mut fields = vec![Value::Bool(false); count];
                                for (value, &at) in self.stack.drain(from..).zip(order) {
                                    fields[at] = value;
                                }
                                fields
                            }
                        };
                        self.stack.push(Value::Struct {
                            shape: Rc::clone(&made.shape),
                            fields: Fields(fields),
                        });
                        self.spend::<COUNTS>(1, bytes);
                        ip += 1;
                    }
                    Hot::Read(id) => {
                        let read = &links.reads.reads[id as usize];
                        ip = need!(self.read_in_place::<COUNTS>(read, ip));
                    }
                    Hot::Walk(id) => {
                        ip = need!(self.walk_in_place(&links.reads.walks[id as usize], ip));
                    }
                    Hot::Literal(id, ops) if COUNTS => {
                        check!(self.literal_charged(&links.reads.values[id as usize], ops));
                        ip += ops as usize;
                    }
                    Hot::Literal(id, ops) => {
                        self.stack.push(links.reads.values[id as usize].clone());
                        ip += ops as usize;
                    }
                    Hot::Lend(id) => {
                        let place = &links.reads.places[id as usize];
                        check!(if COUNTS {
                            self.lend_charged(place)
                        } else {
                            self.lend_place::<false>(place)
                        });
                        ip += place.ops;
                    }
                    Hot::Write(id) => {
                        let place = &links.reads.places[id as usize];
                        check!(if COUNTS {
                            self.write_charged(place)
                        } else {
                            self.write_place::<false>(place).is_some()
                        });
                        ip += 1;
                    }
                    Hot::Unwrap(id) => {
                        let unwrap = &links.reads.unwraps[id as usize];
                        check!(if COUNTS {
                            self.unwrap_charged(unwrap)
                        } else {
                            self.unwrap_or(unwrap)
                        });
                        ip += 1;
                    }
                    Hot::TakeText(at, lent) => {
                        let taken = match COUNTS {
                            true => self.take_counted(at),
                            false => self.take_text(at, lent),
                        };
                        check!(taken || self.load::<COUNTS>(at));
                        ip += 1;
                    }
                    Hot::TakeShown(at, lent) => {
                        check!(!COUNTS && self.take_text(at, lent));
                        ip += 4;
                    }
                    Hot::Checked => {
                        let Op::AssertCurrency { code, each, .. } = func.code[ip] else {
                            leave!()
                        };
                        check!(self.spare::<COUNTS>(1, 0) && self.in_currency(code, each));
                        self.spend::<COUNTS>(1, 0);
                        ip += 1;
                    }
                    Hot::Call(callee) => {
                        let Op::Call { argc, span, .. } = func.code[ip] else {
                            leave!()
                        };
                        let target = &funcs[callee as usize];
                        check!(target.simple_params && target.params.len() == argc);
                        check!(depth < self.limit as usize);
                        check!(
                            self.frame_room::<COUNTS>()
                                && self.spare::<COUNTS>(1, target.entry_bytes)
                        );
                        check!(self.stack.len() >= argc);
                        self.frames[depth].ip = ip + 1;
                        let base = self.slots.len();
                        self.enter(callee as usize, base, argc, span);
                        self.spend::<COUNTS>(1, target.entry_bytes);
                        if self.warm(callee) {
                            self.run_flat(callee);
                        }
                        continue 'frame;
                    }
                    Hot::CallValue(argc) => {
                        let Op::CallValue { span, .. } = func.code[ip] else {
                            leave!()
                        };
                        let argc = argc as usize;
                        let from = need!(self.stack.len().checked_sub(argc + 1));
                        let Value::Func(closure) = &self.stack[from] else {
                            leave!()
                        };
                        let target = &funcs[closure.func];
                        let captured = closure.captured.len();
                        check!(target.simple_params && target.params.len() == captured + argc);
                        check!(depth < self.limit as usize);
                        // Each call copies what the closure captured.
                        let (mut steps, mut bytes) = (1, target.entry_bytes);
                        if COUNTS {
                            for value in closure.captured.iter().filter(|value| !plain(value)) {
                                let (more, held) = self.copied(value);
                                steps += more;
                                bytes += held;
                            }
                        }
                        check!(self.frame_room::<COUNTS>() && self.spare::<COUNTS>(steps, bytes));
                        self.frames[depth].ip = ip + 1;
                        let base = self.slots.len();
                        let closure = Rc::clone(closure);
                        let callee = closure.func as u32;
                        for (value, var) in closure.captured.iter().zip(&target.params) {
                            self.slots.push(Slot {
                                value: Some(value.clone()),
                                name: var.name,
                                mutable: false,
                                bound: true,
                            });
                        }
                        self.enter(closure.func, base, argc, span);
                        self.stack.pop();
                        self.spend::<COUNTS>(steps, bytes);
                        // The frame begins below the function value.
                        self.frames[depth + 1].stack_base = self.stack.len();
                        if self.warm(callee) {
                            self.run_flat(callee);
                        }
                        continue 'frame;
                    }
                    Hot::Return => {
                        let Op::Return { span } = func.code[ip] else {
                            leave!()
                        };
                        check!(func.ensures.is_none() && depth > 0 && self.spare::<COUNTS>(1, 0));
                        let frame = &self.frames[depth];
                        let (scopes, stack) = (frame.scope_base, frame.stack_base);
                        check!(self.stack.len() > stack);
                        self.note_return(span);
                        self.leave_frame(depth);
                        self.truncate_scopes(scopes);
                        // The value goes below what the frame left there.
                        if self.stack.len() - 1 > stack {
                            let_go(self.stack.swap_remove(stack));
                            self.stack.truncate(stack + 1);
                        }
                        self.spend::<COUNTS>(1, 0);
                        continue 'frame;
                    }
                }
            }
        }
    }

    /// Push the frame of the function at `func`, whose variables begin at
    /// `base`, where what a closure captured is by now, and move its last
    /// `argc` arguments there from the stack.
    #[inline(always)]
    fn enter(&mut self, func: usize, base: usize, argc: usize, span: Span) {
        let funcs: &'a [CompiledFn] = self.funcs;
        let params = &funcs[func].params;
        self.scopes.push(Scope {
            start: base,
            bound: params.len(),
        });
        let vars = &params[params.len() - argc..];
        let slot = |value: Option<Value>, var: &Var| Slot {
            value,
            name: var.name,
            mutable: false,
            bound: true,
        };
        if let [var] = vars {
            // One argument, as most calls have.
            if let Some(value) = self.stack.pop() {
                self.slots.push(slot(Some(value), var));
            }
        } else {
            // From the last on, as they come off the stack.
            let first = self.slots.len();
            self.slots.extend(vars.iter().map(|var| slot(None, var)));
            for at in (first..first + argc).rev() {
                self.slots[at].value = self.stack.pop();
            }
        }
        let frame = Frame {
            func,
            ip: 0,
            scope_base: self.scopes.len() - 1,
            base,
            stack_base: self.stack.len(),
            loops: Loops::at(self.loops.len()),
            call_span: Some(span),
            kind: None,
            again: 0,
        };
        self.push_frame(frame);
    }

    /// Whether steps or memory are counted for what is copied: then only
    /// the ops, which charge it, copy a value that holds others.
    #[inline(always)]
    pub(super) fn metered(&self) -> bool {
        self.max_steps != u64::MAX || self.budget.on
    }

    /// The steps a literal costs besides its op: those of a copy of its
    /// text, which are counted only under a step limit.
    #[inline(always)]
    pub(super) fn text_steps(&self, text: &str) -> u64 {
        if self.limited() {
            text.len() as u64 / 1024
        } else {
            0
        }
    }

    /// What a copy of `value` costs besides the op that makes it, in steps
    /// and in bytes, without making it.
    pub(super) fn copied(&self, value: &Value) -> (u64, u64) {
        let (mut steps, mut bytes) = (0, 0);
        copy_costs(value, 4, &mut steps, &mut bytes);
        debug_assert_eq!(steps, weight(value), "the steps of a copy");
        debug_assert_eq!(bytes, budget::copy_extra(value), "the bytes of a copy");
        (
            if self.limited() { steps } else { 0 },
            if self.budget.on { bytes } else { 0 },
        )
    }

    /// [`Vm::copy_cost`] of a copy of `value` that need not be made. The
    /// bytes are what the copy holds while it is there.
    #[inline(always)]
    fn whole_cost<const COUNTS: bool>(&self, value: &Value, ops: u64) -> Option<(u64, u64)> {
        let (steps, bytes) = if plain(value) || !COUNTS {
            (ops, 0)
        } else {
            let (steps, bytes) = self.copied(value);
            (ops + steps, bytes)
        };
        self.spare::<COUNTS>(steps, bytes).then_some((steps, bytes))
    }

    /// What `ops` ops cost, in steps and in bytes, that made the copy
    /// `value` and leave it on the operand stack, or `None` when they might
    /// meet a limit.
    #[inline(always)]
    fn copy_cost<const COUNTS: bool>(&self, value: &Value, ops: u64) -> Option<(u64, u64)> {
        let (steps, bytes) = if plain(value) || !COUNTS {
            (ops, 0)
        } else {
            (
                ops + if self.limited() { weight(value) } else { 0 },
                if self.budget.on { extra(value) } else { 0 },
            )
        };
        self.spare::<COUNTS>(steps, bytes).then_some((steps, bytes))
    }

    /// What binding one more variable adds to the memory estimate, the
    /// place of its value included.
    #[inline(always)]
    fn binding_bytes<const COUNTS: bool>(&self, var: Var) -> u64 {
        if !COUNTS || !self.budget.on {
            return 0;
        }
        let bound = self.scopes.last().map_or(0, |scope| scope.bound);
        VALUE_BYTES
            + BINDING_BYTES
            + self.name_of(var).len() as u64
            + (table_room(bound + 1) - table_room(bound)) as u64 * SLOT_BYTES
    }

    /// Bind the next variable of the innermost scope.
    #[inline(always)]
    pub(super) fn push_slot(&mut self, var: Var, value: Value, mutable: bool) {
        self.slots.push(Slot {
            value: Some(value),
            name: var.name,
            mutable,
            bound: true,
        });
        if let Some(scope) = self.scopes.last_mut() {
            scope.bound += 1;
        }
    }

    /// Whether a variable holds its own value and may be assigned.
    #[inline(always)]
    fn can_set<const COUNTS: bool>(&self, at: At) -> bool {
        self.slots.get(self.at(at)).is_some_and(|slot| {
            slot.bound
                && slot.mutable
                && match slot.value {
                    Some(Value::Ref { .. }) => false,
                    Some(_) => true,
                    // Moved out before: its place counts again, in the op.
                    None => !COUNTS || !self.budget.on,
                }
        })
    }

    #[inline(always)]
    fn set<const COUNTS: bool>(&mut self, at: At, value: Value) {
        let at = self.at(at);
        if let Some(old) = self.slots[at].value.replace(value) {
            self.discard::<COUNTS>(old);
        }
    }

    #[inline(always)]
    pub(super) fn replace_top(&mut self, value: Value) {
        if let Some(top) = self.stack.last_mut() {
            *top = value;
        }
    }

    /// Copy a variable's value onto the stack, or do nothing.
    #[inline(always)]
    fn load<const COUNTS: bool>(&mut self, at: At) -> bool {
        let Some(value) = self.value_of_var(at) else {
            return false;
        };
        if !self.has_room::<COUNTS>(1) {
            return false;
        }
        let value = value.clone();
        let Some((steps, bytes)) = self.copy_cost::<COUNTS>(&value, 1) else {
            return false;
        };
        self.stack.push(value);
        self.spend::<COUNTS>(steps, bytes);
        true
    }

    /// [`Vm::load`], where the fast path for an `int` found another value.
    #[inline(never)]
    fn load_other<const COUNTS: bool>(&mut self, at: At) -> bool {
        self.load::<COUNTS>(at)
    }
}

/// Add the steps ([`weight`]) and the bytes ([`budget::copy_extra`]) of a copy of
/// `value`, found at once. Lists are followed `depth` deep, further by those two,
/// which need no room on the host's stack.
fn copy_costs(value: &Value, depth: u32, steps: &mut u64, bytes: &mut u64) {
    match value {
        Value::Str(text) => {
            *steps += text.len() as u64 / 1024;
            *bytes += budget::text_bytes(text);
        }
        Value::Array(items)
        | Value::Struct {
            fields: Fields(items),
            ..
        } if depth > 0 => {
            let count = items.len() as u64;
            *steps += count;
            *bytes += budget::room_bytes(items.len(), items.len()) + count * VALUE_BYTES;
            for item in items {
                if !plain(item) {
                    copy_costs(item, depth - 1, steps, bytes);
                }
            }
        }
        value if plain(value) => {}
        value => {
            *steps += weight(value);
            *bytes += budget::copy_extra(value);
        }
    }
}

/// Longer than the text of any value but a string that [`Hot::Show`] shows:
/// a decimal has at most 39 digits, a sign, and a point, and an amount its
/// code besides.
const SHORT_TEXT: usize = 64;

/// The most that the count of `text` grows by when `more` bytes are added
/// to it: its room doubles, at the most, or is what it needs.
#[inline(always)]
pub(super) fn most_grown(text: &String, more: usize) -> u64 {
    let most = (text.capacity() * 2).max(text.len() + more + 8);
    budget::BLOCK_BYTES + (most - text.capacity()) as u64
}

/// Drop `value`, which is most often a plain one with nothing to drop: then
/// this is a look at its kind.
#[inline(always)]
pub(super) fn let_go(value: Value) {
    if plain(&value) {
        std::mem::forget(value);
    } else {
        drop(value);
    }
}

/// Whether a loan's path costs no steps to follow.
#[inline(always)]
pub(super) fn short(path: &[RefStep]) -> bool {
    path.is_empty() || path.len() < 16 && path.iter().all(|step| matches!(step, RefStep::At(_)))
}

/// Add the text of `n` to `text`, in one piece, as the ops do: the room a
/// text grows to depends on the pieces, and room counts.
pub(super) fn push_int(text: &mut String, n: i64) {
    // Two digits at a time, the last ones first.
    let mut parts = [0u8; 10];
    let mut count = 0;
    let mut left = n.unsigned_abs();
    while left >= 100 {
        parts[count] = (left % 100) as u8;
        count += 1;
        left /= 100;
    }
    let first = if left < 10 { 1 } else { 2 };
    text.reserve(2 * count + first + usize::from(n < 0));
    if n < 0 {
        text.push('-');
    }
    if left < 10 {
        text.push(char::from(b'0' + left as u8));
    } else {
        push_pair(text, left as u8);
    }
    for part in parts[..count].iter().rev() {
        push_pair(text, *part);
    }
}

#[inline(always)]
fn push_pair(text: &mut String, pair: u8) {
    const PAIRS: &str = "00010203040506070809101112131415161718192021222324\
         25262728293031323334353637383940414243444546474849\
         50515253545556575859606162636465666768697071727374\
         75767778798081828384858687888990919293949596979899";
    let at = 2 * usize::from(pair);
    text.push_str(&PAIRS[at..at + 2]);
}

/// The part of `value` that `fields` lead to.
#[inline(always)]
pub(super) fn part_of<'v>(value: &'v Value, fields: &[FieldAt]) -> Option<&'v Value> {
    let mut value = value;
    for field in fields {
        let Value::Struct { shape, fields } = value else {
            return None;
        };
        value = fields.get(field.position(shape)?)?;
    }
    Some(value)
}

/// `a op b` for an `op` that compares.
#[inline(always)]
fn holds(op: BinOp, a: i64, b: i64) -> Option<bool> {
    Some(match op {
        BinOp::Eq => a == b,
        BinOp::NotEq => a != b,
        BinOp::Lt => a < b,
        BinOp::LtEq => a <= b,
        BinOp::Gt => a > b,
        BinOp::GtEq => a >= b,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::push_int;

    #[test]
    fn a_number_is_added_to_a_text_as_its_own_text_is() {
        for n in [
            0,
            7,
            -7,
            10,
            99,
            100,
            901,
            1234,
            -1234,
            -99999,
            i64::MAX,
            i64::MIN,
        ] {
            for start in ["", "abc", "abcdefgh", "abcdefghijklmnopq"] {
                let (mut added, mut whole) = (start.to_string(), start.to_string());
                push_int(&mut added, n);
                whole.push_str(&n.to_string());
                assert_eq!(added, whole);
                assert_eq!(added.capacity(), whole.capacity(), "{start:?} and {n}");
            }
        }
    }
}
