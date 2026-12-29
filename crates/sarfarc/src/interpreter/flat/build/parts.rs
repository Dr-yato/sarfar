//! Parts of structs and variants (v0.93): their fields read and written where
//! the value is, the variant of an enum asked for, and a struct or a variant
//! made of plain values straight from their registers.

use super::super::super::reads::FieldAt;
use super::super::{MakeOf, Source, VariantOf};
use super::*;
use crate::interpreter::compile::MATCH_SLOT;

impl<'a> Builder<'_, 'a> {
    /// A path of fields, by its position in [`Flat::paths`]. Each op has its
    /// own, which remembers the struct or the variant that it met.
    fn path(&mut self, names: &[&'a String]) -> Option<u16> {
        self.spend(1)?;
        let id = u16::try_from(self.flat.paths.len()).ok()?;
        self.flat
            .paths
            .push(names.iter().map(|name| FieldAt::new(name)).collect());
        Some(id)
    }

    /// The kind that the type checker knows the op at `ip` leaves.
    fn kind_at(&self, ip: usize) -> Option<Kind> {
        let kind = self.facts.kinds.get(&(ip as u32)).copied();
        kind.filter(|kind| *kind != Kind::Nothing)
    }

    /// A variable is read, its fields are taken one from the other, and what
    /// is left is a plain value, or is asked for its variant: all of that where
    /// the variable is. Where to go on.
    ///
    /// The ops copy the whole variable first. In a run that counts, that copy is
    /// charged without being made.
    pub(super) fn load_part(&mut self, var: &Var, ip: usize) -> Option<usize> {
        if var.at & Var::GLOBAL != 0 || self.leaf {
            return None;
        }
        let (at, local) = self.local(var)?;
        if local.plain.is_some() {
            return None;
        }
        let code: &'a [Op] = self.code;
        let mut names = Vec::new();
        let mut next = ip + 1;
        while let Some(Op::Field { name, .. }) = code.get(next) {
            names.push(name);
            next += 1;
        }
        let test = match (code.get(next), code.get(next + 1)) {
            (Some(Op::IsVariant { key, .. }), Some(Op::JumpIfFalse { target, .. })) => {
                Some((key, *target))
            }
            _ => None,
        };
        let end = next + if test.is_some() { 2 } else { 0 };
        if end > self.range.1 || (ip + 1..end).any(|at| self.facts.targets.contains(&at)) {
            return None;
        }
        if let Some((key, target)) = test {
            let shape = Rc::clone(self.vm.shapes.get(key)?);
            let path = self.path(&names)?;
            let id = u16::try_from(self.flat.variants.len()).ok()?;
            self.flat.variants.push(VariantOf { path, shape });
            self.hold();
            let label = self.way(target, None, 0)?;
            self.emit(if self.counts {
                Ins::IfNotVariantWhole(at, id, label)
            } else {
                Ins::IfNotVariant(at, id, label)
            });
            return Some(end);
        }
        if names.is_empty() {
            return None;
        }
        let kind = self.kind_at(next - 1)?;
        let path = self.path(&names)?;
        let temp = self.temp(self.state.stack.len())?;
        self.emit(if self.counts {
            Ins::PartWhole(kind, temp, at, path)
        } else {
            Ins::Part(kind, temp, at, path)
        });
        self.push(Entry::Reg(kind, temp));
        Some(next)
    }

    /// The fields of a place that has no index, or one before all of them.
    fn fields_of(path: &'a [PathOp]) -> Option<(bool, Vec<&'a String>)> {
        let indexed = matches!(path.first()?, PathOp::Index);
        let names: Option<Vec<&String>> = path[usize::from(indexed)..]
            .iter()
            .map(|step| match step {
                PathOp::Field(name) => Some(name),
                PathOp::Index => None,
            })
            .collect();
        names
            .filter(|names| !names.is_empty())
            .map(|names| (indexed, names))
    }

    /// `line.price` and `lines[i].price`, a plain value.
    pub(super) fn read_part(&mut self, var: &Var, path: &'a [PathOp], ip: usize) -> Option<()> {
        let (indexed, names) = Builder::fields_of(path)?;
        let (at, local) = self.local(var)?;
        let kind = self.kind_at(ip)?;
        if local.plain.is_some() {
            return None;
        }
        let path = self.path(&names)?;
        let index = if indexed {
            let index = self.plain(Some(Kind::Int))?;
            let temp = self.temp(self.state.stack.len())?;
            let (Kind::Int, index) = self.reg(index, temp)? else {
                return None;
            };
            Some(index)
        } else {
            None
        };
        let temp = self.temp(self.state.stack.len())?;
        self.emit(match index {
            Some(index) => Ins::PartAt(kind, temp, at, index, path),
            None => Ins::Part(kind, temp, at, path),
        });
        self.push(Entry::Reg(kind, temp));
        Some(())
    }

    /// `line.price = p` and `lines[i].price = p` of a plain value.
    pub(super) fn write_part(&mut self, var: &Var, path: &'a [PathOp]) -> Option<()> {
        let (indexed, names) = Builder::fields_of(path)?;
        let (at, local) = self.local(var)?;
        let kind = self.known(0)?;
        // An invariant may look at what was written.
        if local.plain.is_some()
            || !self.vm.invariants.is_empty()
            || kind == Kind::Nothing
            || self.pending(at)
            || indexed && self.known(1)? != Kind::Int
        {
            return None;
        }
        let path = self.path(&names)?;
        if indexed {
            let [index, value] = self.take(None)?;
            let temp = self.temp(self.state.stack.len())?;
            let (_, index) = self.reg(index, temp)?;
            let (_, value) = self.reg(value, temp + 1)?;
            self.emit(Ins::SetPartAt(kind, at, index, value, path));
        } else {
            let value = self.plain(None)?;
            let temp = self.temp(self.state.stack.len())?;
            let (_, value) = self.reg(value, temp)?;
            self.emit(Ins::SetPart(kind, at, value, path));
        }
        Some(())
    }

    /// A struct or a variant of the last operands, one for each field that is
    /// written: `fields` in the order of the program.
    pub(super) fn make(&mut self, name: &str, fields: &[String]) -> Option<()> {
        if self.vm.invariants.contains_key(name) {
            return None;
        }
        let shape = Rc::clone(self.vm.shapes.get(name)?);
        let count = fields.len();
        if shape.fields.len() != count {
            return None;
        }
        let from = self.state.stack.len().checked_sub(count)?;
        // A copy that was put off is made now, if nothing lies above it.
        for position in from..self.state.stack.len() {
            let Entry::Copy(at) = self.state.stack[position] else {
                continue;
            };
            if self.behind.contains_key(&at) {
                continue;
            }
            if self.counts || self.state.stack[position..].contains(&Entry::Real) {
                return None;
            }
            self.emit(Ins::Copy(at));
            self.state.stack[position] = Entry::Real;
            self.point = None;
        }
        // Each plain one in the register of its place, or as it is.
        for position in from..self.state.stack.len() {
            match self.state.stack[position] {
                Entry::Loan(_) => return None,
                entry @ (Entry::Copy(_) | Entry::Test(_)) => {
                    let temp = self.temp(position)?;
                    let kind = self.bring(entry, temp)?;
                    self.state.stack[position] = Entry::Reg(kind, temp);
                    self.point = None;
                }
                _ => {}
            }
        }
        self.hold();
        let mut sources = vec![Source::Stack; count];
        let mut stacked = 0;
        let mut in_order = true;
        let mut last = None;
        for (i, field) in fields.iter().enumerate() {
            let to = shape.position(field)?;
            sources[to] = match self.state.stack[from + i] {
                Entry::Reg(kind, reg) => Source::Reg(kind, reg),
                Entry::Const(kind, cell) => Source::Cell(kind, cell),
                _ => {
                    stacked += 1;
                    // Those on the operand stack come off it in this order.
                    in_order &= last.is_none_or(|last| last < to);
                    last = Some(to);
                    Source::Stack
                }
            };
        }
        let mut seen: Vec<usize> = fields
            .iter()
            .filter_map(|field| shape.position(field))
            .collect();
        seen.sort_unstable();
        if !in_order || !seen.into_iter().eq(0..count) {
            return None;
        }
        self.spend(1)?;
        self.flat.makes.push(MakeOf {
            shape,
            sources,
            stacked,
        });
        self.emit(Ins::Make(self.flat.makes.len() as u32 - 1));
        self.state.stack.truncate(from);
        self.push(Entry::Real);
        Some(())
    }

    /// Whether the value of a `match`, a copy of the variable that the op
    /// before `ip` reads, may as well be a loan of it: no op that might write
    /// something leads to another look at it. What follows a pattern that
    /// matched looks at it no more.
    pub(super) fn matched_in_place(&self, var: &Var, ip: usize) -> bool {
        if self.counts
            || self.vm.var_names[var.name as usize].as_str() != MATCH_SLOT
            || !matches!(
                self.code.get(..ip),
                Some(
                    [.., Op::Load { take: false, .. }]
                        | [.., Op::Load { take: false, .. }, Op::Enter]
                )
            )
        {
            return false;
        }
        let own = |other: &Var| other.at == var.at && other.name == var.name;
        // Up to the next `match` that is kept there.
        let rest = &self.code[ip + 1..];
        let end = rest
            .iter()
            .position(|op| matches!(op, Op::Bind { var, .. } if own(var)))
            .unwrap_or(rest.len());
        let looks = |op: &Op| matches!(op, Op::Load { var, .. } if own(var));
        let Some(last) = rest[..end].iter().rposition(looks) else {
            return true;
        };
        let rest = &rest[..=last];
        let mut seen = vec![false; rest.len()];
        let mut todo: Vec<usize> = Vec::new();
        for (at, op) in rest.iter().enumerate() {
            let writes = matches!(
                op,
                Op::Assign { .. }
                    | Op::PlaceAssign { .. }
                    | Op::Borrow { .. }
                    | Op::Load { take: true, .. }
                    | Op::MakeClosure { .. }
            );
            if writes {
                todo.push(at + 1);
            }
        }
        while let Some(at) = todo.pop() {
            if at >= rest.len() || std::mem::replace(&mut seen[at], true) {
                continue;
            }
            let mut to = |target: usize| {
                if let Some(at) = target.checked_sub(ip + 1) {
                    todo.push(at);
                }
            };
            match &rest[at] {
                op if looks(op) => return false,
                Op::Jump(target) => {
                    to(*target);
                    continue;
                }
                Op::Return { .. } => continue,
                Op::JumpIfFalse { target, .. }
                | Op::JumpIfTrue { target, .. }
                | Op::For { after: target, .. }
                | Op::ForRange { after: target, .. }
                | Op::Repeat { after: target, .. }
                | Op::RepeatNext { body: target, .. }
                | Op::ForNext { body: target }
                | Op::JsonNeeds { target, .. } => to(*target),
                _ => {}
            }
            todo.push(at + 1);
        }
        true
    }

    /// `x?`: go on with the value of a `Some` or an `Ok`.
    pub(super) fn unwrap(&mut self, ip: usize) -> Option<()> {
        if *self.state.stack.last()? != Entry::Real {
            return None;
        }
        self.emit(Ins::Try);
        // From here on that value is there, and the op is paid for.
        if let Some(cost) = self.costs.last_mut() {
            cost.all += 1;
            cost.own = 1;
        }
        self.charged = true;
        self.start(ip + 1);
        if let Some(kind) = self.kind_at(ip) {
            let position = self.state.stack.len() - 1;
            let temp = self.temp(position)?;
            self.emit(Ins::Take(kind, temp));
            self.state.stack[position] = Entry::Reg(kind, temp);
            self.point = None;
        }
        Some(())
    }
}
