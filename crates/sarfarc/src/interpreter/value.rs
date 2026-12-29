//! Run-time values.
//!
//! Recursive enums (v0.13) make values as deep as the program likes, for
//! example a list of 100000 `Cons` cells. Every walk over a whole value here
//! (clone, drop, equality, printing) uses an explicit stack, so the depth of a
//! value is limited by memory, not by the host thread's stack.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::{Deref, DerefMut};
use std::rc::Rc;

/// A struct's name and field names in declaration order. Shared by every
/// value of that struct. An enum variant is a shape named `Enum.Variant`.
#[derive(Debug, PartialEq)]
pub(super) struct Shape {
    pub(super) name: String,
    pub(super) fields: Vec<String>,
    /// How a value prints: the name as declared, so an item of a file
    /// reached through an import alias (v0.53), named `shapes.Circle` in
    /// the program, prints as `Circle(...)` however it was imported.
    pub(super) display: String,
    /// The type whose methods a value of this shape has (v0.56): the
    /// struct, or a variant's enum, as named in the program. Empty for a
    /// tuple.
    pub(super) owner: String,
    /// Each field's position by name, for a shape of more than
    /// [`Shape::SCANNED`] fields (v0.79): finding the last of 20,000
    /// fields costs what finding the first does.
    pub(super) index: std::collections::HashMap<String, usize>,
    /// For a variant of an enum whose variants all have no fields: its
    /// position among those (v0.93, `Vm::tags`). It takes the place of its
    /// value in a register.
    pub(super) tag: Option<u32>,
}

impl Shape {
    /// Up to this many fields, a field is found by looking at each.
    pub(super) const SCANNED: usize = 8;

    pub(super) fn new(name: String, fields: Vec<String>, display: String, owner: String) -> Shape {
        let index = if fields.len() > Shape::SCANNED {
            fields
                .iter()
                .enumerate()
                .map(|(i, field)| (field.clone(), i))
                .collect()
        } else {
            std::collections::HashMap::new()
        };
        Shape {
            name,
            fields,
            display,
            owner,
            index,
            tag: None,
        }
    }

    /// The position of the field `field`.
    pub(super) fn position(&self, field: &str) -> Option<usize> {
        if self.fields.len() > Shape::SCANNED {
            self.index.get(field).copied()
        } else {
            self.fields.iter().position(|name| name == field)
        }
    }
}

pub(super) enum Value {
    Int(i64),
    /// Always finite (v0.26).
    Float(f64),
    /// Exact base 10 (v0.30).
    Decimal(crate::decimal::Dec),
    /// An exact amount in one currency (v0.46).
    Money(crate::money::Money),
    /// A calendar day (v0.73). Copied.
    Date(crate::date::Date),
    /// `a..b`, `a..=b`, or a stepped range (v0.58). Copied.
    Range(Box<super::ranges::RangeVal>),
    Bool(bool),
    Str(String),
    Array(Vec<Value>),
    /// Field values in the shape's declaration order.
    Struct {
        shape: Rc<Shape>,
        fields: Fields,
    },
    /// `Map[K, V]` (v0.19), kept in key order.
    Map(BTreeMap<MapKey, Value>),
    /// `Set[T]` (v0.38), kept in order.
    Set(BTreeSet<MapKey>),
    /// A function value (v0.25): a declared function, or a closure with the
    /// values it captured. Immutable, so copies share it.
    Func(Rc<Closure>),
    /// A loan of the variable in `slots[slot]`, which the program calls
    /// `name`, or of the part at `path` inside it (array elements and struct fields by position, map
    /// values by key). Only ever stored in a parameter slot, a borrow local,
    /// or a `&mut` loop variable. The borrow checker guarantees the owner's
    /// scope outlives the loan and that no one else touches the owner while
    /// it exists, so the path stays in bounds and its keys stay in the map.
    Ref {
        slot: usize,
        name: Name,
        path: Steps,
    },
    /// A secret value (v0.76): `secret(v)`. Only `reveal` takes it out;
    /// every rendering of a value writes it as [`SECRET_MARK`], and the
    /// output of the program refuses it (`crate::secrets`).
    Secret(Box<Value>),
}

/// How a secret is written wherever the interpreter or a tool renders a
/// value for a person: a diagnostic, a test report, `redact` (v0.76).
pub(crate) const SECRET_MARK: &str = "<secret>";

/// A variable's name, shared by everything that mentions it. One pointer
/// wide, so that a loan is no larger than other values (v0.83).
pub(super) type Name = Rc<String>;

/// A loan's path inside its owner: nothing for the variable itself, which
/// is what most loans lend (v0.83).
#[derive(Default)]
// Boxed on purpose: a loan must fit in a value. Shared by loans of one part in
// a run that counts nothing ([`Steps::shared`]).
#[allow(clippy::rc_buffer)]
pub(super) struct Steps(Option<Rc<Vec<RefStep>>>);

impl Steps {
    pub(super) fn push(&mut self, step: RefStep) {
        Rc::make_mut(self.0.get_or_insert_with(Rc::default)).push(step);
    }

    /// The same path, not a copy of it (v0.93: for a run that does not count
    /// memory, where the room a copy has shows nowhere).
    #[inline(always)]
    pub(super) fn shared(&self) -> Steps {
        Steps(self.0.clone())
    }

    /// Make the last step, a position, another one, when nothing else has this
    /// path and it has `len` steps (v0.93).
    #[inline(always)]
    pub(super) fn turn_to(&mut self, len: usize, position: usize) -> bool {
        match self.0.as_mut().and_then(Rc::get_mut) {
            Some(steps) if steps.len() == len => {
                if let Some(RefStep::At(last)) = steps.last_mut() {
                    *last = position;
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    /// The path with one more step, in one block of its size (v0.84: for a
    /// run that does not count memory, where the room shows nowhere).
    pub(super) fn with(&self, step: RefStep) -> Steps {
        let mut steps = Vec::with_capacity(self.len() + 1);
        steps.extend_from_slice(self);
        steps.push(step);
        Steps(Some(Rc::new(steps)))
    }

    /// The steps it has room for, which the memory count includes.
    pub(super) fn capacity(&self) -> usize {
        self.0.as_ref().map_or(0, |steps| steps.capacity())
    }
}

impl Clone for Steps {
    fn clone(&self) -> Steps {
        Steps::from(&self[..])
    }
}

impl From<&[RefStep]> for Steps {
    fn from(steps: &[RefStep]) -> Steps {
        if steps.is_empty() {
            Steps(None)
        } else {
            Steps(Some(Rc::new(steps.to_vec())))
        }
    }
}

impl Deref for Steps {
    type Target = [RefStep];

    fn deref(&self) -> &[RefStep] {
        match &self.0 {
            Some(steps) => steps,
            None => &[],
        }
    }
}

/// One step of a loan's path inside its owner.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum RefStep {
    /// An array element or a struct field, by position.
    At(usize),
    /// The value of a map's entry (v0.51, `for key, value in &mut m`).
    /// The key is shared, never copied, by every loan that names it
    /// (limits: a loan of a value under a key of 64 MB copied the key at
    /// every use).
    Key(std::rc::Rc<MapKey>),
}

/// What a function value calls: the compiled function at `func`, with
/// `captured` bound before the arguments. Every call binds a fresh copy of
/// the captured values.
pub(super) struct Closure {
    pub(super) func: usize,
    pub(super) captured: Vec<Value>,
    /// The declared function's name; `None` for a closure.
    pub(super) name: Option<String>,
    /// The last memory count that counted the captured values (v0.79):
    /// copies share them, so each count visits them once.
    pub(super) counted: std::cell::Cell<u64>,
}

/// A map key. `int` and `string` only, and `date` since v0.73, so keys
/// have an order. One map holds keys of one kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum MapKey {
    Int(i64),
    Str(String),
    Date(crate::date::Date),
}

impl PartialOrd for MapKey {
    #[inline(always)]
    fn partial_cmp(&self, other: &MapKey) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for MapKey {
    /// In the order of the kinds, as a derived one, with numbers first: a
    /// lookup compares about twenty times (v0.89).
    #[inline(always)]
    fn cmp(&self, other: &MapKey) -> Ordering {
        match (self, other) {
            (MapKey::Int(a), MapKey::Int(b)) => a.cmp(b),
            (a, b) => a.cmp_other(b),
        }
    }
}

impl MapKey {
    #[inline(never)]
    fn cmp_other(&self, other: &MapKey) -> Ordering {
        match (self, other) {
            (MapKey::Str(a), MapKey::Str(b)) => a.as_bytes().cmp(b.as_bytes()),
            (MapKey::Date(a), MapKey::Date(b)) => a.cmp(b),
            (MapKey::Int(a), MapKey::Int(b)) => a.cmp(b),
            (MapKey::Int(_), _) | (MapKey::Str(_), MapKey::Date(_)) => Ordering::Less,
            _ => Ordering::Greater,
        }
    }

    pub(super) fn from_value(value: Value) -> Option<MapKey> {
        match value {
            Value::Int(n) => Some(MapKey::Int(n)),
            Value::Str(s) => Some(MapKey::Str(s)),
            Value::Date(d) => Some(MapKey::Date(d)),
            _ => None,
        }
    }

    pub(super) fn to_value(&self) -> Value {
        match self {
            MapKey::Int(n) => Value::Int(*n),
            MapKey::Str(s) => Value::Str(s.clone()),
            MapKey::Date(d) => Value::Date(*d),
        }
    }

    /// The key as a map or a set prints it: strings quoted.
    pub(super) fn shown(&self) -> String {
        match self {
            MapKey::Int(n) => n.to_string(),
            MapKey::Str(s) => format!("\"{}\"", escape_display(s)),
            MapKey::Date(d) => d.to_text(),
        }
    }
}

/// The fields of a struct or variant value. Dropping them tears the whole
/// subtree down iteratively.
pub(super) struct Fields(pub(super) Vec<Value>);

impl Deref for Fields {
    type Target = Vec<Value>;

    fn deref(&self) -> &Vec<Value> {
        &self.0
    }
}

impl DerefMut for Fields {
    fn deref_mut(&mut self) -> &mut Vec<Value> {
        &mut self.0
    }
}

impl Drop for Fields {
    fn drop(&mut self) {
        // Fields that hold no other value need no list (v0.84).
        if !self.0.iter().all(Value::holds_none) {
            drop_all(std::mem::take(&mut self.0));
        }
    }
}

/// A closure's captured values are dropped without recursion too
/// (limits: a chain of 4 million closures, each holding the one before,
/// overflowed the stack when the last was dropped).
impl Drop for Closure {
    fn drop(&mut self) {
        drop_all(std::mem::take(&mut self.captured));
    }
}

impl Value {
    /// Whether dropping the value drops no other value of the program.
    fn holds_none(&self) -> bool {
        match self {
            Value::Array(items) => items.is_empty(),
            Value::Struct { fields, .. } => fields.is_empty(),
            Value::Map(_) | Value::Func(_) | Value::Secret(_) => false,
            _ => true,
        }
    }
}

/// Drop `pending` and everything inside it with an explicit stack.
fn drop_all(mut pending: Vec<Value>) {
    while let Some(value) = pending.pop() {
        match value {
            // Taking the children first leaves `fields` empty, so its own
            // drop does not recurse.
            Value::Struct { mut fields, .. } => pending.append(&mut fields.0),
            Value::Array(items) => pending.extend(items),
            Value::Map(map) => pending.extend(map.into_values()),
            Value::Secret(inner) => pending.push(*inner),
            // The last copy of a closure gives up its captured values here.
            Value::Func(closure) => {
                if let Ok(mut closure) = Rc::try_unwrap(closure) {
                    pending.append(&mut closure.captured);
                }
            }
            _ => {}
        }
    }
}

/// The last `n` values of `done`, in a list with room for them and no more.
/// The room a copy has counts against the memory limit, so it must be the
/// same with every version of the standard library: `split_off` gives a
/// list of another size in some (v0.84).
fn last(done: &mut Vec<Value>, n: usize) -> Vec<Value> {
    let mut values = Vec::with_capacity(n);
    values.extend(done.drain(done.len() - n..));
    values
}

/// One step of an iterative deep copy.
enum CloneTask<'a> {
    Visit(&'a Value),
    Struct(Rc<Shape>, usize),
    Array(usize),
    Map(Vec<MapKey>),
    Secret,
}

/// How deep a copy goes by plain calls before it keeps its own list of what
/// is left (v0.84): nearly every value is less deep, and one that is deeper
/// must not take the host thread's stack.
const COPIED_BY_CALLS: u32 = 16;

impl Clone for Value {
    /// Deep copy. Every list of the copy has room for what it holds and no
    /// more.
    #[inline(always)]
    fn clone(&self) -> Value {
        match self {
            // Most copies are of numbers.
            Value::Int(n) => Value::Int(*n),
            Value::Bool(b) => Value::Bool(*b),
            Value::Float(x) => Value::Float(*x),
            Value::Decimal(d) => Value::Decimal(*d),
            Value::Money(m) => Value::Money(*m),
            Value::Date(d) => Value::Date(*d),
            _ => self.copy(COPIED_BY_CALLS),
        }
    }
}

impl Value {
    fn copy(&self, depth: u32) -> Value {
        match self {
            Value::Int(n) => Value::Int(*n),
            Value::Bool(b) => Value::Bool(*b),
            Value::Float(x) => Value::Float(*x),
            Value::Decimal(d) => Value::Decimal(*d),
            Value::Money(m) => Value::Money(*m),
            Value::Date(d) => Value::Date(*d),
            Value::Range(r) => Value::Range(r.clone()),
            Value::Str(text) => Value::Str(text.clone()),
            Value::Func(closure) => Value::Func(Rc::clone(closure)),
            Value::Ref { slot, name, path } => Value::Ref {
                slot: *slot,
                name: Rc::clone(name),
                path: path.clone(),
            },
            Value::Set(set) => Value::Set(set.clone()),
            _ if depth == 0 => self.copy_deep(),
            Value::Array(items) => {
                Value::Array(items.iter().map(|item| item.copy(depth - 1)).collect())
            }
            Value::Struct { shape, fields } => Value::Struct {
                shape: Rc::clone(shape),
                fields: Fields(fields.iter().map(|field| field.copy(depth - 1)).collect()),
            },
            Value::Map(map) => Value::Map(
                map.iter()
                    .map(|(key, value)| (key.clone(), value.copy(depth - 1)))
                    .collect(),
            ),
            Value::Secret(inner) => Value::Secret(Box::new(inner.copy(depth - 1))),
        }
    }

    /// A copy of a value of any depth. Children are copied in order onto
    /// `done`, then each parent collects its last `n` results.
    fn copy_deep(&self) -> Value {
        let mut tasks = vec![CloneTask::Visit(self)];
        let mut done: Vec<Value> = Vec::new();
        while let Some(task) = tasks.pop() {
            match task {
                CloneTask::Visit(value) => match value {
                    Value::Array(items) => {
                        tasks.push(CloneTask::Array(items.len()));
                        tasks.extend(items.iter().rev().map(CloneTask::Visit));
                    }
                    Value::Struct { shape, fields } => {
                        tasks.push(CloneTask::Struct(Rc::clone(shape), fields.len()));
                        tasks.extend(fields.iter().rev().map(CloneTask::Visit));
                    }
                    Value::Map(map) => {
                        tasks.push(CloneTask::Map(map.keys().cloned().collect()));
                        tasks.extend(map.values().rev().map(CloneTask::Visit));
                    }
                    Value::Secret(inner) => {
                        tasks.push(CloneTask::Secret);
                        tasks.push(CloneTask::Visit(inner));
                    }
                    // Holds no other value of the program.
                    leaf => done.push(leaf.copy(0)),
                },
                CloneTask::Secret => {
                    let inner = done.pop().unwrap_or(Value::Bool(false));
                    done.push(Value::Secret(Box::new(inner)));
                }
                CloneTask::Map(keys) => {
                    let values = last(&mut done, keys.len());
                    done.push(Value::Map(keys.into_iter().zip(values).collect()));
                }
                CloneTask::Array(n) => {
                    let items = last(&mut done, n);
                    done.push(Value::Array(items));
                }
                CloneTask::Struct(shape, n) => {
                    let fields = Fields(last(&mut done, n));
                    done.push(Value::Struct { shape, fields });
                }
            }
        }
        done.pop().unwrap_or(Value::Bool(false))
    }
}

/// Bytes of text that count as one step when copied or built (v0.40).
const TEXT_PER_STEP: usize = 1024;

/// What copying or building `value` costs under a step limit, in steps on
/// top of the op that does it (v0.40): one for every value inside it (an
/// element, a field, a map entry, a set's value, at any depth) and one for
/// every 1,024 bytes of text. A number, `bool`, function, or loan costs nothing more.
/// Without this, one op could copy a million elements, and a loop of such
/// ops would run for hours inside the limit.
/// What copying a set's values costs (v0.38 sets under the v0.40 limit):
/// one per value, and one per 1,024 bytes of text.
pub(super) fn set_weight(set: &BTreeSet<MapKey>) -> u64 {
    keys_weight(set.iter())
}

/// What copying keys costs, by the rule of [`set_weight`]: a set's values,
/// or the keys a `for key, value in &mut m` loop takes (v0.51).
pub(super) fn keys_weight<'a>(keys: impl Iterator<Item = &'a MapKey>) -> u64 {
    keys.map(|key| match key {
        MapKey::Str(text) => 1 + (text.len() / TEXT_PER_STEP) as u64,
        MapKey::Int(_) | MapKey::Date(_) => 1,
    })
    .sum()
}

pub(super) fn weight(value: &Value) -> u64 {
    fn heavy(value: &Value) -> bool {
        match value {
            Value::Str(text) => text.len() >= TEXT_PER_STEP,
            Value::Array(_) | Value::Struct { .. } | Value::Map(_) | Value::Set(_) => true,
            Value::Secret(inner) => heavy(inner),
            _ => false,
        }
    }
    if !heavy(value) {
        return 0;
    }
    let mut total = 0u64;
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            Value::Str(text) => total += (text.len() / TEXT_PER_STEP) as u64,
            Value::Array(items) => {
                total += items.len() as u64;
                pending.extend(items.iter().filter(|v| heavy(v)));
            }
            Value::Struct { fields, .. } => {
                total += fields.len() as u64;
                pending.extend(fields.iter().filter(|v| heavy(v)));
            }
            Value::Map(map) => {
                total += map.len() as u64;
                for (key, value) in map {
                    if let MapKey::Str(text) = key {
                        total += (text.len() / TEXT_PER_STEP) as u64;
                    }
                    if heavy(value) {
                        pending.push(value);
                    }
                }
            }
            Value::Set(set) => total += set_weight(set),
            Value::Secret(inner) => pending.push(inner),
            _ => {}
        }
    }
    total
}

/// Why two values have no equality.
pub(super) enum Unequal {
    /// Different kinds of value, which the type checker rules out, except
    /// for those a `dyn` may hold (v0.56), which are simply unequal.
    Kinds,
    /// Money in two currencies (v0.46): `SFR-E0070`.
    Currencies(crate::money::MoneyError),
}

/// Structural equality. Two shapes with different names are two variants of
/// one enum, so they are simply unequal. Parts are compared first to last,
/// and the first difference decides, so two currencies are only an error
/// when no earlier part differs.
pub(super) fn values_equal(left: &Value, right: &Value) -> Result<bool, Unequal> {
    // The usual ones need no list of pairs (v0.84).
    match (left, right) {
        (Value::Int(a), Value::Int(b)) => return Ok(a == b),
        (Value::Bool(a), Value::Bool(b)) => return Ok(a == b),
        (Value::Str(a), Value::Str(b)) => return Ok(a == b),
        (Value::Date(a), Value::Date(b)) => return Ok(a == b),
        _ => {}
    }
    let mut pairs = vec![(left, right)];
    while let Some(pair) = pairs.pop() {
        match pair {
            (Value::Int(a), Value::Int(b)) if a != b => return Ok(false),
            (Value::Float(a), Value::Float(b)) if a != b => return Ok(false),
            (Value::Decimal(a), Value::Decimal(b)) if a.compare(*b).is_ne() => return Ok(false),
            (Value::Money(a), Value::Money(b)) => {
                if a.compare(*b).map_err(Unequal::Currencies)?.is_ne() {
                    return Ok(false);
                }
            }
            (Value::Bool(a), Value::Bool(b)) if a != b => return Ok(false),
            (Value::Str(a), Value::Str(b)) if a != b => return Ok(false),
            (Value::Date(a), Value::Date(b)) if a != b => return Ok(false),
            // Equal when written alike: the same ends, `..` or `..=`, and
            // step (v0.58).
            (Value::Range(a), Value::Range(b)) if a != b => return Ok(false),
            (Value::Int(_), Value::Int(_))
            | (Value::Float(_), Value::Float(_))
            | (Value::Decimal(_), Value::Decimal(_))
            | (Value::Bool(_), Value::Bool(_))
            | (Value::Range(_), Value::Range(_))
            | (Value::Date(_), Value::Date(_))
            | (Value::Str(_), Value::Str(_)) => {}
            // Only reached through a struct or array that holds functions:
            // two function values are equal when they are the same function
            // with no captures, or one closure value and its copies.
            (Value::Func(a), Value::Func(b)) => {
                let same = Rc::ptr_eq(a, b)
                    || (a.func == b.func && a.captured.is_empty() && b.captured.is_empty());
                if !same {
                    return Ok(false);
                }
            }
            (Value::Array(a), Value::Array(b)) => {
                if a.len() != b.len() {
                    return Ok(false);
                }
                pairs.extend(a.iter().zip(b.iter()).rev());
            }
            (
                Value::Struct {
                    shape: sa,
                    fields: a,
                },
                Value::Struct {
                    shape: sb,
                    fields: b,
                },
            ) => {
                if sa.name != sb.name {
                    return Ok(false);
                }
                pairs.extend(a.iter().zip(b.iter()).rev());
            }
            (Value::Set(a), Value::Set(b)) => {
                if a != b {
                    return Ok(false);
                }
            }
            // v0.76: two secrets are equal when what they hold is.
            (Value::Secret(a), Value::Secret(b)) => pairs.push((a, b)),
            (Value::Map(a), Value::Map(b)) => {
                if a.len() != b.len() || !a.keys().eq(b.keys()) {
                    return Ok(false);
                }
                pairs.extend(a.values().zip(b.values()).rev());
            }
            // Two `dyn` values (v0.56), compared in generic code through a
            // type parameter, may hold different types: they are unequal.
            (a, b) if behind_dyn(a) && behind_dyn(b) => return Ok(false),
            _ => return Err(Unequal::Kinds),
        }
    }
    Ok(true)
}

/// Whether a value of this kind can be what a `dyn` holds: a struct or
/// variant, or a built-in type that can implement a trait.
fn behind_dyn(value: &Value) -> bool {
    matches!(
        value,
        Value::Struct { .. }
            | Value::Int(_)
            | Value::Float(_)
            | Value::Str(_)
            | Value::Bool(_)
            | Value::Money(_)
            | Value::Date(_)
    )
}

/// One step of iterative printing.
enum Piece<'a> {
    Text(String),
    /// A value; `true` when it sits inside an array or a struct, where
    /// strings are quoted.
    Value(&'a Value, bool),
}

/// How `echo` and interpolation print a value. A secret inside it is
/// written [`SECRET_MARK`] (v0.76): the program's own output refuses one
/// before it gets here ([`holds_secret`]), so this is how `redact` and
/// the interpreter's messages show it.
pub(super) fn display_value(value: &Value) -> String {
    render(value, false, usize::MAX)
}

/// Whether a secret is anywhere inside `value` (v0.76). A loan is not
/// followed: the interpreter loads through it before it shows a value.
pub(super) fn holds_secret(value: &Value) -> bool {
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            Value::Secret(_) => return true,
            Value::Array(items) => pending.extend(items.iter()),
            Value::Struct { fields, .. } => pending.extend(fields.iter()),
            Value::Map(map) => pending.extend(map.values()),
            _ => {}
        }
    }
    false
}

/// The most of a program value a diagnostic shows (v0.79): the rule a
/// broken contract has used since v0.74, now for every message that
/// quotes a value (`panic`, `assert_eq`, an unhandled error).
pub(super) const SHOWN_CHARS: usize = 240;

/// `text` as a diagnostic shows it: whole when short, else its first
/// [`SHOWN_CHARS`] characters and `...`.
pub(super) fn shorten_text(text: &str) -> String {
    match text.char_indices().nth(SHOWN_CHARS) {
        None => text.to_string(),
        Some((cut, _)) => format!("{}...", &text[..cut]),
    }
}

/// `display_value` as a diagnostic shows it: never more than
/// [`SHOWN_CHARS`] characters of it are built.
pub(super) fn display_short(value: &Value) -> String {
    shorten_text(&render(value, false, SHOWN_CHARS * 4 + 8))
}

/// `debug_value` as a diagnostic shows it.
pub(super) fn debug_short(value: &Value) -> String {
    shorten_text(&render(value, true, SHOWN_CHARS * 4 + 8))
}

/// How many bytes `display_value` (`nested` false) or `debug_value`
/// (`nested` true) would build, worked out without building it (v0.79):
/// text is sized before it is made, so a value that would print as
/// gigabytes is refused by a limit instead.
pub(super) fn display_len(root: &Value, nested: bool) -> u64 {
    let mut total = 0u64;
    let mut pending = vec![(root, nested)];
    let add = |total: &mut u64, n: usize| *total = total.saturating_add(n as u64);
    while let Some((value, nested)) = pending.pop() {
        match value {
            Value::Str(text) if nested => add(&mut total, escaped_len(text) + 2),
            Value::Str(text) => add(&mut total, text.len()),
            Value::Array(items) => {
                add(&mut total, 2 + 2 * items.len().saturating_sub(1));
                pending.extend(items.iter().map(|item| (item, true)));
            }
            Value::Set(set) => {
                add(&mut total, 2 + 2 * set.len().saturating_sub(1));
                for key in set {
                    add(&mut total, key_len(key));
                }
            }
            Value::Map(map) => {
                add(&mut total, 2 + 2 * map.len().saturating_sub(1));
                for (key, value) in map {
                    add(&mut total, key_len(key) + 2);
                    pending.push((value, true));
                }
            }
            Value::Struct { shape, fields } if shape.name.is_empty() => {
                add(&mut total, 2 + 2 * fields.len().saturating_sub(1));
                pending.extend(fields.iter().map(|field| (field, true)));
            }
            Value::Struct { shape, fields } if fields.is_empty() => {
                add(&mut total, shape.display.len())
            }
            Value::Struct { shape, fields } => {
                add(&mut total, shape.display.len() + 2);
                add(&mut total, 2 * fields.len().saturating_sub(1));
                for (name, field) in shape.fields.iter().zip(fields.iter()) {
                    add(&mut total, name.len() + 2);
                    pending.push((field, true));
                }
            }
            Value::Func(closure) => match &closure.name {
                Some(name) => add(&mut total, name.len() + 5),
                None => add(&mut total, 4),
            },
            Value::Ref { name, .. } => add(&mut total, name.len() + 10),
            scalar => add(&mut total, render(scalar, nested, usize::MAX).len()),
        }
    }
    total
}

fn escaped_len(text: &str) -> usize {
    text.len()
        + text
            .bytes()
            .filter(|b| matches!(b, b'\\' | b'"' | b'\n' | b'\r' | b'\t'))
            .count()
}

fn key_len(key: &MapKey) -> usize {
    match key {
        MapKey::Str(text) => escaped_len(text) + 2,
        other => other.shown().len(),
    }
}

/// The text of `root`, built until it is longer than `cap` bytes.
fn render(root: &Value, nested: bool, cap: usize) -> String {
    let mut out = String::new();
    let mut pieces = vec![Piece::Value(root, nested)];
    while let Some(piece) = pieces.pop() {
        if out.len() > cap {
            break;
        }
        let (value, nested) = match piece {
            Piece::Text(text) => {
                out.push_str(&text);
                continue;
            }
            Piece::Value(value, nested) => (value, nested),
        };
        match value {
            Value::Int(n) => out.push_str(&n.to_string()),
            // The shortest text that reads back as the same float, always
            // with a `.` or an exponent: `1.0`, `0.1`, `1e20` (v0.26).
            Value::Float(x) => out.push_str(&format!("{x:?}")),
            // Every place it has, without the `d` of a literal (v0.30).
            Value::Decimal(d) => out.push_str(&d.to_text()),
            // `USD 19.99`: the code, then every place the currency has (v0.46).
            Value::Money(m) => out.push_str(&m.to_text()),
            // ISO 8601, `2026-12-15`, inside an array too (v0.73).
            Value::Date(d) => out.push_str(&d.to_text()),
            // As written: `0..10`, `1..=5`, `step(10..=0, -2)` (v0.58).
            Value::Range(r) => out.push_str(&r.to_text()),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Str(text) if nested => {
                out.push('"');
                out.push_str(&escape_display(prefix(text, cap)));
                out.push('"');
            }
            Value::Str(text) => out.push_str(prefix(text, cap)),
            Value::Array(items) => {
                out.push('[');
                pieces.push(Piece::Text("]".into()));
                for (i, item) in items.iter().enumerate().rev() {
                    pieces.push(Piece::Value(item, true));
                    if i > 0 {
                        pieces.push(Piece::Text(", ".into()));
                    }
                }
            }
            // `{1, 2}`, with strings quoted (v0.38).
            Value::Set(set) => {
                out.push('{');
                for (i, key) in set.iter().enumerate() {
                    if out.len() > cap {
                        break;
                    }
                    if i > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(&key.shown());
                }
                out.push('}');
            }
            Value::Map(map) => {
                out.push('{');
                pieces.push(Piece::Text("}".into()));
                for (i, (key, value)) in map.iter().enumerate().rev() {
                    pieces.push(Piece::Value(value, true));
                    let shown = key.shown();
                    pieces.push(Piece::Text(format!("{shown}: ")));
                    if i > 0 {
                        pieces.push(Piece::Text(", ".into()));
                    }
                }
            }
            // A tuple (v0.32): `(1, "a")`.
            Value::Struct { shape, fields } if shape.name.is_empty() => {
                out.push('(');
                pieces.push(Piece::Text(")".into()));
                for (i, field) in fields.iter().enumerate().rev() {
                    pieces.push(Piece::Value(field, true));
                    if i > 0 {
                        pieces.push(Piece::Text(", ".into()));
                    }
                }
            }
            Value::Struct { shape, fields } if fields.is_empty() => out.push_str(&shape.display),
            Value::Struct { shape, fields } => {
                out.push_str(&shape.display);
                out.push('(');
                pieces.push(Piece::Text(")".into()));
                for (i, (name, field)) in shape.fields.iter().zip(fields.iter()).enumerate().rev() {
                    pieces.push(Piece::Value(field, true));
                    pieces.push(Piece::Text(format!("{name}: ")));
                    if i > 0 {
                        pieces.push(Piece::Text(", ".into()));
                    }
                }
            }
            Value::Func(closure) => match &closure.name {
                Some(name) => out.push_str(&format!("<fn {name}>")),
                None => out.push_str("<fn>"),
            },
            // Loads always follow a loan to its owner, so a loan is never printed.
            Value::Ref { name, .. } => out.push_str(&format!("<loan of {name}>")),
            // v0.76: never its content.
            Value::Secret(_) => out.push_str(SECRET_MARK),
        }
    }
    out
}

/// At most the first `cap` bytes of `text`, cut at a character.
fn prefix(text: &str, cap: usize) -> &str {
    if text.len() <= cap {
        return text;
    }
    let mut cut = cap;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    &text[..cut]
}

fn escape_display(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch => out.push(ch),
        }
    }
    out
}
