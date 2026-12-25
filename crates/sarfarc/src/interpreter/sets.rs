//! Running the set methods (v0.38). The receiver arrives as a loan of a
//! named set (`&s` / `&mut s`), or as an owned temporary for a reading
//! method called on a value with no name; the other set of `union`,
//! `intersection`, and `difference` arrives as a loan too.

use std::collections::BTreeSet;

use super::budget::{self, SET_NODE_BYTES};
use super::value::{set_weight, MapKey, Value};
use super::{Rt, Vm};
use crate::ast::*;
use crate::span::Span;

impl Vm<'_> {
    pub(super) fn set_builtin(&mut self, which: Builtin, span: Span) -> Rt<Value> {
        let arg = match which {
            Builtin::SetLen | Builtin::SetValues => None,
            _ => Some(self.pop(span)?),
        };
        let receiver = self.pop(span)?;
        match which {
            Builtin::SetUnion | Builtin::SetIntersection | Builtin::SetDifference => {
                let other = self.set_copy(arg.unwrap_or(Value::Bool(false)), span)?;
                let mine = self.set_copy(receiver, span)?;
                // Under a step limit (v0.40), reading both sets counts, as
                // `sort` counts its elements; the result counts as it is built.
                self.charge_steps(set_weight(&mine) + set_weight(&other));
                let result: BTreeSet<MapKey> = match which {
                    Builtin::SetUnion => mine.union(&other).cloned().collect(),
                    Builtin::SetIntersection => mine.intersection(&other).cloned().collect(),
                    _ => mine.difference(&other).cloned().collect(),
                };
                Ok(Value::Set(result))
            }
            Builtin::SetLen => {
                let len = self.with_set(receiver, span, |set| set.len())?;
                i64::try_from(len)
                    .map(Value::Int)
                    .map_err(|_| self.overflow(span, "len"))
            }
            Builtin::SetValues => {
                let set = self.set_copy(receiver, span)?;
                Ok(Value::Array(set.iter().map(MapKey::to_value).collect()))
            }
            Builtin::SetInsert | Builtin::SetRemove | Builtin::SetHas => {
                let key = arg
                    .and_then(MapKey::from_value)
                    .ok_or_else(|| self.internal(span, "set value is not int or string"))?;
                let mut grown = 0;
                let found = self.with_set(receiver, span, |set| match which {
                    Builtin::SetInsert => {
                        let before = budget::nodes(set.len());
                        let new = set.insert(key);
                        grown = (budget::nodes(set.len()) - before) * SET_NODE_BYTES;
                        new
                    }
                    Builtin::SetRemove => {
                        let removed = set.remove(&key);
                        // An emptied set gives its last node back (limits).
                        if set.is_empty() {
                            *set = std::collections::BTreeSet::new();
                        }
                        removed
                    }
                    _ => set.contains(&key),
                })?;
                self.budget.add(grown);
                Ok(Value::Bool(found))
            }
            _ => Err(self.internal(span, "not a set method")),
        }
    }

    /// Run `work` on the set a receiver stands for, in place.
    fn with_set<R>(
        &mut self,
        receiver: Value,
        span: Span,
        work: impl FnOnce(&mut BTreeSet<MapKey>) -> R,
    ) -> Rt<R> {
        match receiver {
            Value::Set(mut set) => Ok(work(&mut set)),
            Value::Ref { slot, name, path } => match self.value_at_mut(slot, &path) {
                Some(Value::Set(set)) => Ok(work(set)),
                _ => Err(self.internal(span, &format!("loan of `{name}` is not a live set"))),
            },
            _ => Err(self.internal(span, "set method on a value that is not a set")),
        }
    }

    /// A copy of the set a value or a loan stands for.
    fn set_copy(&mut self, value: Value, span: Span) -> Rt<BTreeSet<MapKey>> {
        self.with_set(value, span, |set| set.clone())
    }
}
