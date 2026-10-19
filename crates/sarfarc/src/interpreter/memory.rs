//! Bindings, places, and loans at run time, and the built-in functions that
//! read or change them.

use super::ops::PathOp;
use super::value::{Shape, Value};
use super::{Rt, Slot, Vm};
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

impl Vm<'_> {
    pub(super) fn builtin(&mut self, which: Builtin, span: Span) -> Rt<()> {
        match which {
            Builtin::Len => {
                let len = match self.pop(span)? {
                    Value::Array(items) => items.len(),
                    Value::Str(text) => text.chars().count(),
                    _ => {
                        return Err(
                            self.internal(span, "len of a value that is not an array or string")
                        )
                    }
                };
                let len = i64::try_from(len).map_err(|_| self.overflow(span, "len"))?;
                self.stack.push(Value::Int(len));
            }
            Builtin::Push => {
                let value = self.pop(span)?;
                let items = self.loaned_array(span)?;
                items.push(value);
                let len = items.len();
                let len = i64::try_from(len).map_err(|_| self.overflow(span, "push"))?;
                self.stack.push(Value::Int(len));
            }
            Builtin::Pop => {
                let popped = self.loaned_array(span)?.pop();
                match popped {
                    Some(value) => self.stack.push(value),
                    None => {
                        return Err(self.diag(
                            ErrorId::EmptyPop,
                            span,
                            "cannot pop from an empty array",
                            Some("Check `len(xs) > 0` before calling `pop`.".into()),
                        ))
                    }
                }
            }
            Builtin::Contains => {
                let needle = self.pop(span)?;
                let Value::Array(items) = self.pop(span)? else {
                    return Err(self.internal(span, "contains on a non-array"));
                };
                let mut found = false;
                for item in &items {
                    if self.values_equal(item, &needle, span)? {
                        found = true;
                        break;
                    }
                }
                self.stack.push(Value::Bool(found));
            }
            Builtin::Slice => {
                let end = self.pop_int(span)?;
                let start = self.pop_int(span)?;
                let value = self.pop(span)?;
                let len = match &value {
                    Value::Array(items) => items.len(),
                    Value::Str(text) => text.chars().count(),
                    _ => {
                        return Err(
                            self.internal(span, "slice of a value that is not an array or string")
                        )
                    }
                };
                let range = match (usize::try_from(start), usize::try_from(end)) {
                    (Ok(s), Ok(e)) if s <= e && e <= len => s..e,
                    _ => {
                        return Err(self.diag(
                            ErrorId::IndexOob,
                            span,
                            format!("slice {start}..{end} is out of bounds for length {len}"),
                            Some("Use 0 <= start <= end <= len(x).".into()),
                        ))
                    }
                };
                let result = match value {
                    Value::Array(items) => Value::Array(items[range].to_vec()),
                    Value::Str(text) => {
                        Value::Str(text.chars().skip(range.start).take(range.len()).collect())
                    }
                    _ => unreachable!("checked above"),
                };
                self.stack.push(result);
            }
        }
        Ok(())
    }

    /// The array a `&mut` loan on top of the stack points at.
    pub(super) fn loaned_array(&mut self, span: Span) -> Rt<&mut Vec<Value>> {
        let Value::Ref { scope, name, path } = self.pop(span)? else {
            return Err(self.internal(span, "mutating built-in without a loan"));
        };
        if !matches!(self.value_at(scope, &name, &path), Some(Value::Array(_))) {
            return Err(self.internal(span, &format!("loan of `{name}` is not a live array")));
        }
        match self.value_at_mut(scope, &name, &path) {
            Some(Value::Array(items)) => Ok(items),
            _ => unreachable!("checked just above"),
        }
    }

    /// Index of the innermost scope that defines `name`.
    pub(super) fn find_slot(&self, name: &str) -> Option<usize> {
        (0..self.scopes.len())
            .rev()
            .find(|&i| self.scopes[i].contains_key(name))
    }

    /// Follow a loan to the binding that owns the value, and the element path.
    pub(super) fn owner(&self, scope: usize, name: &str) -> (usize, String, Vec<usize>) {
        match self.scopes[scope]
            .get(name)
            .and_then(|slot| slot.value.as_ref())
        {
            Some(Value::Ref { scope, name, path }) => (*scope, name.clone(), path.clone()),
            _ => (scope, name.to_string(), Vec::new()),
        }
    }

    pub(super) fn value_at(&self, scope: usize, owner: &str, path: &[usize]) -> Option<&Value> {
        let mut value = self.scopes.get(scope)?.get(owner)?.value.as_ref()?;
        for &i in path {
            match value {
                Value::Array(items) => value = items.get(i)?,
                Value::Struct { fields, .. } => value = fields.get(i)?,
                _ => return None,
            }
        }
        Some(value)
    }

    pub(super) fn value_at_mut(
        &mut self,
        scope: usize,
        owner: &str,
        path: &[usize],
    ) -> Option<&mut Value> {
        let mut value = self.scopes.get_mut(scope)?.get_mut(owner)?.value.as_mut()?;
        for &i in path {
            match value {
                Value::Array(items) => value = items.get_mut(i)?,
                Value::Struct { fields, .. } => value = fields.get_mut(i)?,
                _ => return None,
            }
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
        match self.value_at(scope, &owner, &path) {
            Some(value) => Ok(value.clone()),
            None if borrowed => {
                Err(self.internal(span, &format!("loan of `{name}` outlived its owner")))
            }
            None => Err(self.internal(span, &format!("use of moved value `{name}`"))),
        }
    }

    /// Where an assignment to `name` writes: the owner (and element) when `name`
    /// is a loan. Writing through `&mut` skips the `mut` check; the checker allowed it.
    pub(super) fn writable(&mut self, name: &str, span: Span) -> Rt<(usize, String, Vec<usize>)> {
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
    /// against the array it selects from, outermost first.
    pub(super) fn place_assign(
        &mut self,
        name: &str,
        path: &[PathOp],
        indexes: &[i64],
        value: Value,
        span: Span,
    ) -> Rt<()> {
        let (scope, owner, mut resolved) = self.writable(name, span)?;
        self.resolve_path(scope, &owner, &mut resolved, path, indexes, span)?;
        match self.value_at_mut(scope, &owner, &resolved) {
            Some(target) => {
                *target = value;
                Ok(())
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
        resolved: &mut Vec<usize>,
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
            resolved.push(position);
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
