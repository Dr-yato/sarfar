//! The interpreter's instruction set and its per-frame loop state.

use std::rc::Rc;

use super::slots::Var;
use super::value::{MapKey, Name, Steps, Value};
use crate::ast::*;
use crate::span::Span;

#[derive(Clone)]
pub(super) enum Op {
    Int(i64),
    Float(f64),
    Decimal(crate::decimal::Dec),
    Bool(bool),
    Str(String),
    Load {
        var: Var,
        span: Span,
        /// Take a non-copy slot. A copy or a read leaves the slot filled.
        take: bool,
    },
    Bind {
        var: Var,
        mutable: bool,
    },
    /// `*` or `/` of two decimals (v0.71), with the operands as written,
    /// for the fix of a result that would need more than 18 places
    /// (`SFR-E0100`).
    DecimalArith {
        op: BinOp,
        span: Span,
        operands: std::rc::Rc<(String, String)>,
    },
    /// Run a built-in on its `argc` arguments, which are on the stack. The
    /// count tells the forms of a built-in apart (v0.70):
    /// `round_to(d, places)` and `round_to(d, places, r)`.
    Builtin {
        which: Builtin,
        argc: usize,
        span: Span,
    },
    /// Replace a loan on top of the stack with a copy of what it points at.
    /// Emitted after a call that returns a borrow when the result is read.
    Deref {
        span: Span,
    },
    /// Push a loan of a binding, or of a part of it, for a call argument or a
    /// `&mut` loop. Pops one value per `PathOp::Index`, pushed before it.
    Borrow {
        var: Var,
        path: Vec<PathOp>,
        span: Span,
    },
    Assign {
        var: Var,
        span: Span,
    },
    /// Pop one value per `PathOp::Index` and push a copy of the element or
    /// field at `name` followed by `path`, without copying the rest of the
    /// value (v0.33). Bounds are checked as for `Index`.
    ReadPlace {
        var: Var,
        path: Vec<PathOp>,
        span: Span,
    },
    /// Pops the value, then one index per `PathOp::Index`, and writes the
    /// place `name` followed by `path`.
    PlaceAssign {
        var: Var,
        path: Vec<PathOp>,
        span: Span,
    },
    /// Pop a struct, push a copy of one field.
    Field {
        name: String,
        span: Span,
    },
    /// Pop a struct or variant, push whether it is the variant `key`
    /// (`Enum.Variant`).
    IsVariant {
        key: String,
        span: Span,
    },
    /// Pop one value per field, in the order written, and build a struct, or
    /// the enum variant whose key is `name`.
    MakeStruct {
        name: String,
        fields: Vec<String>,
        /// `..base` (v0.41): a struct value pushed after the fields, which
        /// supplies every field not written.
        base: bool,
        span: Span,
    },
    Neg {
        span: Span,
    },
    Not {
        span: Span,
    },
    Binary {
        op: BinOp,
        span: Span,
    },
    Jump(usize),
    JumpIfFalse {
        target: usize,
        span: Span,
    },
    JumpIfTrue {
        target: usize,
        span: Span,
    },
    Dup,
    Pop,
    MakeArray(usize),
    /// Pop `n` values, pushed first to last, and build a tuple (v0.32).
    MakeTuple(usize),
    /// Pop `n` values and build a set of them (v0.38).
    MakeSet(usize),
    /// Pop a tuple of `count` elements and push them, first to last.
    Untuple {
        count: usize,
        span: Span,
    },
    /// Pop a struct or variant and push the fields `names`, in that order
    /// (v0.66).
    Unfields {
        names: Vec<String>,
        span: Span,
    },
    /// Pop `n` key-value pairs, pushed key first, and build a map (v0.19).
    MakeMap(usize),
    Index {
        span: Span,
    },
    /// `echo`; the span is the value's, for `SFR-E0117` (v0.76).
    Echo {
        span: Span,
    },
    Concat {
        span: Span,
    },
    /// Turn the value on top of the stack into its text, for an
    /// interpolation; the span is the value's (v0.79). `output` when the
    /// text goes straight to `echo` or `print`: a float's text is then
    /// output, not a value the program goes on with, and is not recorded.
    Stringify {
        output: bool,
        span: Span,
    },
    Call {
        name: String,
        argc: usize,
        span: Span,
    },
    /// A method called on a `dyn` value (v0.56): calls `Type.method`, where
    /// `Type` is the type of the receiver, the first of the `argc`
    /// arguments, or of what it lends.
    CallDyn {
        method: String,
        argc: usize,
        span: Span,
    },
    Return {
        span: Span,
    },
    /// `x?` (v0.17): unwrap `Some` / `Ok`, or return the failure, or in
    /// `main` stop the program.
    Try {
        in_main: bool,
        span: Span,
    },
    Enter,
    Exit,
    /// Drop the innermost `repeat` / `for` bookkeeping of this frame. Emitted
    /// by `break` before it jumps out of such a loop.
    PopLoop,
    Repeat {
        after: usize,
        span: Span,
    },
    RepeatNext {
        body: usize,
        span: Span,
    },
    For {
        var: Var,
        /// `for i, x in xs` (v0.28): the variable that gets the position.
        index: Option<Var>,
        after: usize,
        span: Span,
        /// `for x in &xs` (v0.84): the checker lets nothing in the body
        /// change `xs`. After `for x in clone(xs)` the body may.
        lent: bool,
    },
    /// `a..b` or `a..=b` as a value (v0.58): pop the end, then the start,
    /// and push the range.
    MakeRange {
        inclusive: bool,
    },
    /// `for i in a..b` (v0.28): pop the end, then the start.
    ForRange {
        var: Var,
        inclusive: bool,
        after: usize,
        span: Span,
    },
    ForNext {
        body: usize,
    },
    BindIter {
        span: Span,
    },
    /// A declared function as a value (v0.25).
    FuncRef {
        name: String,
        span: Span,
    },
    /// Pop `count` captured values, pushed in capture order, and push a
    /// closure over the compiled closure body number `lambda` (v0.25).
    MakeClosure {
        lambda: usize,
        count: usize,
    },
    /// Pop `argc` arguments, then a function value, and call it (v0.25).
    CallValue {
        argc: usize,
        span: Span,
    },
    /// `assert(cond)` (v0.24): pop a `bool`; or with `eq`, `assert_eq(l, r)`:
    /// pop two values and compare them. Push `true`, or stop with
    /// `SFR-E0059`. `text` is the checked expression as source.
    Assert {
        eq: bool,
        text: String,
        span: Span,
    },
    Fail {
        span: Span,
        message: &'static str,
    },
    /// Contracts (v0.74). The condition of a clause runs between
    /// `ContractBegin` and `ContractCheck`, which pops its `bool` and stops
    /// the program with `SFR-E0105` when it is false. Any other stop in
    /// between says which clause was being checked.
    ContractBegin(Rc<Clause>),
    ContractCheck(Rc<Clause>),
    /// Copy the parameter `var` into the hidden slot `into` when the
    /// function is entered, for its `ensures` clauses: a deep copy of a
    /// value, the loan itself of a borrow.
    Snapshot {
        var: Var,
        into: Var,
    },
    /// The end of the hidden function that checks `ensures` clauses or
    /// invariants: leave its frame and hand back the value in `slot`, as
    /// the frame's kind says.
    ContractDone {
        slot: Var,
    },
    /// A JSON built-in (v0.77), with what the call reads or writes.
    /// `to_json` and `to_json_numbers` take their value from the stack.
    /// `from_json` ends a decode that `JsonParse` began: it builds the
    /// value from the document and the default values computed for it.
    Json {
        which: Builtin,
        codec: Rc<crate::json::Codec>,
        span: Span,
    },
    /// A statement for a database (v0.86), whose values are on the stack.
    Database {
        call: Rc<super::db::Call>,
        span: Span,
    },
    /// A step a person has to approve (v0.87): its text is on the stack, and
    /// after it each value as JSON text.
    Approval {
        names: Rc<Vec<String>>,
        span: Span,
    },
    /// `from_json`, first part: read the text on top of the stack as a
    /// document of the codec's type and keep it, with which default
    /// values of struct fields it needs.
    JsonParse {
        codec: Rc<crate::json::Codec>,
        span: Span,
    },
    /// Jump to `target` unless the document being decoded leaves out a
    /// field with the default `index`: a default is computed only then.
    JsonNeeds {
        index: usize,
        target: usize,
    },
    /// The value on top of the stack is the default `index` of the
    /// document being decoded.
    JsonDefault {
        index: usize,
    },
    /// The currency in the type (v0.75): the value on top of the stack,
    /// or what it lends, enters a `money[X]` place. Every part that the
    /// check names must be in its currency, or the program stops with
    /// `SFR-E0108`. The value stays where it is.
    CheckCurrency {
        check: Rc<crate::currency::CurrencyCheck>,
        span: Span,
    },
    /// The last safety net of the currency in the type (v0.75): the value
    /// on top of the stack is an operand of an operator, or an argument
    /// of a built-in, that the type checker typed `money[code]`, or with
    /// `each` an array of such amounts. The amount itself is looked at
    /// once more, and one in another currency stops the program with an
    /// internal error: the checker was wrong, and no amount is computed
    /// from it. The value stays where it is.
    AssertCurrency {
        code: &'static str,
        each: bool,
        span: Span,
    },
}

/// One clause of a contract (v0.74), as the interpreter reports it.
pub(super) struct Clause {
    pub(super) kind: ContractKind,
    /// The function, as a call names it (`Account.withdraw`), or the struct.
    pub(super) owner: String,
    /// The clause as the formatter writes it: `ensures sum(result) == total`.
    pub(super) text: String,
    /// The condition alone.
    pub(super) cond: String,
    pub(super) span: Span,
    /// The parameters, `result`, or fields the condition names, in the
    /// order it names them: a broken clause shows their values.
    pub(super) names: Vec<String>,
    /// The trait the clause is inherited from, in an `impl` method.
    pub(super) inherited: Option<String>,
}

impl Op {
    /// Where in the source this op comes from, when it records that. Used
    /// to place a step-limit stop (v0.40).
    pub(super) fn span(&self) -> Option<Span> {
        match self {
            Op::Load { span, .. }
            | Op::Builtin { span, .. }
            | Op::Json { span, .. }
            | Op::Database { span, .. }
            | Op::Approval { span, .. }
            | Op::JsonParse { span, .. }
            | Op::Deref { span }
            | Op::Borrow { span, .. }
            | Op::Assign { span, .. }
            | Op::ReadPlace { span, .. }
            | Op::PlaceAssign { span, .. }
            | Op::Field { span, .. }
            | Op::IsVariant { span, .. }
            | Op::MakeStruct { span, .. }
            | Op::Neg { span }
            | Op::Not { span }
            | Op::Binary { span, .. }
            | Op::DecimalArith { span, .. }
            | Op::JumpIfFalse { span, .. }
            | Op::JumpIfTrue { span, .. }
            | Op::Untuple { span, .. }
            | Op::Unfields { span, .. }
            | Op::Index { span }
            | Op::Concat { span }
            | Op::Call { span, .. }
            | Op::CallDyn { span, .. }
            | Op::Return { span }
            | Op::Try { span, .. }
            | Op::Repeat { span, .. }
            | Op::RepeatNext { span, .. }
            | Op::For { span, .. }
            | Op::ForRange { span, .. }
            | Op::BindIter { span }
            | Op::FuncRef { span, .. }
            | Op::CallValue { span, .. }
            | Op::Assert { span, .. }
            | Op::CheckCurrency { span, .. }
            | Op::AssertCurrency { span, .. }
            | Op::Fail { span, .. } => Some(*span),
            Op::ContractBegin(clause) | Op::ContractCheck(clause) => Some(clause.span),
            Op::Int(_)
            | Op::Float(_)
            | Op::Decimal(_)
            | Op::Bool(_)
            | Op::Str(_)
            | Op::Bind { .. }
            | Op::JsonNeeds { .. }
            | Op::JsonDefault { .. }
            | Op::Jump(_)
            | Op::Dup
            | Op::Pop
            | Op::MakeArray(_)
            | Op::MakeTuple(_)
            | Op::MakeSet(_)
            | Op::MakeMap(_)
            | Op::MakeRange { .. }
            | Op::Echo { .. }
            | Op::Stringify { .. }
            | Op::Enter
            | Op::Exit
            | Op::PopLoop
            | Op::ForNext { .. }
            | Op::Snapshot { .. }
            | Op::ContractDone { .. }
            | Op::MakeClosure { .. } => None,
        }
    }
}

/// One step of a place after its root name. Indexes come from the stack;
/// fields are resolved by name against the struct found at run time.
#[derive(Clone)]
pub(super) enum PathOp {
    Index,
    Field(String),
}

pub(super) enum Loop {
    Repeat {
        left: i64,
    },
    /// `for v in &mut xs`: iterate the owner in place, lending each element.
    ForLoan {
        slot: usize,
        owner: Name,
        path: Steps,
        len: usize,
        index: usize,
        var: Var,
        index_var: Option<Var>,
        /// For `for key, value in &mut m` (v0.51): the map's keys, fixed
        /// when the loop starts, since the map cannot change while it runs.
        /// Each value is lent by its key, and the first name gets the key.
        keys: Option<Vec<std::rc::Rc<MapKey>>>,
        /// The loop only reads what it walks (v0.84): `for v in &xs` in a
        /// run that counts no copies (`super::reads`).
        reads: bool,
    },
    For {
        items: Vec<Value>,
        index: usize,
        var: Var,
        index_var: Option<Var>,
        /// For a map (v0.33): the keys, which the first variable gets instead
        /// of a position.
        keys: Option<Vec<Value>>,
        /// What the items held that were moved to the variable, where memory
        /// counts and the ops keep them in the list (v0.93).
        gone: u64,
    },
    /// `for i in a..b` (v0.28): `current` up to and including `last`, by
    /// `step` (v0.58), which is negative when the range counts down.
    /// `last` is a whole number of steps from where the loop started, so
    /// adding `step` never passes it.
    Range {
        current: i64,
        last: i64,
        step: i64,
        var: Var,
    },
}
