//! Running the map methods (v0.19). The receiver arrives as a loan of a
//! named map (`&m` / `&mut m`), or as an owned temporary for a reading
//! method called on a value with no name.

use std::collections::BTreeMap;

use super::budget::{self, MAP_NODE_BYTES, VALUE_BYTES};
use super::value::{MapKey, Value};
use super::{Rt, Vm};
use crate::ast::*;
use crate::span::Span;

impl Vm<'_> {
    pub(super) fn map_builtin(&mut self, which: Builtin, span: Span) -> Rt<Value> {
        let value = match which {
            Builtin::MapInsert => self.pop(span)?,
            _ => Value::Bool(false),
        };
        let key = match which {
            Builtin::MapInsert | Builtin::MapRemove | Builtin::MapGet | Builtin::MapHas => {
                let key = self.pop(span)?;
                Some(
                    MapKey::from_value(key)
                        .ok_or_else(|| self.internal(span, "map key is not int or string"))?,
                )
            }
            _ => None,
        };
        let receiver = self.pop(span)?;
        let mut grown = 0;
        let found = self.with_map(receiver, span, |map| match (which, key) {
            (Builtin::MapInsert, Some(key)) => {
                let before = map.len();
                let old = map.insert(key, value);
                if map.len() > before {
                    grown = VALUE_BYTES
                        + (budget::nodes(map.len()) - budget::nodes(before)) * MAP_NODE_BYTES;
                }
                Found::Maybe(old)
            }
            (Builtin::MapRemove, Some(key)) => {
                let removed = map.remove(&key);
                // An emptied map gives its last node back (limits).
                if map.is_empty() {
                    *map = std::collections::BTreeMap::new();
                }
                Found::Maybe(removed)
            }
            (Builtin::MapGet, Some(key)) => Found::Maybe(map.get(&key).cloned()),
            (Builtin::MapHas, Some(key)) => Found::Plain(Value::Bool(map.contains_key(&key))),
            (Builtin::MapLen, _) => Found::Len(map.len()),
            (Builtin::MapKeys, _) => {
                Found::Plain(Value::Array(map.keys().map(MapKey::to_value).collect()))
            }
            (Builtin::MapValues, _) => Found::Plain(Value::Array(map.values().cloned().collect())),
            _ => Found::Bad,
        })?;
        // A new entry's place, and its node when it needs a new one: at
        // once (v0.84).
        self.budget.add(grown);
        match found {
            Found::Maybe(Some(v)) => self.variant("Option.Some", vec![v], span),
            Found::Maybe(None) => self.variant("Option.None", Vec::new(), span),
            Found::Plain(v) => Ok(v),
            Found::Len(n) => i64::try_from(n)
                .map(Value::Int)
                .map_err(|_| self.overflow(span, "len")),
            Found::Bad => Err(self.internal(span, "not a map method")),
        }
    }

    /// Run `work` on the map a receiver stands for.
    fn with_map<R>(
        &mut self,
        receiver: Value,
        span: Span,
        work: impl FnOnce(&mut BTreeMap<MapKey, Value>) -> R,
    ) -> Rt<R> {
        match receiver {
            Value::Map(mut map) => Ok(work(&mut map)),
            Value::Ref { slot, name, path } => match self.value_at_mut(slot, &path) {
                Some(Value::Map(map)) => Ok(work(map)),
                _ => Err(self.internal(span, &format!("loan of `{name}` is not a live map"))),
            },
            _ => Err(self.internal(span, "map method on a value that is not a map")),
        }
    }
}

/// What a map method produced, before it becomes a SARFAR value.
enum Found {
    Maybe(Option<Value>),
    Plain(Value),
    Len(usize),
    Bad,
}
