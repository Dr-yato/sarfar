//! Bindings, places, and loans at run time, and the built-in functions that
//! read or change them.

use super::ops::PathOp;
use super::value::{RefStep, Shape, Value};
use super::{Rt, Slot, Vm};
use crate::diagnostics::ErrorId;
use crate::span::Span;

impl Vm<'_> {
    /// Index of the innermost scope that defines `name`.
    pub(super) fn find_slot(&self, name: &str) -> Option<usize> {
        (0..self.scopes.len())
            .rev()
            .find(|&i| self.scopes[i].contains_key(name))
    }

    /// Follow a loan to the binding that owns the value, and the element path.
    pub(super) fn owner(&self, scope: usize, name: &str) -> (usize, String, Vec<RefStep>) {
        match self.scopes[scope]
            .get(name)
            .and_then(|slot| slot.value.as_ref())
        {
            Some(Value::Ref { scope, name, path }) => (*scope, name.clone(), path.clone()),
            _ => (scope, name.to_string(), Vec::new()),
        }
    }

    pub(super) fn value_at(&self, scope: usize, owner: &str, path: &[RefStep]) -> Option<&Value> {
        let mut value = self.scopes.get(scope)?.get(owner)?.value.as_ref()?;
        for step in path {
            value = match (value, step) {
                (Value::Array(items), RefStep::At(i)) => items.get(*i)?,
                (Value::Struct { fields, .. }, RefStep::At(i)) => fields.get(*i)?,
                (Value::Map(map), RefStep::Key(key)) => map.get(key)?,
                // A struct inside a decoded secret (v0.77): its
                // invariants read its own fields through this step.
                (Value::Secret(inner), RefStep::At(0)) => inner,
                _ => return None,
            };
        }
        Some(value)
    }

    pub(super) fn value_at_mut(
        &mut self,
        scope: usize,
        owner: &str,
        path: &[RefStep],
    ) -> Option<&mut Value> {
        let mut value = self.scopes.get_mut(scope)?.get_mut(owner)?.value.as_mut()?;
        for step in path {
            value = match (value, step) {
                (Value::Array(items), RefStep::At(i)) => items.get_mut(*i)?,
                (Value::Struct { fields, .. }, RefStep::At(i)) => fields.get_mut(*i)?,
                (Value::Map(map), RefStep::Key(key)) => map.get_mut(key)?,
                _ => return None,
            };
        }
        Some(value)
    }

    pub(super) fn lookup(&mut self, name: &str, span: Span, take: bool) -> Rt<Value> {
        let Some(scope) = self.find_slot(name) else {
            return Err(self.internal(span, &format!("undefined name `{name}` at runtime")));
        };
        let borrowed = matches!(
            self.scopes[scope]
                .get(name)
                .and_then(|slot| slot.value.as_ref()),
            Some(Value::Ref { .. })
        );
        if take && !borrowed {
            return match self.scopes[scope]
                .get_mut(name)
                .and_then(|slot| slot.value.take())
            {
                Some(value) => Ok(value),
                None => Err(self.internal(span, &format!("use of moved value `{name}`"))),
            };
        }
        // Reading through a loan copies; nothing is ever moved out of a loan.
        let (scope, owner, path) = self.owner(scope, name);
        match self.value_at(scope, &owner, &path).cloned() {
            Some(value) => {
                self.charge(&value);
                Ok(value)
            }
            None if borrowed => {
                Err(self.internal(span, &format!("loan of `{name}` outlived its owner")))
            }
            None => Err(self.internal(span, &format!("use of moved value `{name}`"))),
        }
    }

    /// Where an assignment to `name` writes: the owner (and element) when `name`
    /// is a loan. Writing through `&mut` skips the `mut` check; the checker allowed it.
    pub(super) fn writable(&mut self, name: &str, span: Span) -> Rt<(usize, String, Vec<RefStep>)> {
        let Some(scope) = self.find_slot(name) else {
            return Err(self.internal(span, &format!("assignment to unknown name `{name}`")));
        };
        let slot = &self.scopes[scope][name];
        if matches!(slot.value, Some(Value::Ref { .. })) {
            return Ok(self.owner(scope, name));
        }
        if !slot.mutable {
            return Err(self.diag(
                ErrorId::ImmutableAssign,
                span,
                format!("cannot assign to `{name}` because it is not mutable"),
                Some(format!("Declare it with `mut {name} := ...`.")),
            ));
        }
        Ok((scope, name.to_string(), Vec::new()))
    }

    pub(super) fn assign(&mut self, name: &str, value: Value, span: Span) -> Rt<()> {
        let (scope, owner, path) = self.writable(name, span)?;
        if path.is_empty() {
            if let Some(slot) = self.scopes[scope].get_mut(&owner) {
                slot.value = Some(value);
                return Ok(());
            }
        } else if let Some(target) = self.value_at_mut(scope, &owner, &path) {
            *target = value;
            return Ok(());
        }
        Err(self.internal(span, &format!("loan of `{name}` outlived its owner")))
    }

    /// Write the place `name` followed by `path`. Every index is bounds-checked
    /// against the array it selects from, outermost first. Returns where it
    /// wrote (v0.74): the owner's scope and name, the whole path inside it,
    /// and how many of its last steps `path` added.
    pub(super) fn place_assign(
        &mut self,
        name: &str,
        path: &[PathOp],
        indexes: &[i64],
        value: Value,
        span: Span,
    ) -> Rt<(usize, String, Vec<RefStep>, usize)> {
        let (scope, owner, mut resolved) = self.writable(name, span)?;
        let base = resolved.len();
        self.resolve_path(scope, &owner, &mut resolved, path, indexes, span)?;
        match self.value_at_mut(scope, &owner, &resolved) {
            Some(target) => {
                *target = value;
                let own = resolved.len() - base;
                Ok((scope, owner, resolved, own))
            }
            None => Err(self.internal(span, &format!("loan of `{name}` outlived its owner"))),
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
        scope: usize,
        owner: &str,
        resolved: &mut Vec<RefStep>,
        path: &[PathOp],
        indexes: &[i64],
        span: Span,
    ) -> Rt<()> {
        let mut next_index = indexes.iter();
        for op in path {
            let position = match (op, self.value_at(scope, owner, resolved)) {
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
        shape
            .fields
            .iter()
            .position(|name| name == field)
            .ok_or_else(|| {
                self.internal(
                    span,
                    &format!("struct `{}` has no field `{field}`", shape.name),
                )
            })
    }

    pub(super) fn bind(&mut self, name: &str, value: Value, mutable: bool) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(
                name.to_string(),
                Slot {
                    value: Some(value),
                    mutable,
                },
            );
        }
    }
}
