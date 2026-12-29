//! What is known of a single instruction or op.

use super::*;

pub(super) fn useful(ins: &Ins) -> bool {
    use Ins::*;
    !matches!(
        ins,
        Leave
            | LeaveFor(_)
            | Ops(_)
            | Read(_)
            | ReadPlain(..)
            | Text(_)
            | AddText(_)
            | AddTop
            | Show(_)
            | Move(_)
            | Copy(_)
            | Lend(_)
            | Take(..)
            | Put(..)
            | Drop
            | Owned
            | Bind(_)
            | Clear(_)
            | Jump(_)
            | BackTop(_)
    )
}

/// Whether an instruction works on registers only.
pub(super) fn plain(ins: &Ins) -> bool {
    use Ins::*;
    !matches!(
        ins,
        Ops(_)
            | Read(_)
            | Text(_)
            | AddText(_)
            | AddPlain(..)
            | AddTop
            | Show(_)
            | Get(..)
            | Move(_)
            | Copy(_)
            | Lend(_)
            | GetOr(..)
            | Has(..)
            | InsertKey(..)
            | InsertItem(..)
            | GetOrText(..)
            | InsertAt(..)
            | InsertTop(..)
            | ReadPlain(..)
            | Take(..)
            | Put(..)
            | Drop
            | Owned
            | Bind(_)
            | Assign(_)
            | AssignPlain(..)
            | Clear(_)
            | Len(..)
            | Element(..)
            | SetElement(..)
            | Push(..)
            | PushTop(_)
            | Array(_)
            | Tuple(_)
            | Walk(..)
            | Over(_)
            | Turn(..)
            | TurnOther(..)
            | TurnLent(..)
            | NextTurn(_)
            | Step(..)
            | EndLoop
            | ReturnTop(_)
            | Room(_)
            | Lendable(_)
            | CallFramed(_)
            | Back(..)
            | BackTop(_)
            | Part(..)
            | PartAt(..)
            | PartWhole(..)
            | SetPart(..)
            | SetPartAt(..)
            | IfNotVariant(..)
            | IfNotVariantWhole(..)
            | Make(_)
            | Try
    )
}

/// How many operands an op uses, and how many it leaves: for the ops that a
/// region runs as they are.
pub(in crate::interpreter) fn effect(op: &Op) -> Option<(usize, usize)> {
    let indexes = |path: &[PathOp]| {
        path.iter()
            .filter(|step| matches!(step, PathOp::Index))
            .count()
    };
    Some(match op {
        Op::Int(_) | Op::Float(_) | Op::Decimal(_) | Op::Bool(_) | Op::Str(_) | Op::Load { .. } => {
            (0, 1)
        }
        Op::Builtin { argc, .. } => (*argc, 1),
        Op::Deref { .. }
        | Op::Field { .. }
        | Op::IsVariant { .. }
        | Op::Not { .. }
        | Op::Stringify { .. }
        | Op::Try { .. }
        | Op::AssertCurrency { .. } => (1, 1),
        Op::Borrow { path, .. } | Op::ReadPlace { path, .. } => (indexes(path), 1),
        Op::PlaceAssign { path, .. } => (indexes(path) + 1, 0),
        Op::Assign { .. } | Op::Pop | Op::JumpIfFalse { .. } | Op::JumpIfTrue { .. } => (1, 0),
        Op::MakeStruct { fields, base, .. } => (fields.len() + usize::from(*base), 1),
        Op::Binary { .. } | Op::DecimalArith { .. } | Op::Concat { .. } => (2, 1),
        // `unwrap_or`.
        Op::Call { argc: 2, .. } => (2, 1),
        _ => return None,
    })
}

/// The test that holds when `op` does not.
pub(super) fn opposite(op: BinOp) -> BinOp {
    match op {
        BinOp::Eq => BinOp::NotEq,
        BinOp::NotEq => BinOp::Eq,
        BinOp::Lt => BinOp::GtEq,
        BinOp::LtEq => BinOp::Gt,
        BinOp::Gt => BinOp::LtEq,
        _ => BinOp::Lt,
    }
}

/// The same test with its sides the other way round.
pub(super) fn turned(op: BinOp) -> BinOp {
    match op {
        BinOp::Lt => BinOp::Gt,
        BinOp::LtEq => BinOp::GtEq,
        BinOp::Gt => BinOp::Lt,
        BinOp::GtEq => BinOp::LtEq,
        same => same,
    }
}

/// Where an instruction may go on.
pub(super) fn target(ins: &mut Ins) -> Option<&mut u32> {
    use Ins::*;
    match ins {
        Jump(to)
        | Again(to)
        | If(_, to)
        | IfNot(_, to)
        | IfLt(_, _, to)
        | IfLe(_, _, to)
        | IfEq(_, _, to)
        | IfNe(_, _, to)
        | IfDec(_, _, _, to)
        | IfNotVariant(_, _, to)
        | IfNotVariantWhole(_, _, to)
        | IfMoney(_, _, _, to)
        | IfLtInt(_, _, to)
        | IfLeInt(_, _, to)
        | IfGtInt(_, _, to)
        | IfGeInt(_, _, to)
        | IfEqInt(_, _, to)
        | IfNeInt(_, _, to)
        | Range(_, to)
        | RangeBelow(_, to)
        | Next(_, _, to)
        | Repeat(_, _, to)
        | Repeated(_, to)
        | NextTurn(to)
        | Step(_, _, _, to) => Some(to),
        _ => None,
    }
}

/// Go through the registers of an instruction of a leaf.
pub(super) fn each_reg(ins: &mut Ins, see: &mut dyn FnMut(&mut Reg)) {
    use Ins::*;
    match ins {
        Add(a, b, c)
        | Sub(a, b, c)
        | Mul(a, b, c)
        | Div(a, b, c)
        | Rem(a, b, c)
        | DivWhole(a, b, c)
        | Min(a, b, c)
        | Max(a, b, c)
        | Lt(a, b, c)
        | Le(a, b, c)
        | Eq(a, b, c)
        | Ne(a, b, c)
        | Float(_, a, b, c)
        | DecAdd(a, b, c)
        | DecSub(a, b, c)
        | DecMul(a, b, c)
        | DecTest(_, a, b, c)
        | MoneyAdd(a, b, c)
        | MoneySub(a, b, c)
        | MoneyTimes(a, b, c)
        | MoneyTest(_, a, b, c)
        | MoneyMul(_, a, b, c)
        | Calc(_, a, b, c) => {
            see(a);
            see(b);
            see(c);
        }
        // The last one is a register of only one of them.
        CalcRound(what, _, a, b, c, d) => {
            see(a);
            see(b);
            see(c);
            if *what == super::super::CalcRound::Prorate {
                see(d);
            }
        }
        IfDec(_, a, b, _)
        | IfMoney(_, a, b, _)
        | MoneyOf(_, a, b, _)
        | DecRound(_, a, b, _)
        | Amount(a, b)
        | DecOfInt(a, b)
        | Mov(a, b)
        | AddInt(a, b, _)
        | MulInt(a, b, _)
        | DivInt(a, b, _)
        | RemInt(a, b, _)
        | DivBits(a, b, _)
        | RemBits(a, b, _)
        | Neg(a, b)
        | Abs(a, b)
        | Not(a, b)
        | TestInt(_, a, b, _)
        | NegFloat(a, b)
        | IfLt(a, b, _)
        | IfLe(a, b, _)
        | IfEq(a, b, _)
        | IfNe(a, b, _)
        | Next(a, b, _)
        | Repeat(a, b, _) => {
            see(a);
            see(b);
        }
        Int(a, _)
        | Wide(a, _)
        | If(a, _)
        | IfNot(a, _)
        | IfLtInt(a, _, _)
        | IfLeInt(a, _, _)
        | IfGtInt(a, _, _)
        | IfGeInt(a, _, _)
        | IfEqInt(a, _, _)
        | IfNeInt(a, _, _)
        | Range(a, _)
        | RangeBelow(a, _)
        | Repeated(a, _)
        | CallLeaf(a, _)
        | Call(a, _)
        | Return(a, _)
        | Currency(a, _)
        | ReturnOn(a, _)
        | ReturnOut(_, a, _) => see(a),
        // No leaf has one of the others.
        _ => {}
    }
}

/// The register that an instruction fills, when it may as well fill another.
pub(super) fn result_of(ins: &mut Ins) -> Option<&mut Reg> {
    use Ins::*;
    match ins {
        Int(to, _)
        | Wide(to, _)
        | Mov(to, _)
        | Add(to, _, _)
        | Sub(to, _, _)
        | Mul(to, _, _)
        | Div(to, _, _)
        | Rem(to, _, _)
        | AddInt(to, _, _)
        | MulInt(to, _, _)
        | DivInt(to, _, _)
        | RemInt(to, _, _)
        | DivBits(to, _, _)
        | RemBits(to, _, _)
        | DivWhole(to, _, _)
        | Neg(to, _)
        | Abs(to, _)
        | Min(to, _, _)
        | Max(to, _, _)
        | Not(to, _)
        | Lt(to, _, _)
        | Le(to, _, _)
        | Eq(to, _, _)
        | Ne(to, _, _)
        | TestInt(_, to, _, _)
        | Float(_, to, _, _)
        | NegFloat(to, _)
        | DecAdd(to, _, _)
        | DecSub(to, _, _)
        | DecMul(to, _, _)
        | DecTest(_, to, _, _)
        | MoneyAdd(to, _, _)
        | MoneySub(to, _, _)
        | MoneyTimes(to, _, _)
        | MoneyTest(_, to, _, _)
        | MoneyMul(_, to, _, _)
        | MoneyOf(_, to, _, _)
        | Amount(to, _)
        | DecOfInt(to, _)
        | DecRound(_, to, _, _)
        | Calc(_, to, _, _)
        | CalcRound(_, _, to, _, _, _)
        | Get(_, to, _)
        | Take(_, to)
        | ReadPlain(_, to, _)
        | GetOr(_, to, _, _, _)
        | Has(to, _, _)
        | InsertItem(to, _, _)
        | GetOrText(_, to, _, _, _)
        | Len(to, _)
        | Part(_, to, _, _)
        | PartAt(_, to, _, _, _)
        | PartWhole(_, to, _, _)
        | Element(_, to, _, _) => Some(to),
        _ => None,
    }
}
