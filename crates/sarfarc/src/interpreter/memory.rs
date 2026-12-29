//! Bindings, places, and loans at run time, and the built-in functions that
//! read or change them.

use std::rc::Rc;

use super::budget::{least_extra, LOOP_BYTES, VALUE_BYTES};
use super::ops::PathOp;
use super::slots::{table_room, Scope, Slot, Var};
use super::value::{Name, RefStep, Shape, Steps, Value};
use super::{Frame, Rt, Vm};
use crate::diagnostics::ErrorId;
use crate::span::Span;

impl Vm<'_> {
    /// The position of a variable of the running frame, or of a constant
    /// (v0.83: decided when the program was compiled, not looked up).
    #[inline(always)]
    pub(super) fn slot_of(&self, var: Var) -> usize {
        var.slot(self.base)
    }

    /// What the program calls the variable.
    pub(super) fn name_of(&self, var: Var) -> &Name {
        &self.var_names[var.name as usize]
    }

    /// The innermost variable of the running frame that is called `name`:
    /// for a message about a contract, which knows its names only.
    fn slot_named(&self, name: &str) -> Option<usize> {
        (self.base..self.slots.len()).rev().find(|&at| {
            let slot = &self.slots[at];
            slot.bound && self.var_names[slot.name as usize].as_str() == name
        })
    }

    /// The variable at `at`, when it is bound.
    #[inline(always)]
    fn bound_slot(&self, at: usize) -> Option<&Slot> {
        self.slots.get(at).filter(|slot| slot.bound)
    }

    /// Leave the running frame, which is the one after `depth - 1` others,
    /// for the fast paths: nothing of it is needed any more.
    #[inline(always)]
    pub(super) fn leave_frame(&mut self, depth: usize) {
        self.uncount_loops(depth);
        let loops = self.frames[depth].loops.base as usize;
        self.frames.truncate(depth);
        if self.loops.len() > loops {
            self.loops.truncate(loops);
        }
        self.base = self.frames[depth - 1].base;
    }

    /// Take the room for the loops of the frame at `depth` out of the memory
    /// estimate, before the frame goes (v0.84).
    #[inline(always)]
    fn uncount_loops(&mut self, depth: usize) {
        if self.budget.on {
            let room = self.frames.get(depth).map_or(0, |frame| frame.loops.room);
            self.budget.free(room as u64 * LOOP_BYTES);
        }
    }

    /// Start running the code of `frame`, whose variables begin after
    /// every one there is.
    #[inline(always)]
    pub(super) fn push_frame(&mut self, frame: Frame) {
        self.base = frame.base;
        self.frames.push(frame);
    }

    /// Leave the running frame. Its variables stay until its scopes go.
    pub(super) fn pop_frame(&mut self) -> Option<Frame> {
        self.uncount_loops(self.frames.len().saturating_sub(1));
        let frame = self.frames.pop();
        if let Some(frame) = &frame {
            self.loops.truncate(frame.loops.base as usize);
        }
        self.base = self.frames.last().map_or(0, |frame| frame.base);
        frame
    }

    /// A new innermost scope.
    #[inline(always)]
    pub(super) fn push_scope(&mut self) {
        self.scopes.push(Scope {
            start: self.slots.len(),
            bound: 0,
        });
    }

    /// Drop the innermost scope and its variables.
    #[inline(always)]
    pub(super) fn pop_scope(&mut self) {
        if let Some(scope) = self.scopes.last() {
            let start = scope.start;
            self.uncount(start, self.scopes.len() - 1);
            self.scopes.pop();
            self.drop_slots(start);
        }
    }

    /// Drop the variables from `start` on.
    #[inline(always)]
    fn drop_slots(&mut self, start: usize) {
        while self.slots.len() > start {
            if let Some(value) = self.slots.pop().and_then(|slot| slot.value) {
                super::hot::let_go(value);
            }
        }
    }

    /// Drop every scope from `len` on.
    #[inline(always)]
    pub(super) fn truncate_scopes(&mut self, len: usize) {
        if let Some(scope) = self.scopes.get(len) {
            self.uncount(scope.start, len);
            self.drop_scopes(len);
        }
    }

    /// The same, when they are out of the memory estimate.
    #[inline(always)]
    pub(super) fn drop_scopes(&mut self, len: usize) {
        if let Some(scope) = self.scopes.get(len) {
            self.drop_slots(scope.start);
            self.scopes.truncate(len);
            // The room a deep recursion leaves behind is given back: the
            // memory model counts none for it.
            if self.slots.capacity() > 4096 && self.slots.len() < self.slots.capacity() / 8 {
                self.slots.shrink_to(self.slots.capacity() / 4);
            }
        }
    }

    /// Follow a loan to the variable that owns the value, and the element
    /// path. A loan of a part of a part, lent on through recursion, has a
    /// path as long as the recursion is deep, and every use of it follows
    /// the path: a step per 16 of its steps is charged (v0.79, second
    /// review: at a depth of 44,000 a use cost 400 µs for one step).
    pub(super) fn owner(&mut self, var: Var) -> (usize, Name, Steps) {
        let at = self.slot_of(var);
        let found = match self.slots.get(at).and_then(|slot| slot.value.as_ref()) {
            Some(Value::Ref { slot, name, path }) => (*slot, Rc::clone(name), path.clone()),
            _ => (at, Rc::clone(self.name_of(var)), Steps::default()),
        };
        self.charge_steps(path_cost(&found.2));
        found
    }

    pub(super) fn value_at(&self, slot: usize, path: &[RefStep]) -> Option<&Value> {
        let mut value = self.slots.get(slot)?.value.as_ref()?;
        for step in path {
            value = match (value, step) {
                (Value::Array(items), RefStep::At(i)) => items.get(*i)?,
                (Value::Struct { fields, .. }, RefStep::At(i)) => fields.get(*i)?,
                (Value::Map(map), RefStep::Key(key)) => map.get(&**key)?,
                // A struct inside a decoded secret (v0.77): its
                // invariants read its own fields through this step.
                (Value::Secret(inner), RefStep::At(0)) => inner,
                _ => return None,
            };
        }
        Some(value)
    }

    pub(super) fn value_at_mut(&mut self, slot: usize, path: &[RefStep]) -> Option<&mut Value> {
        let mut value = self.slots.get_mut(slot)?.value.as_mut()?;
        for step in path {
            value = match (value, step) {
                (Value::Array(items), RefStep::At(i)) => items.get_mut(*i)?,
                (Value::Struct { fields, .. }, RefStep::At(i)) => fields.get_mut(*i)?,
                (Value::Map(map), RefStep::Key(key)) => map.get_mut(&**key)?,
                _ => return None,
            };
        }
        Some(value)
    }

    pub(super) fn lookup(&mut self, var: Var, span: Span, take: bool) -> Rt<Value> {
        self.read_slot(self.slot_of(var), var.name, span, take)
    }

    /// The value of the variable called `name`, for a message.
    pub(super) fn lookup_named(&mut self, name: &str, span: Span) -> Rt<Value> {
        let Some(at) = self.slot_named(name) else {
            return Err(self.internal(span, &format!("undefined name `{name}` at runtime")));
        };
        self.read_slot(at, self.slots[at].name, span, false)
    }

    fn read_slot(&mut self, at: usize, name: u32, span: Span, take: bool) -> Rt<Value> {
        let vm = &*self;
        let error = |what: &str, after: &str| {
            let name = &vm.var_names[name as usize];
            Err(vm.internal(span, &format!("{what} `{name}`{after}")))
        };
        let Some(slot) = vm.bound_slot(at) else {
            return error("undefined name", " at runtime");
        };
        let value = match &slot.value {
            None => return error("use of moved value", ""),
            // Reading through a loan copies; nothing is ever moved out of
            // a loan.
            Some(Value::Ref { slot, path, .. }) => {
                let Some(value) = vm.value_at(*slot, path) else {
                    return error("loan of", " outlived its owner");
                };
                let (value, cost) = (value.clone(), path_cost(path));
                self.charge_steps(cost);
                value
            }
            Some(value) if !take => value.clone(),
            Some(_) => {
                return Ok(self.slots[at].value.take().unwrap_or(Value::Bool(false)));
            }
        };
        self.charge(&value);
        Ok(value)
    }

    /// Where an assignment to `var` writes: the owner (and element) when `var`
    /// is a loan. Writing through `&mut` skips the `mut` check; the checker allowed it.
    pub(super) fn writable(&mut self, var: Var, span: Span) -> Rt<(usize, Name, Steps)> {
        let at = self.slot_of(var);
        let Some(slot) = self.bound_slot(at) else {
            let name = self.name_of(var);
            return Err(self.internal(span, &format!("assignment to unknown name `{name}`")));
        };
        if matches!(slot.value, Some(Value::Ref { .. })) {
            return Ok(self.owner(var));
        }
        let name = self.name_of(var);
        if !slot.mutable {
            return Err(self.diag(
                ErrorId::ImmutableAssign,
                span,
                format!("cannot assign to `{name}` because it is not mutable"),
                Some(format!("Declare it with `mut {name} := ...`.")),
            ));
        }
        Ok((at, Rc::clone(name), Steps::default()))
    }

    pub(super) fn assign(&mut self, var: Var, value: Value, span: Span) -> Rt<()> {
        let at = self.slot_of(var);
        // The usual case: a variable that holds its own value (v0.83).
        if let Some(slot) = self.slots.get_mut(at) {
            if slot.bound && slot.mutable && !matches!(slot.value, Some(Value::Ref { .. })) {
                let old = slot.value.replace(value);
                if self.budget.on {
                    match &old {
                        Some(old) => self.budget.free(least_extra(old)),
                        // Moved out before: its place counts again.
                        None => self.budget.add(VALUE_BYTES),
                    }
                }
                return Ok(());
            }
        }
        // The place of a value moved out before, at the most.
        self.budget.add(VALUE_BYTES);
        let (slot, _, path) = self.writable(var, span)?;
        if path.is_empty() {
            if let Some(slot) = self.slots.get_mut(slot) {
                slot.value = Some(value);
                return Ok(());
            }
        } else if let Some(target) = self.value_at_mut(slot, &path) {
            *target = value;
            return Ok(());
        }
        let name = self.name_of(var);
        Err(self.internal(span, &format!("loan of `{name}` outlived its owner")))
    }

    /// Write the place `var` followed by `path`. Every index is bounds-checked
    /// against the array it selects from, outermost first. Returns where it
    /// wrote (v0.74): the owner, the whole path inside it, and how many of
    /// its last steps `path` added.
    pub(super) fn place_assign(
        &mut self,
        var: Var,
        path: &[PathOp],
        indexes: &[i64],
        value: Value,
        span: Span,
    ) -> Rt<(usize, Name, Steps, usize)> {
        let (slot, owner, mut resolved) = self.writable(var, span)?;
        let base = resolved.len();
        self.resolve_path(slot, &owner, &mut resolved, path, indexes, span)?;
        match self.value_at_mut(slot, &resolved) {
            Some(target) => {
                *target = value;
                let own = resolved.len() - base;
                Ok((slot, owner, resolved, own))
            }
            None => {
                let name = self.name_of(var);
                Err(self.internal(span, &format!("loan of `{name}` outlived its owner")))
            }
        }
    }

    /// Pop the index values a path needs, in left-to-right order.
    pub(super) fn pop_indexes(&mut self, path: &[PathOp], span: Span) -> Rt<Vec<i64>> {
        let count = path.iter().filter(|op| matches!(op, PathOp::Index)).count();
        let mut indexes = Vec::with_capacity(count);
        for _ in 0..count {
            indexes.push(self.pop_int(span)?);
        }
        indexes.reverse();
        Ok(indexes)
    }

    /// Extend `resolved` (positions inside `owner`) by `path`: an index is
    /// bounds-checked against its array, a field is looked up in its struct.
    pub(super) fn resolve_path(
        &self,
        slot: usize,
        owner: &str,
        resolved: &mut Steps,
        path: &[PathOp],
        indexes: &[i64],
        span: Span,
    ) -> Rt<()> {
        let mut next_index = indexes.iter();
        for op in path {
            let position = match (op, self.value_at(slot, resolved)) {
                (PathOp::Index, Some(Value::Array(items))) => {
                    let Some(&i) = next_index.next() else {
                        return Err(self.internal(span, "place is missing an index"));
                    };
                    self.as_index(i, items.len(), span)?
                }
                (PathOp::Field(field), Some(Value::Struct { shape, .. })) => {
                    self.field_slot(shape, field, span)?
                }
                (_, None) => {
                    return Err(self.internal(span, &format!("use of moved value `{owner}`")))
                }
                _ => return Err(self.internal(span, "place step does not match its value")),
            };
            resolved.push(RefStep::At(position));
        }
        Ok(())
    }

    pub(super) fn field_slot(&self, shape: &Shape, field: &str, span: Span) -> Rt<usize> {
        shape.position(field).ok_or_else(|| {
            self.internal(
                span,
                &format!("struct `{}` has no field `{field}`", shape.name),
            )
        })
    }

    /// The shape every tuple of `count` elements shares (v0.79).
    pub(super) fn tuple_shape(&mut self, count: usize) -> std::rc::Rc<Shape> {
        std::rc::Rc::clone(self.tuple_shapes.entry(count).or_insert_with(|| {
            std::rc::Rc::new(Shape::new(
                String::new(),
                (0..count).map(|i| i.to_string()).collect(),
                String::new(),
                String::new(),
            ))
        }))
    }

    /// Bind `var` in the innermost scope.
    #[inline(always)]
    pub(super) fn bind(&mut self, var: Var, value: Value, mutable: bool) {
        self.bind_at(self.slot_of(var), var.name, value, mutable);
    }

    /// Bind the variable called `name`, in the innermost scope, at `at`.
    pub(super) fn bind_at(&mut self, at: usize, name: u32, value: Value, mutable: bool) {
        let Some(scope) = self.scopes.last_mut() else {
            return;
        };
        let before = scope.bound;
        let slot = Slot {
            value: Some(value),
            name,
            mutable,
            bound: true,
        };
        match self.slots.get_mut(at) {
            Some(found) => {
                scope.bound += usize::from(!found.bound);
                *found = slot;
            }
            None => {
                // A pattern may bind its names in another order than the
                // alternative before it, which failed part way.
                while self.slots.len() < at {
                    self.slots.push(Slot::unbound());
                }
                self.slots.push(slot);
                scope.bound += 1;
            }
        }
        // The variable and the room its scope's table grew by (v0.79).
        if self.counting() {
            let bound = self.scopes.last().map_or(0, |scope| scope.bound);
            self.account_binding(name, table_room(bound) - table_room(before));
        }
    }
}

/// The steps following `path` costs (limits): one per 16 of its steps,
/// and, for a step through a map, one per 1,024 bytes of its key, which
/// the lookup compares.
pub(super) fn path_cost(path: &[RefStep]) -> u64 {
    let keys: u64 = path
        .iter()
        .map(|step| match step {
            RefStep::Key(key) => match &**key {
                super::value::MapKey::Str(text) => text.len() as u64 / 1024,
                _ => 0,
            },
            RefStep::At(_) => 0,
        })
        .sum();
    path.len() as u64 / 16 + keys
}
