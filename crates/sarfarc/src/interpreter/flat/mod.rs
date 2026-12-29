//! Numbers in registers (v0.89).
//!
//! The ops keep every value in a list, with its kind beside it, and a call
//! makes a frame and a scope. Code that is run often and works on `int`s,
//! `bool`s, and `float`s needs none of that. This module compiles such code,
//! while the program runs, to instructions over a flat file of 8-byte
//! registers ([`Ins`]):
//!
//! - a **region** is a loop of a running function, or a whole function that was
//!   just called. Its plain variables move to registers when it is entered.
//!   Texts, arrays, and everything else stay where they were, and ops that
//!   work on those run as they always do ([`Ins::Ops`]), or have an
//!   instruction of their own, such as one that reads an element of an array;
//! - a **leaf** is a function, or a closure, called from a region or another
//!   leaf, all of whose variables are plain. Its frame is a place in the
//!   register file and an entry in a list of returns.
//!
//! Nothing here reports an error, meets a limit, or knows a rule of the
//! language that the ops do not. An instruction that cannot do its work (an
//! overflow, a division by zero, an index out of bounds, a value of another
//! kind, a call too deep) changes nothing and **leaves**: every variable,
//! scope, loop, frame, and operand is put where the ops would have it at that
//! op ([`Vm::restore`]), and the ops go on from there. For that, each
//! instruction has a [`Point`]: the op it stands for and what was where before
//! that op. An op that is not known here is an instruction that always leaves.
//!
//! What kind a variable is comes from the type checker
//! ([`super::CompiledFn::kinds`]) or, in a generic function, from the values
//! there when the code is compiled. Both are only a guess for this module,
//! which looks at the kind of each value it takes into a register.

mod amount;
mod build;
mod run;

pub(super) use build::effect;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::budget::{self, BINDING_BYTES, BLOCK_BYTES, SLOT_BYTES, VALUE_BYTES};
use super::ops::{Loop, Op};
use super::reads::FieldAt;
use super::slots::{table_room, Scope, Slot};
use super::value::{Fields, Shape, Steps, Value};
use super::{CompiledFn, Frame, Loops, Vm};
use crate::ast::{BinOp, Type};
use crate::date::Date;
use crate::decimal::Rounding;
use crate::span::Span;

/// A kind of value that fits in a register.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Kind {
    Int,
    Bool,
    Float,
    /// A `decimal` and an amount of money that are not too large, and a day
    /// (v0.93): see [`amount`].
    Decimal,
    Money,
    Date,
    /// A variant of an enum whose variants all have no fields (v0.93), by its
    /// position in [`Vm::tags`].
    Tag,
    /// The empty tuple, which a function returns that returns nothing.
    Nothing,
}

impl Kind {
    /// `tags`: the enums whose variants all have no fields.
    pub(super) fn of(ty: &Type, tags: &HashSet<String>) -> Option<Kind> {
        Some(match ty {
            Type::Int => Kind::Int,
            Type::Bool => Kind::Bool,
            Type::Float => Kind::Float,
            Type::Decimal => Kind::Decimal,
            Type::Money(_) => Kind::Money,
            Type::Date => Kind::Date,
            Type::Enum(name, _) | Type::Named(name, _) if tags.contains(name) => Kind::Tag,
            ty if ty.is_nothing() => Kind::Nothing,
            _ => return None,
        })
    }

    /// The register of a value of this kind.
    #[inline(always)]
    pub(super) fn cell(self, value: &Value) -> Option<i64> {
        Some(match (self, value) {
            (Kind::Int, Value::Int(n)) => *n,
            (Kind::Bool, Value::Bool(b)) => i64::from(*b),
            (Kind::Float, Value::Float(x)) => x.to_bits() as i64,
            (Kind::Decimal, Value::Decimal(d)) => amount::of_dec(*d)?,
            (Kind::Money, Value::Money(m)) => amount::of_money(*m)?,
            (Kind::Date, Value::Date(d)) => d.ordinal(),
            (Kind::Tag, Value::Struct { shape, fields }) if fields.is_empty() => {
                i64::from(shape.tag?)
            }
            _ => return None,
        })
    }

    fn of_value(value: &Value) -> Option<Kind> {
        Some(match value {
            Value::Int(_) => Kind::Int,
            Value::Bool(_) => Kind::Bool,
            Value::Float(_) => Kind::Float,
            Value::Decimal(_) => Kind::Decimal,
            Value::Money(_) => Kind::Money,
            Value::Date(_) => Kind::Date,
            Value::Struct { shape, .. } if shape.tag.is_some() => Kind::Tag,
            _ => return None,
        })
    }
}

/// A register, counted from where the running function's begin. There are at
/// most [`WINDOW`], so that no use of one needs a check.
type Reg = u8;
/// The registers a function sees. Each function's begin where the last
/// ones of its caller are, so the arguments are in place.
const WINDOW: usize = 256;

/// One instruction. The first register is where the result goes. `to` is
/// where to go on: a position in the code, once it is all made.
#[derive(Clone, Copy, Debug)]
enum Ins {
    Int(Reg, i32),
    /// An `int` or a `float` of any size, by its position in [`Flat::wide`].
    Wide(Reg, u32),
    Mov(Reg, Reg),
    Add(Reg, Reg, Reg),
    Sub(Reg, Reg, Reg),
    Mul(Reg, Reg, Reg),
    Div(Reg, Reg, Reg),
    Rem(Reg, Reg, Reg),
    AddInt(Reg, Reg, i32),
    MulInt(Reg, Reg, i32),
    /// By a number that is not 0 or -1.
    DivInt(Reg, Reg, i32),
    RemInt(Reg, Reg, i32),
    /// By 2 to that power.
    DivBits(Reg, Reg, u8),
    RemBits(Reg, Reg, u8),
    /// A division whose remainder an audit log records.
    DivWhole(Reg, Reg, Reg),
    Neg(Reg, Reg),
    Abs(Reg, Reg),
    Min(Reg, Reg, Reg),
    Max(Reg, Reg, Reg),
    Not(Reg, Reg),
    /// Whether two registers are in that order.
    Lt(Reg, Reg, Reg),
    Le(Reg, Reg, Reg),
    Eq(Reg, Reg, Reg),
    Ne(Reg, Reg, Reg),
    /// Whether a register compares so with a number.
    TestInt(BinOp, Reg, Reg, i32),
    Float(BinOp, Reg, Reg, Reg),
    NegFloat(Reg, Reg),
    /// `decimal` and `money` (v0.93, see [`amount`]). `Calc` is what is seldom
    /// used, of one or two registers.
    DecAdd(Reg, Reg, Reg),
    DecSub(Reg, Reg, Reg),
    DecMul(Reg, Reg, Reg),
    DecTest(BinOp, Reg, Reg, Reg),
    IfDec(BinOp, Reg, Reg, u32),
    MoneyAdd(Reg, Reg, Reg),
    MoneySub(Reg, Reg, Reg),
    /// An amount times an `int`.
    MoneyTimes(Reg, Reg, Reg),
    MoneyTest(BinOp, Reg, Reg, Reg),
    IfMoney(BinOp, Reg, Reg, u32),
    /// An amount times a `decimal`, rounded.
    MoneyMul(Rounding, Reg, Reg, Reg),
    /// A `decimal` as an amount in a currency, by its place in the table.
    MoneyOf(Option<Rounding>, Reg, Reg, u8),
    /// The number of an amount, and an `int` as a `decimal`.
    Amount(Reg, Reg),
    DecOfInt(Reg, Reg),
    /// Round to that many places.
    DecRound(Rounding, Reg, Reg, u8),
    Calc(Calc, Reg, Reg, Reg),
    /// The same with a number of places, or a third register, and a rounding.
    CalcRound(CalcRound, Rounding, Reg, Reg, Reg, u8),
    /// Leave unless the amount is in the currency at that place.
    Currency(Reg, u8),
    /// A plain value inside the variable (v0.93), by the position of its path
    /// in [`Flat::paths`]; and one inside the element at an index.
    Part(Kind, Reg, u8, u16),
    PartAt(Kind, Reg, u8, Reg, u16),
    /// The same in a run that counts, where the ops copy the whole variable:
    /// that is charged.
    PartWhole(Kind, Reg, u8, u16),
    SetPart(Kind, u8, Reg, u16),
    SetPartAt(Kind, u8, Reg, Reg, u16),
    /// Jump unless a part of the variable is the variant at that position in
    /// [`Flat::variants`]; the second as [`Ins::PartWhole`].
    IfNotVariant(u8, u16, u32),
    IfNotVariantWhole(u8, u16, u32),
    /// Make a struct or a variant, by its position in [`Flat::makes`].
    Make(u32),
    /// The value of the `Some` or the `Ok` on the operand stack takes its
    /// place there.
    Try,
    Jump(u32),
    /// A jump back, to the start of a loop.
    Again(u32),
    If(Reg, u32),
    IfNot(Reg, u32),
    IfLt(Reg, Reg, u32),
    IfLe(Reg, Reg, u32),
    IfEq(Reg, Reg, u32),
    IfNe(Reg, Reg, u32),
    IfLtInt(Reg, i16, u32),
    IfLeInt(Reg, i16, u32),
    IfGtInt(Reg, i16, u32),
    IfGeInt(Reg, i16, u32),
    IfEqInt(Reg, i16, u32),
    IfNeInt(Reg, i16, u32),
    /// The start of a `for` over the numbers from the first register up to
    /// the one after it, and to `to` when there are none. Without that last
    /// number it becomes the one before.
    Range(Reg, u32),
    RangeBelow(Reg, u32),
    /// The next number, into the loop's register and the variable's.
    Next(Reg, Reg, u32),
    /// The start of a `repeat`, and its next turn.
    Repeat(Reg, Reg, u32),
    Repeated(Reg, u32),
    /// Call a leaf, whose registers begin there: by its number, until all the
    /// code is made, and then by where its code begins.
    CallLeaf(Reg, u32),
    Call(Reg, u32),
    /// The same in a run that counts, by its position in [`Flat::crossings`].
    CallCounted(u32),
    /// Call a function in a frame of its own (v0.93), by its position in
    /// [`Flat::entering`]: its variables that are not plain are in their
    /// places, as in a region.
    CallFramed(u32),
    /// Return from it: a register, or what is on the operand stack.
    Back(Kind, Reg, u32),
    BackTop(u32),
    /// Return, by the `return` at that position in [`Flat::returns`], or by
    /// one of the prelude, which passes on what another returned.
    Return(Reg, u32),
    ReturnOn(Reg, u32),
    /// Return from the region's function: a register, or what is on the
    /// operand stack.
    ReturnOut(Kind, Reg, u32),
    ReturnTop(u32),
    /// Leave: the ops go on here.
    Leave,
    /// Leave for one op, or the call it makes: the region goes on after it, by
    /// the position of the door in [`Flat::doors`] (v0.93).
    LeaveFor(u32),
    /// The `return` at that position in [`Flat::returns`] ran, in a leaf
    /// whose code is in its caller's.
    Note(u32),
    /// In a run that counts: the frame has room for that many loops, or its
    /// list grows; and the variable may be lent for what a loan is taken to
    /// hold ([`LOAN`]).
    Room(u32),
    Lendable(u8),

    // The rest is only in regions. A variable there is named by its position
    // in the frame.
    /// Run ops as they are, by their position in [`Flat::groups`].
    Ops(u32),
    /// One of them that reads its arguments where they are
    /// (`super::reads::Read`), by its position in [`Flat::groups`].
    Read(u32),
    /// The same for one that makes a plain value.
    ReadPlain(Kind, Reg, u32),
    /// Put a text on the operand stack, by its position in [`Flat::texts`];
    /// add one to the text there, or a plain value, or the value above it.
    Text(u32),
    AddText(u32),
    AddPlain(Kind, Reg),
    AddTop,
    /// Show a plain variable to the ops, by its position in
    /// [`Flat::shown`].
    Show(u32),
    /// A variable read by an op or lent, which holds a plain value.
    Get(Kind, Reg, u8),
    /// Put a variable's value on the operand stack: moved, or a copy of it,
    /// or a loan.
    Move(u8),
    Copy(u8),
    Lend(u8),
    /// Take the value off the operand stack.
    Take(Kind, Reg),
    /// Put a value on it, below that many others.
    Put(Kind, Reg, u8),
    Drop,
    /// Leave when the value on top of it is a loan (v0.93).
    Owned,
    /// Bind what is on the operand stack to a variable, by its position
    /// in [`Flat::shown`].
    Bind(u32),
    /// Assign it, or a register, to a variable or what it lends.
    Assign(u8),
    AssignPlain(Kind, u8, Reg),
    /// Drop the variables from that one on.
    Clear(u8),
    /// The length of an array or a text.
    Len(Reg, u8),
    /// Read, write, and add an element of an array.
    Element(Kind, Reg, u8, Reg),
    SetElement(Kind, u8, Reg, Reg),
    Push(Kind, u8, Reg),
    PushTop(u8),
    /// With a number as the key: the value in a map, or that of the last
    /// register; whether a map or a set has it; insert it.
    GetOr(Kind, Reg, u8, Reg, Reg),
    Has(Reg, u8, Reg),
    InsertKey(Kind, u8, Reg, Reg),
    InsertItem(Reg, u8, Reg),
    /// With the text of a variable as the key: the value in a map, or that of
    /// the last register.
    GetOrText(Kind, Reg, u8, u8, Reg),
    /// Insert what is on the operand stack: a key, for a plain value; or a
    /// value, for the key in a register or, with [`NONE`], below it.
    InsertAt(Kind, u8, Reg),
    InsertTop(u8, Reg),
    /// Make an array or a tuple of what is on the operand stack.
    Array(u32),
    Tuple(u32),
    /// Start a `for` over a place, by the position of its walk, or over the
    /// array on the operand stack, by its position in [`Flat::loops`].
    Walk(u32, u16),
    Over(u32),
    /// Bind the variables of its next turn: the value and, unless it is
    /// [`NONE`], the index. Then the same for a value that is not plain, by
    /// its position in [`Flat::shown`].
    Turn(Kind, Reg, Reg),
    TurnOther(Reg, u32),
    /// The same for an element that nothing moves out of its variable: it is
    /// lent, and the loan is used again from turn to turn (v0.93).
    TurnLent(Reg, u32),
    NextTurn(u32),
    /// Both in one: the next turn of a loop, with its value and index.
    Step(Kind, Reg, Reg, u32),
    EndLoop,
}

const _: () = assert!(std::mem::size_of::<Ins>() == 8);

/// See [`Ins::CallFramed`].
struct Entering {
    unit: u32,
    /// Where its registers begin, and its variables, in the caller's.
    base: Reg,
    slots: usize,
    /// The arguments that go to its variables: the position and the name of
    /// each, and how many of them are on the operand stack.
    args: Vec<(u8, u32, Arg)>,
    stacked: usize,
    span: Span,
    /// Where the caller goes on when the function returned to the ops.
    door: u32,
    /// The scopes and the operands that the caller has then.
    scopes: usize,
    stack: usize,
}

#[derive(Clone, Copy)]
enum Arg {
    Plain(Source),
    /// A loan of a variable of the caller.
    Loan(u8),
}

/// See [`Ins::IfNotVariant`].
struct VariantOf {
    path: u16,
    shape: Rc<Shape>,
}

/// See [`Ins::Make`]: where each field comes from, and how many of them from
/// the operand stack, in the order they lie there.
struct MakeOf {
    shape: Rc<Shape>,
    sources: Vec<Source>,
    stacked: usize,
}

#[derive(Clone, Copy)]
enum Source {
    Stack,
    Reg(Kind, Reg),
    Cell(Kind, i64),
}

/// See [`Ins::Calc`].
#[derive(Clone, Copy, PartialEq, Debug)]
enum Calc {
    DecDiv,
    DecRem,
    DecNeg,
    DecAbs,
    DecMin,
    DecMax,
    MoneyNeg,
    MoneyAbs,
    MoneyMin,
    MoneyMax,
    /// -1, 0, or 1, of a `decimal` and of an amount.
    DecSign,
    MoneySign,
    /// The days from one day to another, and a day so many days later.
    Days,
    AddDays,
    Year,
    Month,
    Day,
    Weekday,
}

/// See [`Ins::CalcRound`].
#[derive(Clone, Copy, PartialEq, Debug)]
enum CalcRound {
    DecMul,
    DecDiv,
    MoneyDiv,
    MoneyRound,
    /// The last register is the third argument.
    Prorate,
}

/// What an instruction costs in steps, in a run that counts them: those of the
/// ops since the one before it, its own with them, and its own alone, which it
/// gives back when it leaves.
#[derive(Clone, Copy, Default, Debug)]
struct Cost {
    all: u16,
    own: u16,
}

/// What a call of a leaf needs in a run that counts.
struct Crossing {
    to: u32,
    base: Reg,
    /// The scopes and the operands that the caller has there.
    scopes: usize,
    stack: usize,
    needs: Needs,
}

/// The most that a frame, with those of the leaves whose code is in it, takes
/// at any of its points: bytes, as the memory model counts them, and places in
/// the lists of frames, scopes, and operands, which must not grow here.
#[derive(Clone, Copy, Default, Debug)]
struct Needs {
    bytes: u64,
    frames: usize,
    scopes: usize,
    stack: usize,
}

impl Needs {
    fn max(self, other: Needs) -> Needs {
        Needs {
            bytes: self.bytes.max(other.bytes),
            frames: self.frames.max(other.frames),
            scopes: self.scopes.max(other.scopes),
            stack: self.stack.max(other.stack),
        }
    }
}

/// What a loan that was not made yet may hold, at the most, for the memory
/// model: the name of a variable of at most [`LOAN_NAME`] bytes and no path.
const LOAN: u64 = LOAN_NAME as u64 + 32;
const LOAN_NAME: usize = 64;

/// No register.
const NONE: Reg = Reg::MAX;

/// Where a value that the ops would have on the operand stack is.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Entry {
    /// There.
    Real,
    Const(Kind, i64),
    Reg(Kind, Reg),
    /// A comparison not made yet.
    Test(Test),
    /// A copy of a variable, or a loan of it, not made yet.
    Copy(u8),
    Loan(u8),
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Test {
    op: BinOp,
    kind: Kind,
    a: Operand,
    b: Operand,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Operand {
    Reg(Reg),
    Const(i64),
}

/// A variable, and the register of a plain one: that of its position, except
/// for an argument of a leaf whose code is in its caller's.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Local {
    name: u32,
    mutable: bool,
    plain: Option<Kind>,
    reg: Reg,
    /// The currency that the amount in it is known to be in, by its place in
    /// the table (v0.93).
    currency: Option<u8>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Turns {
    /// In `Vm::loops`.
    Real,
    /// Over numbers, in this register and the one after it.
    Range(Reg, super::slots::Var),
    Repeat(Reg),
}

/// What a frame looks like before an op.
#[derive(Clone, PartialEq, Debug, Default)]
struct State {
    locals: Vec<Local>,
    /// Where the variables of each scope begin, and how many it has.
    scopes: Vec<(u32, u32)>,
    stack: Vec<Entry>,
    loops: Vec<Turns>,
    /// The clauses of contracts being checked: the ops that began them.
    checking: Vec<u32>,
}

/// Where the ops go on when an instruction leaves.
#[derive(Debug)]
struct Point {
    func: u32,
    ip: u32,
    /// For a call: how many operands the frame gives to it.
    gives: u8,
    state: State,
    /// In a leaf whose code is in its caller's: the point of the call.
    inside: Option<u32>,
}

/// Ops that a region runs as they are.
#[derive(Debug)]
struct Group {
    from: u32,
    until: u32,
    /// The path that is all of them, for [`Ins::Read`].
    read: u32,
    /// Where one of them may jump: an op, and the instruction for it.
    jumps: Vec<(u32, u32)>,
    /// What was where when the first one ran.
    point: Point,
}

/// A plain variable as the ops see it, or one that a value is bound to.
#[derive(Clone, Copy, Debug)]
struct Shown {
    at: u8,
    kind: Kind,
    local: Local,
}

/// Something that must hold for a region to be entered, besides the kinds of
/// its variables: the variable is a function value of that function, and the
/// plain values it captured go to the registers from there on.
#[derive(Clone, PartialEq, Debug)]
struct Captured {
    at: u8,
    func: u32,
    kinds: Vec<Kind>,
    first: Reg,
}

/// A region or a leaf.
#[derive(Default)]
struct Unit {
    /// Where its code begins and, once it is made, ends.
    start: u32,
    end: u32,
    /// How deep calls nest whose code is in it.
    nested: usize,
    /// Whether it works on registers only.
    plain: bool,
    /// For a leaf: whether it is called in a frame of its own; and for each
    /// parameter the kind that it takes in a register, if it does, and the
    /// currency that it takes an amount to be in.
    framed: bool,
    func: u32,
    params: Vec<(Option<Kind>, Option<u8>)>,
    needs: Needs,
    /// For a region: where it is entered at first, in [`Flat::doors`].
    door: u32,
    closures: Vec<Captured>,
    /// What a leaf returns: `None` for a value on the operand stack, or one
    /// that is not known yet.
    gives: Option<Kind>,
    /// How often it left without an error, and the calls and turns of loops
    /// it ran.
    left: u32,
    turns: u64,
    /// How often it was given a rest, and how many more times it is not entered
    /// after an op that it left for.
    rests: u32,
    skips: u32,
    /// The head of a region, or [`NO_HEAD`].
    head: u32,
}

/// Where a region is entered: at its head, or after an op that it left for
/// (v0.93).
struct Door {
    unit: u32,
    /// The op, and the instruction for it.
    ip: u32,
    start: u32,
    /// What it expects of the frame, and what that takes in the memory model.
    state: State,
    bytes: u64,
}

/// A call of a leaf that is running: the instruction, and where the
/// caller's registers begin.
#[derive(Clone, Copy)]
struct Called {
    pc: u32,
    base: u32,
}

/// The start of a loop, or of a function.
#[derive(Clone, Copy)]
pub(super) struct Head {
    pub(super) func: u32,
    pub(super) ip: u32,
}

/// The code of this module, made while the program runs, and its registers.
#[derive(Default)]
pub(super) struct Flat {
    /// The instructions of every region and leaf, one after the other.
    code: Vec<Ins>,
    /// The position in `points` of each, and what it costs.
    at: Vec<u32>,
    costs: Vec<Cost>,
    /// The most steps that instructions run without a jump back or a call
    /// between them: those of all of them.
    longest: u64,
    crossings: Vec<Crossing>,
    points: Vec<Point>,
    groups: Vec<Group>,
    wide: Vec<i64>,
    texts: Vec<String>,
    shown: Vec<Shown>,
    /// The variables of the `for` loops over arrays: value and index; and how
    /// many loops the frame has then, those in registers too.
    loops: Vec<(super::slots::Var, Option<super::slots::Var>, u32)>,
    paths: Vec<Vec<FieldAt>>,
    variants: Vec<VariantOf>,
    makes: Vec<MakeOf>,
    entering: Vec<Entering>,
    units: Vec<Unit>,
    doors: Vec<Door>,
    facts: HashMap<u32, Rc<build::Facts>>,
    /// How many bytes code may still take, about: [`ROOM`] at first, and
    /// [`OP_ROOM`] for each op of the program. With none left nothing more is
    /// compiled.
    room: usize,
    /// How many leaves are being compiled, each for a call in the one before.
    making: usize,
    /// The regions of each head.
    regions: HashMap<u32, Vec<u32>>,
    /// The leaves by function and the kinds of their arguments. `None` for
    /// one that cannot be made.
    leaves: HashMap<(u32, Vec<Option<Kind>>), Option<u32>>,
    returns: Vec<Span>,
    regs: Vec<i64>,
    calls: Vec<Called>,
    /// Whether some function has `ensures` clauses: then the last `return`
    /// that ran is told apart.
    ensures: bool,
}

/// What a run must know of the whole program: found once, since a program may
/// have very many tests, and each is a run.
pub(super) struct Whole {
    ensures: bool,
    room: usize,
}

impl Whole {
    pub(super) fn of(funcs: &[CompiledFn]) -> Whole {
        let ops: usize = funcs.iter().map(|func| func.code.len()).sum();
        Whole {
            ensures: funcs.iter().any(|func| func.ensures.is_some()),
            room: ROOM + OP_ROOM * ops,
        }
    }
}

impl Flat {
    pub(super) fn new(whole: &Whole) -> Flat {
        Flat {
            ensures: whole.ensures,
            room: whole.room,
            ..Flat::default()
        }
    }
}

/// How often a head is passed before its code is compiled. With `--cfg
/// sarfar_eager` it is compiled nearly at once, so that every test tries it.
const COLD: u32 = if cfg!(sarfar_eager) { 2 } else { 40 };
/// [`Vm::heat`] of a head whose code is compiled, and of one whose is not and
/// will not be.
const HOT: u32 = 1;
const NEVER: u32 = 0;
/// No head: a leaf, which was entered after an op that it left for.
const NO_HEAD: u32 = u32::MAX;
/// The regions a head may have: one for each kind of its variables that it
/// met.
const REGIONS: usize = 4;
/// What compiled code may take, besides so much for each op of the program.
/// No limit of a run counts it, and a loop is compiled once for itself and once
/// for each loop around it, so a small program could ask for a lot.
const ROOM: usize = 8 << 20;
const OP_ROOM: usize = 2048;
/// How deep calls may nest whose code is in their caller's. A region is not
/// entered, and a leaf not called, with fewer calls left than this, so none of
/// those can be one too many.
const NESTED: usize = 8;

/// What a function that was called with a frame has, while the frames around it
/// are put back.
struct Aside {
    frame: Frame,
    stack: Vec<Value>,
    loops: Vec<Loop>,
    slots: Vec<Slot>,
}

/// Whether a region can be entered.
enum Fit {
    Now,
    /// Too near a limit, or without room in a list, which would count.
    Later,
    /// The variables are not what it expects.
    Other,
}

pub(super) fn heat(heads: usize) -> Vec<u32> {
    vec![HOT + COLD; heads]
}

impl<'a> Vm<'a> {
    /// Pass a head: whether to try its region.
    #[inline(always)]
    pub(super) fn warm(&mut self, head: u32) -> bool {
        match self.heat.get_mut(head as usize) {
            Some(heat) if *heat > HOT => {
                *heat -= 1;
                *heat == HOT
            }
            Some(heat) => *heat == HOT,
            None => false,
        }
    }

    /// Run the region of the head `head`, where the running frame is. When
    /// nothing was run, nothing has changed and the answer is `false`.
    #[inline(never)]
    pub(super) fn run_flat(&mut self, head: u32) -> bool {
        let Some(mut flat) = self.flat.take() else {
            return false;
        };
        let entered = self.enter_region(&mut flat, head);
        self.flat = Some(flat);
        entered
    }

    fn enter_region(&mut self, flat: &mut Flat, head: u32) -> bool {
        let found = flat.regions.get(&head).map_or(0, Vec::len);
        let mut later = false;
        for at in 0..found {
            let unit = flat.regions[&head][at];
            let door = flat.units[unit as usize].door;
            match self.load_region(flat, door) {
                Fit::Now => {
                    flat.units[unit as usize].skips = 0;
                    self.run_region(flat, door);
                    return true;
                }
                Fit::Later => later = true,
                Fit::Other => {}
            }
        }
        if later {
            return false;
        }
        if found >= REGIONS {
            self.heat[head as usize] = NEVER;
            return false;
        }
        let Some(unit) = build::region(self, flat, self.heads[head as usize]) else {
            self.heat[head as usize] = NEVER;
            return false;
        };
        flat.units[unit as usize].head = head;
        flat.regions.entry(head).or_default().push(unit);
        let door = flat.units[unit as usize].door;
        match self.load_region(flat, door) {
            Fit::Now => {
                self.run_region(flat, door);
                true
            }
            Fit::Later => false,
            Fit::Other => {
                self.heat[head as usize] = NEVER;
                false
            }
        }
    }

    /// The running frame was left by a region for one op: run that op, unless
    /// it is one that makes a call, and enter the region again after it. When
    /// nothing was run, nothing has changed and the answer is `false`.
    #[inline(never)]
    pub(super) fn come_back<const COUNTS: bool>(&mut self) -> bool {
        let Some(frame) = self.frames.last() else {
            return false;
        };
        let (id, ip) = (frame.again, frame.ip);
        let Some(mut flat) = self.flat.take() else {
            return false;
        };
        let mut went = false;
        if let Some(door) = flat.doors.get(id as usize - 1) {
            let skips = &mut flat.units[door.unit as usize].skips;
            if *skips > 0 {
                *skips -= 1;
                if let Some(frame) = self.frames.last_mut() {
                    frame.again = 0;
                }
                self.flat = Some(flat);
                return false;
            }
            let next = door.ip as usize;
            let mut at = ip;
            if ip + 1 == next {
                let code = &self.funcs[frame.func].code;
                if matches!(code.get(ip), Some(Op::Call { .. } | Op::CallValue { .. })) {
                    self.flat = Some(flat);
                    return false;
                }
                at = self.run_part::<COUNTS>(ip, next);
                went = at != ip;
            }
            // An op that must run, and then it is looked at again.
            if at != ip || at == next {
                if let Some(frame) = self.frames.last_mut() {
                    frame.again = 0;
                }
                if at == next && matches!(self.load_region(&mut flat, id - 1), Fit::Now) {
                    self.run_region(&mut flat, id - 1);
                    went = true;
                }
            } else if ip + 1 != next {
                // It went on some other way.
                if let Some(frame) = self.frames.last_mut() {
                    frame.again = 0;
                }
            }
        }
        self.flat = Some(flat);
        went
    }

    /// What the variables, scopes, and loops of `state` take in the memory
    /// model, besides what the values that are not plain hold, and loans that
    /// were not made yet at the most.
    fn state_bytes(&self, state: &State) -> u64 {
        let name = |name: u32| self.var_names[name as usize].len() as u64;
        let scopes = state.scopes.iter();
        let scopes = scopes.map(|(_, bound)| table_room(*bound as usize) as u64 * SLOT_BYTES);
        let locals = state.locals.iter();
        let locals = locals.map(|local| VALUE_BYTES + BINDING_BYTES + name(local.name));
        let loops = state.loops.iter().map(|turns| match turns {
            Turns::Range(_, var) if name(var.name) > 0 => name(var.name) + BLOCK_BYTES,
            _ => 0,
        });
        let loans = state.stack.iter();
        let loans = loans.map(|entry| match entry {
            Entry::Loan(_) => LOAN,
            _ => 0,
        });
        scopes.sum::<u64>() + locals.sum::<u64>() + loops.sum::<u64>() + loans.sum::<u64>()
    }

    /// Bring the plain variables of the running frame into registers, and
    /// the operands and loops that the region has there, if they are what it
    /// expects at the door.
    fn load_region(&mut self, flat: &mut Flat, door: u32) -> Fit {
        let Flat {
            units,
            doors,
            regs,
            longest,
            ..
        } = flat;
        let longest = *longest;
        let door = &doors[door as usize];
        let unit = &units[door.unit as usize];
        let state = &door.state;
        let Some(frame) = self.frames.last() else {
            return Fit::Other;
        };
        let base = frame.base;
        if self.frames.len() + NESTED > self.limit as usize {
            return Fit::Later;
        }
        if self.slots.len() - base != state.locals.len()
            || self.scopes.len() - frame.scope_base != state.scopes.len()
            || self.stack.len() - frame.stack_base != state.stack.len()
            || self.loops.len() - frame.loops.base as usize != state.loops.len()
        {
            return Fit::Other;
        }
        // Before the variables are looked at: this may be so at every turn.
        if self.metered() {
            // With less left, the ops find out where to stop, and they make
            // room in the lists, which counts.
            let near = self.steps + 2 * longest >= self.max_steps;
            let needs = &unit.needs;
            let room = !self.budget.on
                || self.frames.len() + needs.frames <= self.frames.capacity()
                    && frame.scope_base + needs.scopes <= self.scopes.capacity()
                    && frame.stack_base + needs.stack <= self.stack.capacity()
                    && !self.budget.due(needs.bytes - door.bytes.min(needs.bytes));
            if near || !room {
                return Fit::Later;
            }
        }
        if regs.len() < WINDOW {
            regs.resize(WINDOW, 0);
        }
        for (slot, local) in self.slots[base..].iter().zip(&state.locals) {
            let Some(kind) = local.plain else { continue };
            match slot.value.as_ref().and_then(|value| kind.cell(value)) {
                // An amount in the currency that the code takes it to be in.
                Some(cell)
                    if local
                        .currency
                        .is_none_or(|code| code == amount::currency_of(cell)) =>
                {
                    regs[local.reg as usize] = cell
                }
                _ => return Fit::Other,
            }
        }
        for closure in &unit.closures {
            let Some(Slot {
                value: Some(Value::Func(found)),
                ..
            }) = self.slots.get(base + closure.at as usize)
            else {
                return Fit::Other;
            };
            if found.func != closure.func as usize || found.captured.len() != closure.kinds.len() {
                return Fit::Other;
            }
            let first = closure.first as usize;
            for (i, (value, kind)) in found.captured.iter().zip(&closure.kinds).enumerate() {
                match kind.cell(value) {
                    Some(cell) => regs[first + i] = cell,
                    None => return Fit::Other,
                }
            }
        }
        let loops = frame.loops.base as usize;
        let mut moved = false;
        for (turns, state) in state.loops.iter().zip(&self.loops[loops..]) {
            match (turns, state) {
                (Turns::Real, _) => continue,
                (
                    Turns::Range(reg, _),
                    Loop::Range {
                        current,
                        last,
                        step: 1,
                        ..
                    },
                ) => {
                    regs[*reg as usize] = *current;
                    regs[*reg as usize + 1] = *last;
                }
                (Turns::Repeat(reg), Loop::Repeat { left }) => regs[*reg as usize] = *left,
                _ => return Fit::Other,
            }
            moved = true;
        }
        // Operands, the last thing that may not fit.
        let stack_base = frame.stack_base;
        let mut taken = false;
        for (entry, value) in state.stack.iter().zip(&self.stack[stack_base..]) {
            match *entry {
                Entry::Real => continue,
                Entry::Reg(kind, reg) => match kind.cell(value) {
                    Some(cell) => regs[reg as usize] = cell,
                    None => return Fit::Other,
                },
                // What was put off is again: nothing it reads has changed.
                Entry::Const(..) | Entry::Test(_) | Entry::Copy(_) | Entry::Loan(_) => {}
            }
            taken = true;
        }
        if state.checking.len() > self.checking.len() {
            return Fit::Other;
        }
        // From here on they are the region's.
        if moved {
            let mut turns = state.loops.iter();
            let real = self.loops.split_off(loops).into_iter();
            self.loops
                .extend(real.filter(|_| turns.next() == Some(&Turns::Real)));
        }
        if taken {
            let first = state.stack.iter().position(|entry| *entry != Entry::Real);
            let first = first.unwrap_or(0);
            let mut entries = state.stack[first..].iter();
            let mut rest = self.stack.split_off(stack_base + first);
            for value in rest.drain(..) {
                match entries.next() {
                    Some(Entry::Real) | None => self.stack.push(value),
                    Some(entry) => {
                        if self.budget.on {
                            // It is again what it may hold at the most.
                            if matches!(entry, Entry::Loan(_)) {
                                self.budget.add(LOAN);
                            }
                            self.budget.free(budget::least_extra(&value));
                        }
                    }
                }
            }
        }
        let checking = self.checking.len() - state.checking.len();
        self.checking.truncate(checking);
        Fit::Now
    }

    /// The value in a register.
    #[inline(always)]
    fn plain_value(&mut self, kind: Kind, cell: i64) -> Value {
        match kind {
            Kind::Int => Value::Int(cell),
            Kind::Bool => Value::Bool(cell != 0),
            Kind::Float => Value::Float(f64::from_bits(cell as u64)),
            Kind::Decimal => Value::Decimal(amount::dec(cell)),
            Kind::Money => Value::Money(amount::money(cell)),
            Kind::Date => match Date::from_ordinal(cell) {
                Ok(date) => Value::Date(date),
                Err(_) => Value::Bool(false),
            },
            Kind::Tag => match self.tags.get(cell as usize) {
                Some(shape) => Value::Struct {
                    shape: Rc::clone(shape),
                    fields: Fields(Vec::new()),
                },
                None => Value::Bool(false),
            },
            Kind::Nothing => Value::Struct {
                shape: self.tuple_shape(0),
                fields: Fields(Vec::new()),
            },
        }
    }

    /// The value of a variable of the running frame, or the one it lends.
    #[inline(always)]
    fn value_behind(&self, at: usize) -> Option<&Value> {
        match self.slots.get(self.base + at)?.value.as_ref()? {
            Value::Ref { slot, path, .. } => self.value_at(*slot, path),
            value => Some(value),
        }
    }

    /// A loan of a variable of the running frame, or the loan it holds.
    /// `shares`: in a run that counts nothing, its path is not copied.
    fn loan_of(&self, at: usize, shares: bool) -> Value {
        match self.slots.get(self.base + at) {
            Some(Slot {
                value: Some(Value::Ref { slot, name, path }),
                ..
            }) => Value::Ref {
                slot: *slot,
                name: name.clone(),
                path: if shares { path.shared() } else { path.clone() },
            },
            slot => Value::Ref {
                slot: self.base + at,
                name: self.var_names[slot.map_or(0, |slot| slot.name) as usize].clone(),
                path: Steps::default(),
            },
        }
    }

    /// Put everything where the ops would have it, so that they go on at
    /// `last`: the frames of the calls that are running, and the one that is
    /// left at that point, with its registers from `base` on. The region's is
    /// there.
    fn restore(&mut self, flat: &Flat, last: (&Point, usize), base: usize) {
        // What functions with a frame have is set aside, so that what the
        // frames around them have goes below it.
        let framed = |call: &Called| matches!(flat.code[call.pc as usize], Ins::CallFramed(_));
        let mut aside = Vec::new();
        for _ in 0..flat.calls.iter().filter(|call| framed(call)).count() {
            let Some(frame) = self.frames.pop() else {
                break;
            };
            aside.push(Aside {
                stack: self.stack.split_off(frame.stack_base),
                loops: self.loops.split_off(frame.loops.base as usize),
                slots: self.slots.split_off(frame.base.min(self.slots.len())),
                frame,
            });
        }
        self.base = self.frames.last().map_or(0, |frame| frame.base);
        let mut entered = None;
        for call in &flat.calls {
            let pc = call.pc as usize;
            let point = &flat.points[flat.at[pc] as usize];
            let next = (point.ip as usize + 1, true);
            self.restore_all(flat, (point, next), call.base as usize, entered);
            entered = Some(None);
            if let Ins::CallFramed(id) = flat.code[pc] {
                // Once it returns, this one goes on in its registers.
                if let Some(frame) = self.frames.last_mut() {
                    frame.again = flat.entering[id as usize].door + 1;
                }
                entered = Some(aside.pop());
            }
        }
        let (point, ip) = last;
        self.restore_all(flat, (point, (ip, false)), base, entered);
    }

    /// The frames that a point is in: one, or more when it is in the code of a
    /// leaf in its caller's. The innermost goes on at that op, and `waits` for
    /// a call, or not. `entered`: how the first of them was called.
    fn restore_all(
        &mut self,
        flat: &Flat,
        (point, (ip, waits)): (&Point, (usize, bool)),
        base: usize,
        mut entered: Option<Option<Aside>>,
    ) {
        let mut chain = vec![point];
        while let Some(outer) = chain[chain.len() - 1].inside {
            chain.push(&flat.points[outer as usize]);
        }
        let regs = &flat.regs[base..];
        for (left, point) in chain.iter().enumerate().rev() {
            match entered.take() {
                // The region's own.
                None => {}
                Some(None) => self.restore_call(point.func),
                Some(Some(aside)) => self.restore_frame(aside),
            }
            entered = Some(None);
            let gives = if waits || left > 0 { point.gives } else { 0 };
            if self.budget.on {
                self.budget.add(self.state_bytes(&point.state));
            }
            self.restore_state(point, gives as usize, regs);
            self.set_ip(if left > 0 { point.ip as usize + 1 } else { ip });
        }
    }

    /// The frame of a function that was called with one, above what is there
    /// now.
    fn restore_frame(&mut self, aside: Aside) {
        let Aside {
            mut frame,
            stack,
            loops,
            slots,
        } = aside;
        // Loans of its variables name their places, which are the same.
        debug_assert_eq!(frame.base, self.slots.len());
        frame.scope_base = self.scopes.len();
        frame.stack_base = self.stack.len();
        frame.loops.base = self.loops.len() as u32;
        self.stack.extend(stack);
        self.loops.extend(loops);
        self.slots.extend(slots);
        self.push_frame(frame);
    }

    /// The frame of a call that the running frame has just made.
    fn restore_call(&mut self, func: u32) {
        let span = self.frames.last().and_then(|frame| {
            let code = &self.funcs[frame.func].code;
            code.get(frame.ip.checked_sub(1)?)?.span()
        });
        self.push_frame(Frame {
            func: func as usize,
            ip: 0,
            scope_base: self.scopes.len(),
            base: self.slots.len(),
            stack_base: self.stack.len(),
            loops: Loops::at(self.loops.len()),
            call_span: span,
            kind: None,
            again: 0,
        });
    }

    /// The variables, scopes, loops, and operands of the running frame.
    /// `gives` of the operands went to a call.
    fn restore_state(&mut self, point: &Point, gives: usize, regs: &[i64]) {
        let state = &point.state;
        let Some((scope_base, stack_base, loop_base)) = self
            .frames
            .last()
            .map(|frame| (frame.scope_base, frame.stack_base, frame.loops.base))
        else {
            return;
        };
        // Operands first: a copy that was not made yet reads its variable.
        let kept = &state.stack[..state.stack.len().saturating_sub(gives)];
        if kept.iter().any(|entry| *entry != Entry::Real) {
            let mut real = self.stack.split_off(stack_base).into_iter();
            for entry in kept {
                let value = match *entry {
                    Entry::Real => match real.next() {
                        Some(value) => value,
                        // The ops that ran as they are used it up.
                        None => continue,
                    },
                    Entry::Const(kind, cell) => self.plain_value(kind, cell),
                    Entry::Reg(kind, reg) => self.plain_value(kind, regs[reg as usize]),
                    Entry::Test(test) => Value::Bool(test.holds(regs)),
                    Entry::Copy(at) => self
                        .value_behind(at as usize)
                        .cloned()
                        .unwrap_or(Value::Bool(false)),
                    Entry::Loan(at) => {
                        let loan = self.loan_of(at as usize, false);
                        if self.budget.on {
                            self.budget.free(LOAN);
                            self.budget.add(budget::extra(&loan));
                        }
                        loan
                    }
                };
                self.stack.push(value);
            }
            self.stack.extend(real);
        }
        let base = self.base;
        let count = state.locals.len();
        for (at, local) in state.locals.iter().enumerate() {
            let value = match local.plain {
                Some(kind) => Some(self.plain_value(kind, regs[local.reg as usize])),
                // It is in its place.
                None if base + at < self.slots.len() => continue,
                None => None,
            };
            let slot = Slot {
                value,
                name: local.name,
                mutable: local.mutable,
                bound: true,
            };
            match self.slots.get_mut(base + at) {
                Some(found) => *found = slot,
                None => self.slots.push(slot),
            }
        }
        self.slots.truncate(base + count);
        self.scopes.truncate(scope_base);
        self.scopes
            .extend(state.scopes.iter().map(|&(start, bound)| Scope {
                start: base + start as usize,
                bound: bound as usize,
            }));
        let first = state.loops.iter().position(|turns| *turns != Turns::Real);
        if let Some(first) = first {
            let mut real = self
                .loops
                .split_off((loop_base as usize + first).min(self.loops.len()))
                .into_iter();
            for turns in &state.loops[first..] {
                let turns = match *turns {
                    Turns::Real => real.next(),
                    Turns::Range(reg, var) => Some(Loop::Range {
                        current: regs[reg as usize],
                        last: regs[reg as usize + 1],
                        step: 1,
                        var,
                    }),
                    Turns::Repeat(reg) => Some(Loop::Repeat {
                        left: regs[reg as usize],
                    }),
                };
                self.loops.extend(turns);
            }
        }
        let code = &self.funcs[point.func as usize].code;
        for &ip in &state.checking {
            if let Some(Op::ContractBegin(clause)) = code.get(ip as usize) {
                self.checking.push(clause.clone());
            }
        }
    }
}

impl Test {
    fn holds(&self, regs: &[i64]) -> bool {
        let value = |operand: Operand| match operand {
            Operand::Reg(reg) => regs[reg as usize],
            Operand::Const(cell) => cell,
        };
        let (a, b) = (value(self.a), value(self.b));
        match self.kind {
            Kind::Float => return run::float_test(self.op, a, b),
            Kind::Decimal => return amount::ordered(self.op, amount::dec_cmp(a, b)),
            _ => {}
        }
        match self.op {
            BinOp::Eq => a == b,
            BinOp::NotEq => a != b,
            BinOp::Lt => a < b,
            BinOp::LtEq => a <= b,
            BinOp::Gt => a > b,
            _ => a >= b,
        }
    }
}

/// The kinds that the type checker gave to what the ops of `func` leave.
fn kinds_of(func: &CompiledFn) -> HashMap<u32, Kind> {
    func.kinds.iter().copied().collect()
}
