//! Reading values where they are (v0.84).
//!
//! The ops copy a variable onto the stack before anything reads it: `len(xs)`,
//! `contains(name, "x")`, `order.lines[i].price`, and `for line in &lines`
//! each copy more than they look at. What such a copy costs is counted under
//! a step limit, a memory limit, and in an audit log, so runs with one of
//! them go on making it. A run without any (`Vm::metered` is false) uses a
//! second list of fast paths ([`super::hot::Fast::free`]), which this module
//! finds and runs:
//!
//! - a built-in, a comparison, or an operator reads its arguments where they
//!   are, when each is a literal, a variable, or a place inside one
//!   ([`Read`]);
//! - a `for` loop walks an array where it is ([`Walk`]), and its variable
//!   lends the element unless a copy of it is as cheap;
//! - a place with fields and indexes is read, lent, and written in one step
//!   ([`Place`]).
//!
//! As in [`super::hot`], a path that is not certain to succeed changes
//! nothing and leaves the work to the ops, which report every error.
//!
//! That no one can tell a loan from a copy here rests on the checker, as
//! for every loan of the program: while `for x in &xs` walks `xs`, nothing may
//! write, move, or mutably lend it (`SFR-E0035`). The body of
//! `for x in clone(xs)` may do all three, though the ops are the same: a loop
//! whose body names `xs` in an op that writes, takes, or, when the loop has
//! no loan of its own, lends it walks a copy.

use std::borrow::Borrow;
use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use super::append::More;
use super::budget;
use super::flat::Kind;
use super::hot::{short, Program};
use super::ops::{Loop, Op, PathOp};
use super::record::places;
use super::slots::Var;
use super::value::{
    display_value, values_equal, Fields, MapKey, Name, RefStep, Shape, Steps, Value,
};
use super::Vm;
use crate::ast::{BinOp, Builtin};
use crate::date::Date;
use crate::decimal::{Dec, Rounding, MAX_SCALE};
use crate::money::Money;
use crate::span::Span;

mod charged;

pub(super) use charged::UNWRAP_SCOPES;
use charged::{deep, key_held, Inserted};

/// A field that code reads, with the position it had in the shape it was
/// last looked for in: nearly always the only one it ever meets.
pub(super) struct FieldAt {
    name: String,
    seen: OnceCell<(Rc<Shape>, usize)>,
}

impl FieldAt {
    pub(super) fn new(name: &str) -> FieldAt {
        FieldAt {
            name: name.to_string(),
            seen: OnceCell::new(),
        }
    }

    #[inline(always)]
    pub(super) fn position(&self, shape: &Rc<Shape>) -> Option<usize> {
        match self.seen.get() {
            Some((seen, at)) if Rc::ptr_eq(seen, shape) => Some(*at),
            _ => self.find(shape),
        }
    }

    #[inline(never)]
    fn find(&self, shape: &Rc<Shape>) -> Option<usize> {
        let at = shape.position(&self.name)?;
        // The first shape is kept; a second one is looked through each time.
        let _ = self.seen.set((Rc::clone(shape), at));
        Some(at)
    }
}

/// A part of a variable: `order.lines[i].price`.
pub(super) struct Place {
    at: u32,
    steps: Vec<Step>,
    /// How many of its indexes are on the stack.
    stacked: usize,
    /// The op that reads it and those that bring its other indexes.
    pub(super) ops: usize,
    /// The ops copy the value that is that many steps along; `None` for a loan
    /// (v0.93: a run that counts is charged for the copy).
    copied: Option<usize>,
}

enum Step {
    Field(FieldAt),
    Index(Index),
}

enum Index {
    Int(i64),
    Var(u32),
    /// On the stack, that many values below the top one's end.
    Stack(usize),
}

/// Where an argument is.
enum From {
    /// On the stack, or lent by what is there.
    Stack,
    Literal(Value),
    Place(Place),
}

struct Arg {
    from: From,
    /// The currency its type names (`Op::AssertCurrency`).
    currency: Option<&'static str>,
}

/// What a [`Read`] does with its arguments.
enum Act {
    Builtin(Builtin),
    Binary(BinOp),
    Decimal(BinOp),
    /// `m.get(key).unwrap_or(fallback)`.
    GetOr(Rc<Unwrap>),
    /// Hand on the argument itself: a copy of a place.
    Copy,
}

/// What happens to the result.
#[derive(Clone, Copy)]
enum Then {
    Push,
    Drop,
    /// Jump there when the result is this `bool`.
    JumpIf(bool, usize),
    /// `parse_int(text)?`: the value of `Ok`.
    Unwrap,
}

/// An op that reads its arguments, the ops before it that only bring them,
/// and the op after it that uses the result.
pub(super) struct Read {
    act: Act,
    args: Vec<Arg>,
    /// How many of the arguments, the first ones, are on the stack.
    stacked: usize,
    then: Then,
    ops: usize,
    /// See [`deep`].
    deep: usize,
}

/// A `for` loop over a place.
pub(super) struct Walk {
    arg: Arg,
    var: Var,
    index: Option<Var>,
    after: usize,
    ops: usize,
    /// Whether nothing in the body may write the variable.
    in_place: bool,
}

impl Read {
    /// Whether it leaves what it makes, or the value of an `Ok`, on the
    /// operand stack.
    pub(super) fn makes_one(&self) -> bool {
        let inserts = matches!(
            self.act,
            Act::Builtin(Builtin::MapInsert | Builtin::SetInsert)
        );
        matches!(self.then, Then::Push | Then::Unwrap) && !inserts
    }

    pub(super) fn ops(&self) -> usize {
        self.ops
    }

    /// Whether it is `+` of the value on the stack and another.
    fn adds(&self) -> bool {
        matches!(self.act, Act::Binary(BinOp::Add)) && self.stacked == 1
    }
}

impl Walk {
    pub(super) fn ops(&self) -> usize {
        self.ops
    }
}

/// The prelude's `unwrap_or` of an `Option` or a `Result`, which takes a
/// value apart and does nothing else.
#[derive(Clone)]
pub(super) struct Unwrap {
    /// Where its two `return`s are: for the value, for the fallback.
    returns: (Span, Span),
    /// How many ops lead to each, and how many of them copy the first
    /// argument (v0.93).
    some: (u64, u64),
    none: (u64, u64),
}

/// What the paths of a function refer to.
#[derive(Default)]
pub(super) struct Reads {
    pub(super) reads: Vec<Read>,
    pub(super) walks: Vec<Walk>,
    pub(super) places: Vec<Place>,
    pub(super) values: Vec<Value>,
    pub(super) unwraps: Vec<Rc<Unwrap>>,
}

/// A path found, for the op at `at`.
pub(super) struct Found {
    pub(super) at: usize,
    pub(super) path: Path,
}

pub(super) enum Path {
    Read(u32),
    Walk(u32),
    /// Push a literal, that many ops.
    Literal(u32, u32),
    /// Lend or write a place whose indexes are on the stack.
    Lend(u32),
    Write(u32),
    /// `unwrap_or` of the two values on the stack.
    Unwrap(u32),
    /// An amount that must be in its currency.
    Checked,
}

/// `unwrap_or` as the prelude declares it, or `None` when it is written in
/// another way than the one known here.
pub(super) fn unwrap_of(code: &[Op]) -> Option<Unwrap> {
    let mut returns = code.iter().enumerate().filter_map(|(i, op)| match op {
        Op::Return { span } => Some((i, *span)),
        _ => None,
    });
    let (value, fallback) = (returns.next()?, returns.next()?);
    let prelude = |span: Span| crate::prelude::in_prelude(span.start.line);
    // `return value`, then `return fallback`, the second parameter.
    let falls_back = matches!(
        code.get(fallback.0.checked_sub(1)?),
        Some(Op::Load { var, take: true, .. }) if var.at == 1
    );
    let gives = matches!(
        code.get(value.0.checked_sub(1)?),
        Some(Op::Load { var, take: true, .. }) if var.at > 1
    );
    let only = returns.next().is_none();
    // The ops that run when the first test holds, or the second.
    let way = |holds: usize| {
        let (mut ip, mut tests) = (0, 0);
        let (mut ops, mut copies) = (0, 0);
        loop {
            ops += 1;
            match code.get(ip)? {
                Op::Load { take: false, .. } => copies += 1,
                Op::JumpIfFalse { target, .. } => {
                    tests += 1;
                    if tests <= holds {
                        ip = *target;
                        continue;
                    }
                }
                Op::Return { .. } => return Some((ops, copies)),
                Op::Enter
                | Op::Exit
                | Op::Load { .. }
                | Op::Bind { .. }
                | Op::Field { .. }
                | Op::IsVariant { .. } => {}
                _ => return None,
            }
            ip += 1;
        }
    };
    (only && falls_back && gives && prelude(value.1) && prelude(fallback.1)).then_some(Unwrap {
        returns: (value.1, fallback.1),
        some: way(0)?,
        none: way(1)?,
    })
}

/// The names of the calls [`unwrap_of`] looks at.
pub(super) const UNWRAPS: [&str; 2] = ["Option.unwrap_or", "Result.unwrap_or"];

struct Linker<'a> {
    ops: &'a [Op],
    program: &'a Program<'a>,
}

impl Linker<'_> {
    fn unwrap(&self, name: &str) -> Option<Rc<Unwrap>> {
        self.program.unwraps.get(name).cloned()
    }

    /// The literal text whose last op is at `end - 1`, and where it starts.
    fn text(&self, end: usize) -> Option<(&str, usize)> {
        match self.ops.get(..end)? {
            [.., Op::Str(first), Op::Str(text), Op::Concat { .. }] if first.is_empty() => {
                Some((text, end - 3))
            }
            [.., Op::Str(text)] => Some((text, end - 1)),
            _ => None,
        }
    }

    /// The place that the op at `end - 1` reads or lends, with the ops that
    /// bring its indexes when those only read.
    fn place(&self, at: u32, path: &[PathOp], end: usize) -> (Place, usize) {
        let lent = matches!(self.ops[end - 1], Op::Borrow { .. });
        let count = path.iter().filter(|op| matches!(op, PathOp::Index)).count();
        let mut simple = Vec::new();
        let mut start = end - 1;
        while simple.len() < count {
            let index = match start.checked_sub(1).map(|i| &self.ops[i]) {
                Some(Op::Int(n)) => Index::Int(*n),
                Some(Op::Load {
                    var, take: false, ..
                }) => Index::Var(var.at),
                _ => break,
            };
            start -= 1;
            simple.push(index);
        }
        let stacked = count - simple.len();
        let mut indexes = (0..stacked)
            .map(Index::Stack)
            .collect::<Vec<_>>()
            .into_iter()
            .chain(simple.into_iter().rev());
        let steps = path
            .iter()
            .map(|op| match op {
                PathOp::Field(name) => Step::Field(FieldAt::new(name)),
                PathOp::Index => Step::Index(indexes.next().unwrap_or(Index::Int(-1))),
            })
            .collect();
        let ops = end - start;
        let place = Place {
            at,
            copied: (!lent).then_some(path.len()),
            steps,
            stacked,
            ops,
        };
        (place, start)
    }

    /// The argument whose last op is at `end - 1`, and where it starts, when
    /// its ops only bring it.
    fn arg(&self, end: usize) -> Option<(Arg, usize)> {
        let literal = |value| Some((From::Literal(value), end - 1));
        let last = end.checked_sub(1)?;
        let (from, start) = match &self.ops[last] {
            Op::Int(n) => literal(Value::Int(*n)),
            Op::Float(x) => literal(Value::Float(*x)),
            Op::Decimal(d) => literal(Value::Decimal(*d)),
            Op::Bool(b) => literal(Value::Bool(*b)),
            Op::Str(_) | Op::Concat { .. } => {
                let (text, start) = self.text(end)?;
                Some((From::Literal(literal_text(text, end - start)), start))
            }
            Op::MakeStruct {
                name,
                fields,
                base: false,
                ..
            } if fields.is_empty() && !(self.program.checked)(name) => {
                let shape = self.program.shapes.get(name)?;
                if !shape.fields.is_empty() {
                    return None;
                }
                literal(Value::Struct {
                    shape: Rc::clone(shape),
                    fields: Fields(Vec::new()),
                })
            }
            Op::Load {
                var, take: false, ..
            } => {
                let place = Place {
                    at: var.at,
                    steps: Vec::new(),
                    stacked: 0,
                    ops: 1,
                    copied: Some(0),
                };
                Some((From::Place(place), last))
            }
            Op::Field { .. } => {
                let mut start = last;
                let mut names = Vec::new();
                while let Op::Field { name, .. } = &self.ops[start] {
                    names.push(name);
                    start = start.checked_sub(1)?;
                }
                let (mut arg, start) = self.arg(start + 1)?;
                match &mut arg.from {
                    From::Place(place) if arg.currency.is_none() => place.steps.extend(
                        names
                            .iter()
                            .rev()
                            .map(|name| Step::Field(FieldAt::new(name))),
                    ),
                    _ => return None,
                }
                Some((arg.from, start))
            }
            Op::ReadPlace { var, path, .. } | Op::Borrow { var, path, .. } => {
                let (place, start) = self.place(var.at, path, end);
                (place.stacked == 0).then_some((From::Place(place), start))
            }
            Op::AssertCurrency {
                code, each: false, ..
            } => {
                let (arg, start) = self.arg(last)?;
                if arg.currency.is_some() {
                    return None;
                }
                return Some((
                    Arg {
                        from: arg.from,
                        currency: Some(*code),
                    },
                    start,
                ));
            }
            _ => None,
        }?;
        Some((
            Arg {
                from,
                currency: None,
            },
            start,
        ))
    }

    /// The `argc` arguments of the op at `end`, those on the stack first,
    /// and where the first of the others starts.
    fn args(&self, argc: usize, end: usize) -> (Vec<Arg>, usize, usize) {
        let mut found = Vec::with_capacity(argc);
        let mut start = end;
        while found.len() < argc {
            let Some((arg, from)) = self.arg(start) else {
                break;
            };
            found.push(arg);
            start = from;
        }
        let stacked = argc - found.len();
        let args = (0..stacked)
            .map(|_| Arg {
                from: From::Stack,
                currency: None,
            })
            .chain(found.into_iter().rev())
            .collect();
        (args, stacked, start)
    }

    /// What becomes of the result of the op before `next`, and how many ops
    /// that covers.
    fn then(&self, next: usize, unwraps: bool) -> (Then, usize) {
        match (self.ops.get(next), self.ops.get(next + 1)) {
            (Some(Op::JumpIfFalse { target, .. }), _) => (Then::JumpIf(false, *target), 1),
            (Some(Op::JumpIfTrue { target, .. }), _) => (Then::JumpIf(true, *target), 1),
            (Some(Op::Not { .. }), Some(Op::JumpIfFalse { target, .. })) => {
                (Then::JumpIf(true, *target), 2)
            }
            (Some(Op::Pop), _) => (Then::Drop, 1),
            (Some(Op::Try { .. }), _) if unwraps => (Then::Unwrap, 1),
            _ => (Then::Push, 0),
        }
    }

    /// The read that the op at `at` ends, and where it starts.
    fn read(&self, at: usize) -> Option<(Read, usize)> {
        let (act, argc) = match &self.ops[at] {
            Op::Builtin { which, argc, .. } if reads(*which, *argc) => {
                (Act::Builtin(*which), *argc)
            }
            Op::Binary { op, .. } => (Act::Binary(*op), 2),
            Op::DecimalArith { op, .. } => (Act::Decimal(*op), 2),
            _ => return None,
        };
        let (mut args, stacked, start) = self.args(argc, at);
        // Whole numbers in variables have paths of their own.
        if matches!(act, Act::Binary(_)) {
            let useful = |arg: &Arg| {
                arg.currency.is_some()
                    || match &arg.from {
                        From::Stack => false,
                        From::Literal(value) => !matches!(value, Value::Int(_) | Value::Bool(_)),
                        From::Place(place) => !place.steps.is_empty(),
                    }
            };
            if !args.iter().any(useful) {
                return None;
            }
        }
        // `len` of a variable has one, too.
        if let (Act::Builtin(Builtin::Len), [arg]) = (&act, &args[..]) {
            if matches!(&arg.from, From::Place(place) if place.steps.is_empty()) {
                return None;
            }
        }
        if matches!(act, Act::Builtin(Builtin::MapGet)) {
            if let Some((unwrap, fallback, next)) = self.unwrapped(at + 1) {
                args.push(fallback);
                return Some((
                    Read {
                        act: Act::GetOr(unwrap),
                        deep: deep(&args, stacked),
                        args,
                        stacked,
                        then: Then::Push,
                        ops: next - start,
                    },
                    start,
                ));
            }
        }
        let parses = matches!(act, Act::Builtin(Builtin::ParseInt | Builtin::ParseDecimal));
        let (then, more) = self.then(at + 1, parses);
        Some((
            Read {
                act,
                deep: deep(&args, stacked),
                args,
                stacked,
                then,
                ops: at + 1 + more - start,
            },
            start,
        ))
    }

    /// A fallback that starts at `at` and the call of `unwrap_or` after it.
    fn unwrapped(&self, at: usize) -> Option<(Rc<Unwrap>, Arg, usize)> {
        // The longest argument first: `Str("") Str("x") Concat`.
        (at + 1..=at + 4).rev().find_map(|call| {
            let Some(Op::Call { name, argc: 2, .. }) = self.ops.get(call) else {
                return None;
            };
            let (arg, start) = self.arg(call)?;
            (start == at).then_some((self.unwrap(name)?, arg, call + 1))
        })
    }

    fn walk(&self, at: usize) -> Option<(Walk, usize)> {
        let Op::For {
            var,
            index,
            after,
            lent,
            ..
        } = self.ops[at]
        else {
            return None;
        };
        // A loan is what `for x in &mut xs` walks: the ops do that.
        if matches!(self.ops.get(at.checked_sub(1)?), Some(Op::Borrow { .. })) {
            return None;
        }
        let (arg, start) = self.arg(at)?;
        let From::Place(place) = &arg.from else {
            return None;
        };
        let owner = place.at;
        let body = self.ops.get(at + 1..after)?;
        let in_place = !body.iter().any(|op| match op {
            Op::Load { var, take, .. } => *take && var.at == owner,
            Op::Assign { var, .. }
            | Op::PlaceAssign { var, .. }
            | Op::Bind { var, .. }
            | Op::Snapshot { into: var, .. } => var.at == owner,
            // Which loans only read is the checker's to know: when the loop
            // holds one of its own, all of them.
            Op::Borrow { var, .. } => !lent && var.at == owner,
            _ => false,
        });
        Some((
            Walk {
                var,
                index,
                after,
                ops: at + 1 - start,
                in_place,
                arg,
            },
            start,
        ))
    }
}

/// Whether a built-in only reads its arguments and has a path here.
fn reads(which: Builtin, argc: usize) -> bool {
    use Builtin::*;
    match which {
        Split | RoundTo | Money => argc == 2,
        Mul => argc == 3,
        Sum => argc == 2,
        Len | Contains | Join | Trim | TrimStart | TrimEnd | Upper | Lower | StartsWith
        | EndsWith | Replace | Find | ParseInt | ParseDecimal | ToString | Slice | Abs | Min
        | Max | MapGet | MapHas | MapLen | MapKeys | MapValues | MapInsert | SetHas | SetLen
        | SetValues | SetInsert | Amount | ToDecimal => true,
        _ => false,
    }
}

/// Find the paths of `ops`. A later one takes the place of an earlier one
/// for the same op: it covers more.
pub(super) fn find(ops: &[Op], program: &Program, reads: &mut Reads) -> Vec<Found> {
    let linker = Linker { ops, program };
    let mut found = Vec::new();
    let literal = |reads: &mut Reads, value: Value, count: usize| {
        reads.values.push(value);
        Path::Literal(reads.values.len() as u32 - 1, count as u32)
    };
    for (at, op) in ops.iter().enumerate() {
        let path = match op {
            Op::Float(x) => literal(reads, Value::Float(*x), 1),
            Op::Decimal(d) => literal(reads, Value::Decimal(*d), 1),
            Op::Str(_) => match linker.text(at + 3) {
                Some((text, start)) if start == at => literal(reads, literal_text(text, 3), 3),
                _ => continue,
            },
            Op::Borrow { var, path, .. } if !path.is_empty() => {
                let (place, start) = linker.place(var.at, path, at + 1);
                reads.places.push(place);
                let path = Path::Lend(reads.places.len() as u32 - 1);
                found.push(Found { at: start, path });
                continue;
            }
            Op::PlaceAssign { var, path, .. } if path.len() > 1 || fields(path) => {
                let mut place = linker.place(var.at, path, at + 1).0;
                // The value is above the indexes, and whatever brought them
                // is long past.
                let count = path.iter().filter(|op| matches!(op, PathOp::Index)).count();
                let mut next = 0;
                for step in &mut place.steps {
                    if let Step::Index(index) = step {
                        *index = Index::Stack(next);
                        next += 1;
                    }
                }
                place.stacked = count;
                reads.places.push(place);
                Path::Write(reads.places.len() as u32 - 1)
            }
            Op::Call { name, argc: 2, .. } => match linker.unwrap(name) {
                Some(unwrap) => {
                    reads.unwraps.push(unwrap);
                    Path::Unwrap(reads.unwraps.len() as u32 - 1)
                }
                None => continue,
            },
            Op::AssertCurrency { .. } => Path::Checked,
            _ => continue,
        };
        found.push(Found { at, path });
    }
    // Places read for their own sake, then what reads its arguments in place.
    for (at, op) in ops.iter().enumerate() {
        let Op::ReadPlace { var, path, .. } = op else {
            continue;
        };
        if path.len() == 1 && linker.place(var.at, path, at + 1).1 == at {
            continue; // `Hot::Element` and `Hot::Part`.
        }
        let (place, start) = linker.place(var.at, path, at + 1);
        let stacked = place.stacked;
        let args = vec![Arg {
            from: From::Place(place),
            currency: None,
        }];
        reads.reads.push(Read {
            act: Act::Copy,
            deep: deep(&args, 0),
            args,
            stacked,
            then: Then::Push,
            ops: at + 1 - start,
        });
        let path = Path::Read(reads.reads.len() as u32 - 1);
        found.push(Found { at: start, path });
    }
    for at in 0..ops.len() {
        if let Some((read, start)) = linker.read(at) {
            reads.reads.push(read);
            let path = Path::Read(reads.reads.len() as u32 - 1);
            found.push(Found { at: start, path });
        }
        if let Some((walk, start)) = linker.walk(at) {
            reads.walks.push(walk);
            let path = Path::Walk(reads.walks.len() as u32 - 1);
            found.push(Found { at: start, path });
        }
    }
    found
}

/// A text that `ops` ops make: with the room that it gets from being added to
/// an empty one, or none.
fn literal_text(text: &str, ops: usize) -> Value {
    if ops == 1 {
        return Value::Str(text.to_string());
    }
    let mut made = String::new();
    made.push_str(text);
    Value::Str(made)
}

/// A copy of a literal with the same room, which counts.
pub(super) fn literal_copy(value: &Value) -> Value {
    match value {
        Value::Str(text) => {
            let mut copy = String::with_capacity(text.capacity());
            copy.push_str(text);
            Value::Str(copy)
        }
        value => value.clone(),
    }
}

fn fields(path: &[PathOp]) -> bool {
    matches!(path, [PathOp::Field(_)])
}

/// A map's key, looked at but not owned.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum KeyRef<'a> {
    Int(i64),
    Str(&'a str),
    Date(Date),
}

/// What can be looked for in a map: ordered as [`MapKey`] is.
trait Key {
    fn key(&self) -> KeyRef<'_>;
}

impl Key for MapKey {
    fn key(&self) -> KeyRef<'_> {
        match self {
            MapKey::Int(n) => KeyRef::Int(*n),
            MapKey::Str(text) => KeyRef::Str(text),
            MapKey::Date(date) => KeyRef::Date(*date),
        }
    }
}

struct TextKey<'a>(&'a str);

impl Key for TextKey<'_> {
    fn key(&self) -> KeyRef<'_> {
        KeyRef::Str(self.0)
    }
}

impl PartialEq for dyn Key + '_ {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}
impl Eq for dyn Key + '_ {}
impl PartialOrd for dyn Key + '_ {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for dyn Key + '_ {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.key().cmp(&other.key())
    }
}
impl<'a> Borrow<dyn Key + 'a> for MapKey {
    fn borrow(&self) -> &(dyn Key + 'a) {
        self
    }
}

/// The value under `key`; `None` when `key` cannot be one.
fn entry<'m>(map: &'m BTreeMap<MapKey, Value>, key: &Value) -> Option<Option<&'m Value>> {
    Some(match key {
        Value::Int(n) => map.get(&MapKey::Int(*n)),
        Value::Str(text) => map.get::<dyn Key>(&TextKey(text)),
        Value::Date(date) => map.get(&MapKey::Date(*date)),
        _ => return None,
    })
}

/// The `Rounding` a value names.
fn rounding(value: &Value) -> Option<Rounding> {
    let Value::Struct { shape, .. } = value else {
        return None;
    };
    Rounding::from_name(shape.name.strip_prefix("Rounding.")?)
}

/// Whether a copy of an element is as cheap as a loan of it, which has two
/// blocks of its own, and cheaper to read.
#[inline(always)]
fn small(value: &Value) -> bool {
    match value {
        Value::Str(text) => text.len() <= 256,
        Value::Struct { fields, .. } => {
            fields.len() <= 8
                && !fields.iter().any(|field| {
                    matches!(
                        field,
                        Value::Str(_)
                            | Value::Array(_)
                            | Value::Struct { .. }
                            | Value::Map(_)
                            | Value::Set(_)
                            | Value::Secret(_)
                    )
                })
        }
        Value::Array(_) | Value::Map(_) | Value::Set(_) | Value::Secret(_) => false,
        _ => true,
    }
}

/// The parts of `text` between occurrences of `sep`.
fn split(text: &str, sep: &str) -> Value {
    let part = |part: &str| Value::Str(part.to_string());
    let mut chars = sep.chars();
    Value::Array(match (chars.next(), chars.next()) {
        // Looking for one character is faster.
        (Some(c), None) => text.split(c).map(part).collect(),
        _ => text.split(sep).map(part).collect(),
    })
}

/// The register for what a plain read made.
fn cell_of(read: &Read, kind: Kind, result: &Value) -> Option<i64> {
    match result {
        Value::Struct { shape, fields } if matches!(read.then, Then::Unwrap) => {
            if shape.name != "Result.Ok" {
                return None;
            }
            kind.cell(fields.first()?)
        }
        value => kind.cell(value),
    }
}

impl<'a> Vm<'a> {
    /// The value a place stands for.
    #[inline(always)]
    fn at_place(&self, place: &Place) -> Option<&Value> {
        let mut value = self.value_of_var(place.at)?;
        for step in &place.steps {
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
        Some(value)
    }

    #[inline(always)]
    fn index_of(&self, index: &Index, stacked: usize) -> Option<usize> {
        let index = match index {
            Index::Int(n) => *n,
            Index::Var(at) => match self.value_of_var(*at)? {
                Value::Int(n) => *n,
                _ => return None,
            },
            Index::Stack(i) => match self.stack.get(self.stack.len().checked_sub(stacked)? + i)? {
                Value::Int(n) => *n,
                _ => return None,
            },
        };
        usize::try_from(index).ok()
    }

    /// The variable that owns a place, and the path inside it.
    fn owner_of<const COUNTS: bool>(
        &self,
        place: &Place,
        indexes: &[Value],
    ) -> Option<(usize, Name, Steps)> {
        let at = Var {
            at: place.at,
            name: 0,
        }
        .slot(self.base);
        let slot = self.slots.get(at)?;
        let (owner, name, mut path) = match slot.value.as_ref()? {
            Value::Ref { slot, name, path } => (*slot, name, path.clone()),
            _ => (at, &self.var_names[slot.name as usize], Steps::default()),
        };
        let name = Rc::clone(name);
        if place.steps.is_empty() {
            return Some((owner, name, path));
        }
        let mut value = self.value_at(owner, &path)?;
        for step in &place.steps {
            let position = match (step, value) {
                (Step::Index(Index::Stack(i)), Value::Array(_)) => match indexes.get(*i)? {
                    Value::Int(n) => usize::try_from(*n).ok()?,
                    _ => return None,
                },
                (Step::Index(index), Value::Array(_)) => self.index_of(index, 0)?,
                (Step::Field(field), Value::Struct { shape, .. }) => field.position(shape)?,
                _ => return None,
            };
            value = match value {
                Value::Array(items) => items.get(position)?,
                Value::Struct { fields, .. } => fields.get(position)?,
                _ => return None,
            };
            // Where memory counts, with the room that the ops give it.
            if COUNTS {
                path.push(RefStep::At(position));
            } else {
                path = path.with(RefStep::At(position));
            }
        }
        Some((owner, name, path))
    }

    /// The value of the argument at `i`.
    #[inline(always)]
    fn argument<'v>(&'v self, read: &'v Read, i: usize) -> Option<&'v Value> {
        let arg = read.args.get(i)?;
        let value = match &arg.from {
            From::Stack => {
                let base = self.stack.len().checked_sub(read.stacked)?;
                match self.stack.get(base + i)? {
                    Value::Ref { slot, path, .. } => self.value_at(*slot, path)?,
                    value => value,
                }
            }
            From::Literal(value) => value,
            From::Place(place) => self.at_place(place)?,
        };
        if let Some(code) = arg.currency {
            if !matches!(value, Value::Money(m) if m.is_in(code)) {
                return None;
            }
        }
        Some(value)
    }

    /// A copy of the argument at `i`, which is not on the stack.
    fn argument_copy(&self, read: &Read, i: usize) -> Option<Value> {
        Some(match &read.args.get(i)?.from {
            From::Literal(value) => literal_copy(value),
            _ => self.argument(read, i)?.clone(),
        })
    }

    /// Run a read, whose first op is at `ip`, and return where to go on.
    /// `None` when the ops must do it: then nothing has changed.
    pub(super) fn read_in_place<const COUNTS: bool>(
        &mut self,
        read: &'a Read,
        ip: usize,
    ) -> Option<usize> {
        if COUNTS {
            return self.read_charged(read, ip);
        }
        let next = ip + read.ops;
        if read.adds() && self.add_text::<false>(More::Argument(read), (0, 0)) {
            return Some(next);
        }
        if let Act::Builtin(Builtin::MapInsert | Builtin::SetInsert) = read.act {
            return self.insert(read, next).map(|inserted| inserted.to);
        }
        let result = self.read_value::<false>(read)?;
        self.end_read(read, result, next)
    }

    /// The same for a read that makes one plain value, of the kind `kind`,
    /// for a register (v0.89).
    pub(super) fn read_plain<const COUNTS: bool>(
        &mut self,
        read: &'a Read,
        kind: Kind,
    ) -> Option<i64> {
        if COUNTS {
            return self.plain_charged(read, kind);
        }
        let result = self.read_value::<false>(read)?;
        let cell = cell_of(read, kind, &result)?;
        if read.stacked > 0 {
            let base = self.stack.len().checked_sub(read.stacked)?;
            self.stack.truncate(base);
        }
        Some(cell)
    }

    /// What a read makes of its arguments, which stay where they are.
    #[inline(always)]
    fn read_value<const COUNTS: bool>(&mut self, read: &'a Read) -> Option<Value> {
        Some(match &read.act {
            Act::Copy => self.argument(read, 0)?.clone(),
            Act::Binary(BinOp::Add) if matches!(self.argument(read, 0)?, Value::Str(_)) => {
                self.add_texts::<COUNTS>(read)?
            }
            Act::Binary(op) => {
                self.compare_or_compute(*op, self.argument(read, 0)?, self.argument(read, 1)?)?
            }
            Act::Decimal(op) => {
                let (Value::Decimal(a), Value::Decimal(b)) =
                    (self.argument(read, 0)?, self.argument(read, 1)?)
                else {
                    return None;
                };
                Value::Decimal(match op {
                    BinOp::Mul => a.checked_mul(*b).ok()?,
                    _ => a.checked_div(*b).ok()?,
                })
            }
            Act::GetOr(unwrap) => {
                if self.frames.len() > self.limit as usize {
                    return None;
                }
                let Value::Map(map) = self.argument(read, 0)? else {
                    return None;
                };
                let (value, span) = match entry(map, self.argument(read, 1)?)? {
                    Some(value) => (value.clone(), unwrap.returns.0),
                    None => (self.argument_copy(read, 2)?, unwrap.returns.1),
                };
                self.note_return(span);
                value
            }
            Act::Builtin(which) => match which {
                // The number itself, not the `Result` around it.
                Builtin::ParseInt if matches!(read.then, Then::Unwrap) => {
                    let Value::Str(text) = self.argument(read, 0)? else {
                        return None;
                    };
                    Value::Int(super::builtins::parse_int_literal(text).ok()?)
                }
                _ => self.result_of::<COUNTS>(*which, read)?,
            },
        })
    }

    /// The text that a read adds to the one on the stack, which is its first
    /// argument.
    pub(super) fn added_argument<'v>(&'v self, read: &'v Read) -> Option<&'v str> {
        match self.argument(read, 1)? {
            Value::Str(text) => Some(text),
            _ => None,
        }
    }

    /// Drop the arguments on the stack and use the result.
    #[inline(always)]
    fn end_read(&mut self, read: &Read, result: Value, next: usize) -> Option<usize> {
        let to = match (read.then, &result) {
            (Then::JumpIf(when, to), Value::Bool(b)) => Some(if *b == when { to } else { next }),
            // Only a `bool` is ever tested.
            (Then::JumpIf(..), _) => return None,
            (Then::Unwrap, Value::Struct { shape, .. }) if shape.name != "Result.Ok" => {
                return None;
            }
            _ => None,
        };
        if read.stacked > 0 {
            let base = self.stack.len().checked_sub(read.stacked)?;
            self.stack.truncate(base);
        }
        if let Some(to) = to {
            return Some(to);
        }
        match (read.then, result) {
            (Then::Drop, _) => {}
            (Then::Unwrap, Value::Struct { mut fields, .. }) => {
                self.stack.push(fields.pop().unwrap_or(Value::Bool(false)));
            }
            (_, result) => self.stack.push(result),
        }
        Some(next)
    }

    /// The same for two variables of any kind, read where they are.
    #[inline(never)]
    pub(super) fn compute_vars(&self, op: BinOp, a: u32, b: u32) -> Option<Value> {
        self.compare_or_compute(op, self.value_of_var(a)?, self.value_of_var(b)?)
    }

    /// The same for the value on top of the stack and a variable.
    #[inline(never)]
    pub(super) fn compute_var(&self, op: BinOp, b: u32) -> Option<Value> {
        self.compare_or_compute(op, self.stack.last()?, self.value_of_var(b)?)
    }

    /// `a op b`, or `None` for an error, which the op reports.
    #[inline(always)]
    fn compare_or_compute(&self, op: BinOp, a: &Value, b: &Value) -> Option<Value> {
        match (op, a, b) {
            (_, Value::Int(a), Value::Int(b)) => self.compute(op, *a, *b),
            (BinOp::Eq, a, b) => values_equal(a, b).ok().map(Value::Bool),
            (BinOp::NotEq, a, b) => values_equal(a, b).ok().map(|equal| Value::Bool(!equal)),
            (BinOp::Add, Value::Money(a), Value::Money(b)) => {
                a.checked_add(*b).ok().map(Value::Money)
            }
            (BinOp::Sub, Value::Money(a), Value::Money(b)) => {
                a.checked_sub(*b).ok().map(Value::Money)
            }
            (BinOp::Mul, Value::Money(m), Value::Int(n))
            | (BinOp::Mul, Value::Int(n), Value::Money(m)) => {
                m.times_int(*n).ok().map(Value::Money)
            }
            (BinOp::Add, Value::Str(a), Value::Str(b)) => {
                let mut text = String::with_capacity(a.len() + b.len());
                text.push_str(a);
                text.push_str(b);
                Some(Value::Str(text))
            }
            _ => self.compute_other(op, a, b),
        }
    }

    /// What a built-in that only reads makes of its arguments, or `None`
    /// where it reports an error or has a case not known here.
    fn result_of<const COUNTS: bool>(&self, which: Builtin, read: &Read) -> Option<Value> {
        let text = |i: usize| match self.argument(read, i)? {
            Value::Str(text) => Some(text.as_str()),
            _ => None,
        };
        let int = |i: usize| match self.argument(read, i)? {
            Value::Int(n) => Some(*n),
            _ => None,
        };
        let count = |n: usize| i64::try_from(n).ok().map(Value::Int);
        let point = Span::point(1, 1);
        Some(match which {
            Builtin::Len => match self.argument(read, 0)? {
                Value::Array(items) => count(items.len())?,
                Value::Str(text) => count(text.chars().count())?,
                _ => return None,
            },
            Builtin::Contains => match (self.argument(read, 0)?, self.argument(read, 1)?) {
                (Value::Array(items), needle) => {
                    let mut found = false;
                    for item in items {
                        if values_equal(item, needle).ok()? {
                            found = true;
                            break;
                        }
                    }
                    Value::Bool(found)
                }
                (Value::Str(text), Value::Str(part)) => {
                    let mut chars = part.chars();
                    Value::Bool(match (chars.next(), chars.next()) {
                        (Some(c), None) => text.contains(c),
                        _ => text.contains(part.as_str()),
                    })
                }
                _ => return None,
            },
            Builtin::Split => {
                let sep = text(1)?;
                if sep.is_empty() {
                    return None;
                }
                split(text(0)?, sep)
            }
            Builtin::Join => {
                let (Value::Array(items), sep) = (self.argument(read, 0)?, text(1)?) else {
                    return None;
                };
                let mut length = 0;
                for item in items {
                    let Value::Str(part) = item else {
                        return None;
                    };
                    length += part.len() + sep.len();
                }
                length = length.saturating_sub(sep.len());
                let mut joined = String::with_capacity(length);
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        joined.push_str(sep);
                    }
                    if let Value::Str(part) = item {
                        joined.push_str(part);
                    }
                }
                Value::Str(joined)
            }
            Builtin::Trim => Value::Str(text(0)?.trim().to_string()),
            Builtin::TrimStart => Value::Str(text(0)?.trim_start().to_string()),
            Builtin::TrimEnd => Value::Str(text(0)?.trim_end().to_string()),
            Builtin::Upper => Value::Str(text(0)?.to_uppercase()),
            Builtin::Lower => Value::Str(text(0)?.to_lowercase()),
            Builtin::StartsWith => Value::Bool(text(0)?.starts_with(text(1)?)),
            Builtin::EndsWith => Value::Bool(text(0)?.ends_with(text(1)?)),
            Builtin::Replace => {
                let from = text(1)?;
                if from.is_empty() {
                    return None;
                }
                Value::Str(text(0)?.replace(from, text(2)?))
            }
            Builtin::Find => {
                let whole = text(0)?;
                match whole.find(text(1)?) {
                    Some(byte) => {
                        let index = count(whole[..byte].chars().count())?;
                        self.variant("Option.Some", vec![index], point).ok()?
                    }
                    None => self.variant("Option.None", Vec::new(), point).ok()?,
                }
            }
            Builtin::ParseInt => match super::builtins::parse_int_literal(text(0)?) {
                Ok(n) => self.variant("Result.Ok", vec![Value::Int(n)], point).ok()?,
                Err(why) => self
                    .variant("Result.Err", vec![Value::Str(why)], point)
                    .ok()?,
            },
            // Its message is the op's to write.
            Builtin::ParseDecimal => {
                let d = Dec::parse(text(0)?).ok()?;
                self.variant("Result.Ok", vec![Value::Decimal(d)], point)
                    .ok()?
            }
            Builtin::ToString => match self.argument(read, 0)? {
                value @ (Value::Int(_)
                | Value::Bool(_)
                | Value::Str(_)
                | Value::Decimal(_)
                | Value::Money(_)
                | Value::Date(_)) => Value::Str(display_value(value)),
                _ => return None,
            },
            Builtin::Slice => {
                let start = usize::try_from(int(1)?).ok()?;
                let end = usize::try_from(int(2)?).ok()?;
                match self.argument(read, 0)? {
                    Value::Array(items) => Value::Array(items.get(start..end)?.to_vec()),
                    // Where memory counts, with the room that the op gives it.
                    Value::Str(text) if COUNTS => {
                        if start > end || end > text.chars().count() {
                            return None;
                        }
                        Value::Str(text.chars().skip(start).take(end - start).collect())
                    }
                    Value::Str(text) if text.is_ascii() => {
                        Value::Str(text.get(start..end)?.to_string())
                    }
                    _ => return None,
                }
            }
            Builtin::Abs => Value::Int(int(0)?.checked_abs()?),
            Builtin::Min | Builtin::Max => {
                let (a, b) = (int(0)?, int(1)?);
                Value::Int(if which == Builtin::Min {
                    a.min(b)
                } else {
                    a.max(b)
                })
            }
            Builtin::Sum => {
                let Value::Array(items) = self.argument(read, 0)? else {
                    return None;
                };
                let mut items = items.iter();
                let mut total = match self.argument(read, 1)? {
                    // The text of the argument: `[money]` without a zero.
                    Value::Str(_) => items.next()?.clone(),
                    zero => zero.clone(),
                };
                for item in items {
                    total = self.compare_or_compute(BinOp::Add, &total, item)?;
                }
                total
            }
            Builtin::MapGet => {
                let Value::Map(map) = self.argument(read, 0)? else {
                    return None;
                };
                match entry(map, self.argument(read, 1)?)? {
                    Some(value) => self
                        .variant("Option.Some", vec![value.clone()], point)
                        .ok()?,
                    None => self.variant("Option.None", Vec::new(), point).ok()?,
                }
            }
            Builtin::MapHas => {
                let Value::Map(map) = self.argument(read, 0)? else {
                    return None;
                };
                Value::Bool(entry(map, self.argument(read, 1)?)?.is_some())
            }
            Builtin::MapLen | Builtin::MapKeys | Builtin::MapValues => {
                let Value::Map(map) = self.argument(read, 0)? else {
                    return None;
                };
                match which {
                    Builtin::MapLen => count(map.len())?,
                    Builtin::MapKeys => Value::Array(map.keys().map(MapKey::to_value).collect()),
                    _ => Value::Array(map.values().cloned().collect()),
                }
            }
            Builtin::SetHas => {
                let Value::Set(set) = self.argument(read, 0)? else {
                    return None;
                };
                Value::Bool(match self.argument(read, 1)? {
                    Value::Int(n) => set.contains(&MapKey::Int(*n)),
                    Value::Str(text) => set.contains::<dyn Key>(&TextKey(text)),
                    Value::Date(date) => set.contains(&MapKey::Date(*date)),
                    _ => return None,
                })
            }
            Builtin::SetLen | Builtin::SetValues => {
                let Value::Set(set) = self.argument(read, 0)? else {
                    return None;
                };
                if which == Builtin::SetLen {
                    count(set.len())?
                } else {
                    Value::Array(set.iter().map(MapKey::to_value).collect())
                }
            }
            Builtin::Money => {
                let Value::Decimal(amount) = self.argument(read, 0)? else {
                    return None;
                };
                Value::Money(Money::new(*amount, text(1)?).ok()?)
            }
            Builtin::Amount => match self.argument(read, 0)? {
                Value::Money(m) => Value::Decimal(m.amount()),
                _ => return None,
            },
            Builtin::ToDecimal => Value::Decimal(Dec::from_int(int(0)?)),
            Builtin::RoundTo => {
                let Value::Decimal(d) = self.argument(read, 0)? else {
                    return None;
                };
                let places = u32::try_from(int(1)?).ok()?;
                if places > MAX_SCALE {
                    return None;
                }
                Value::Decimal(d.round_to_with(places, Rounding::HalfUp).ok()?)
            }
            // `mul(m, by, r)`.
            Builtin::Mul => {
                let Value::Money(m) = self.argument(read, 0)? else {
                    return None;
                };
                let by = match self.argument(read, 1)? {
                    Value::Decimal(d) => *d,
                    Value::Int(n) => Dec::from_int(*n),
                    _ => return None,
                };
                Value::Money(m.times(by, rounding(self.argument(read, 2)?)?).ok()?)
            }
            _ => return None,
        })
    }

    /// `m.insert(key, value)` and `s.insert(value)`.
    fn insert(&mut self, read: &'a Read, next: usize) -> Option<Inserted> {
        // The key and the value, copied unless they are on the stack.
        let base = self.stack.len().checked_sub(read.stacked)?;
        let (slot, path) = match &read.args.first()?.from {
            From::Stack => match self.stack.get(base)? {
                Value::Ref { slot, path, .. } => (*slot, path.clone()),
                _ => return None,
            },
            From::Place(place) => {
                let (slot, _, path) = self.owner_of::<false>(place, &[])?;
                (slot, path)
            }
            From::Literal(_) => return None,
        };
        if !matches!(
            self.argument(read, 1)?,
            Value::Int(_) | Value::Str(_) | Value::Date(_)
        ) {
            return None;
        }
        if read.stacked > 1 && matches!(self.stack.get(base + 1), Some(Value::Ref { .. })) {
            return None;
        }
        let is_map = read.args.len() == 3;
        match self.value_at(slot, &path)? {
            Value::Map(_) if is_map => {}
            Value::Set(_) if !is_map => {}
            _ => return None,
        }
        let mut owned = [Value::Bool(false), Value::Bool(false)];
        for i in (1..read.args.len()).rev() {
            owned[i - 1] = match &read.args[i].from {
                // A loan on the stack stays one, as the op leaves it.
                From::Stack => std::mem::replace(self.stack.get_mut(base + i)?, Value::Bool(false)),
                _ => self.argument_copy(read, i)?,
            };
        }
        let [key, value] = owned;
        let key = MapKey::from_value(key)?;
        self.stack.truncate(base);
        let key_bytes = if self.budget.on { key_held(&key) } else { 0 };
        let mut inserted = Inserted {
            to: next,
            new: true,
            nodes: 0,
            gone: 0,
            result: 0,
        };
        let result = match self.value_at_mut(slot, &path)? {
            Value::Map(map) => {
                let before = map.len();
                let old = map.insert(key, value);
                inserted.nodes = budget::nodes(map.len()) - budget::nodes(before);
                inserted.new = old.is_none();
                if old.is_some() {
                    inserted.gone = key_bytes;
                }
                if matches!(read.then, Then::Drop) {
                    if let Some(old) = &old {
                        inserted.gone += budget::least_extra(old);
                    }
                    return Some(inserted);
                }
                let point = Span::point(1, 1);
                match old {
                    Some(value) => {
                        inserted.result = places(1);
                        self.variant("Option.Some", vec![value], point).ok()?
                    }
                    None => self.variant("Option.None", Vec::new(), point).ok()?,
                }
            }
            Value::Set(set) => {
                let before = set.len();
                let new = set.insert(key);
                inserted.nodes = budget::nodes(set.len()) - budget::nodes(before);
                inserted.new = new;
                if !new {
                    inserted.gone = key_bytes;
                }
                Value::Bool(new)
            }
            _ => return None,
        };
        // The arguments are gone.
        match (read.then, &result) {
            (Then::JumpIf(when, to), Value::Bool(b)) if *b == when => inserted.to = to,
            (Then::JumpIf(..), Value::Bool(_)) | (Then::Drop, _) => {}
            _ => self.stack.push(result),
        }
        Some(inserted)
    }

    /// Start a `for` loop over a place, and return where to go on.
    pub(super) fn walk_in_place(&mut self, walk: &Walk, ip: usize) -> Option<usize> {
        let From::Place(place) = &walk.arg.from else {
            return None;
        };
        let body = ip + walk.ops;
        let (empty, state) = match self.at_place(place)? {
            Value::Array(items) => {
                if !walk.in_place {
                    return None;
                }
                let len = items.len();
                let (slot, owner, path) = self.owner_of::<false>(place, &[])?;
                let state = Loop::ForLoan {
                    slot,
                    owner,
                    path,
                    len,
                    index: 0,
                    var: walk.var,
                    index_var: walk.index,
                    keys: None,
                    reads: true,
                };
                (len == 0, state)
            }
            // The entries of a map are copied, but not the map.
            Value::Map(map) => {
                let keys = map.keys().map(MapKey::to_value);
                let (items, keys) = if walk.index.is_some() {
                    (map.values().cloned().collect(), Some(keys.collect()))
                } else {
                    (keys.collect(), None)
                };
                let state = Loop::For {
                    items,
                    index: 0,
                    var: walk.var,
                    index_var: walk.index,
                    keys,
                    gone: 0,
                };
                (map.is_empty(), state)
            }
            Value::Set(set) => {
                let state = Loop::For {
                    items: set.iter().map(MapKey::to_value).collect(),
                    index: 0,
                    var: walk.var,
                    index_var: walk.index,
                    keys: None,
                    gone: 0,
                };
                (set.is_empty(), state)
            }
            _ => return None,
        };
        if empty {
            return Some(walk.after);
        }
        self.push_loop(state);
        Some(body)
    }

    /// What the variable of a loop over a loan stands for in its next turn:
    /// the element lent, or a copy of it when the loop only reads and a copy
    /// is as cheap.
    #[inline(always)]
    pub(super) fn element_of(
        &self,
        slot: usize,
        owner: &Name,
        path: &Steps,
        index: usize,
        reads: bool,
    ) -> Option<Value> {
        let Some(Value::Array(items)) = self.value_at(slot, path) else {
            return None;
        };
        let item = items.get(index)?;
        if reads && small(item) {
            return Some(item.clone());
        }
        Some(Value::Ref {
            slot,
            name: Rc::clone(owner),
            path: path.with(RefStep::At(index)),
        })
    }

    /// Lend a place whose indexes are on the stack.
    pub(super) fn lend_place<const COUNTS: bool>(&mut self, place: &Place) -> bool {
        let Some(base) = self.stack.len().checked_sub(place.stacked) else {
            return false;
        };
        let Some((slot, name, path)) = self.owner_of::<COUNTS>(place, &self.stack[base..]) else {
            return false;
        };
        self.stack.truncate(base);
        self.stack.push(Value::Ref { slot, name, path });
        true
    }

    /// Write the value on the stack to a place, whose indexes are below it.
    /// The answer is what certainly went with the old one, where that counts.
    pub(super) fn write_place<const COUNTS: bool>(&mut self, place: &Place) -> Option<u64> {
        // An invariant may look at what was written.
        if !self.invariants.is_empty() {
            return None;
        }
        let Some(base) = self.stack.len().checked_sub(place.stacked + 1) else {
            return None;
        };
        let at = Var {
            at: place.at,
            name: 0,
        }
        .slot(self.base);
        let writable = self.slots.get(at).is_some_and(|slot| {
            let lends = match &slot.value {
                Some(Value::Ref { path, .. }) => !COUNTS || short(path),
                _ => slot.mutable,
            };
            slot.bound && lends
        });
        if !writable {
            return None;
        }
        let Some((slot, _, path)) = self.owner_of::<COUNTS>(place, &self.stack[base..]) else {
            return None;
        };
        let Some(value) = self.stack.pop() else {
            return None;
        };
        self.stack.truncate(base);
        let mut gone = 0;
        if let Some(target) = self.value_at_mut(slot, &path) {
            if COUNTS {
                gone = budget::least_extra(target);
            }
            *target = value;
        }
        Some(gone)
    }

    /// `unwrap_or` of the two values on the stack, without a call.
    pub(super) fn unwrap_or(&mut self, unwrap: &Unwrap) -> bool {
        if self.frames.len() > self.limit as usize {
            return false;
        }
        let [.., Value::Struct { shape, .. }, _] = &self.stack[..] else {
            return false;
        };
        let holds = match shape.name.as_str() {
            "Option.Some" | "Result.Ok" => true,
            "Option.None" | "Result.Err" => false,
            _ => return false,
        };
        let (Some(fallback), Some(Value::Struct { mut fields, .. })) =
            (self.stack.pop(), self.stack.pop())
        else {
            return false;
        };
        let (value, span) = match fields.pop() {
            Some(value) if holds => (value, unwrap.returns.0),
            _ => (fallback, unwrap.returns.1),
        };
        self.note_return(span);
        self.stack.push(value);
        true
    }

    /// Whether the amount on top of the stack is in the currency its type
    /// names; the op says so when it is not.
    pub(super) fn in_currency(&self, code: &'static str, each: bool) -> bool {
        matches!(self.stack.last(), Some(Value::Money(m)) if !each && m.is_in(code))
            || self.assert_currency(code, each, Span::point(1, 1)).is_ok()
    }
}
