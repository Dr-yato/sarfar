//! Run-time values.
//!
//! Recursive enums (v0.13) make values as deep as the program likes, for
//! example a list of 100000 `Cons` cells. Every walk over a whole value here
//! (clone, drop, equality, printing) uses an explicit stack, so the depth of a
//! value is limited by memory, not by the host thread's stack.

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
    Range(super::ranges::RangeVal),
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
    /// A loan of the binding `name` in `scopes[scope]`, or of the part at
    /// `path` inside it (array elements and struct fields by position, map
    /// values by key). Only ever stored in a parameter slot, a borrow local,
    /// or a `&mut` loop variable. The borrow checker guarantees the owner's
    /// scope outlives the loan and that no one else touches the owner while
    /// it exists, so the path stays in bounds and its keys stay in the map.
    Ref {
        scope: usize,
        name: String,
        path: Vec<RefStep>,
    },
    /// A secret value (v0.76): `secret(v)`. Only `reveal` takes it out;
    /// every rendering of a value writes it as [`SECRET_MARK`], and the
    /// output of the program refuses it (`crate::secrets`).
    Secret(Box<Value>),
}

/// How a secret is written wherever the interpreter or a tool renders a
/// value for a person: a diagnostic, a test report, `redact` (v0.76).
pub(crate) const SECRET_MARK: &str = "<secret>";

/// One step of a loan's path inside its owner.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum RefStep {
    /// An array element or a struct field, by position.
    At(usize),
    /// The value of a map's entry (v0.51, `for key, value in &mut m`).
    Key(MapKey),
}

/// What a function value calls: the compiled function at `func`, with
/// `captured` bound before the arguments. Every call binds a fresh copy of
/// the captured values.
pub(super) struct Closure {
    pub(super) func: usize,
    pub(super) captured: Vec<Value>,
    /// The declared function's name; `None` for a closure.
    pub(super) name: Option<String>,
}

/// A map key. `int` and `string` only, and `date` since v0.73, so keys
/// have an order. One map holds keys of one kind.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum MapKey {
    Int(i64),
    Str(String),
    Date(crate::date::Date),
}

impl MapKey {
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
        let mut pending = std::mem::take(&mut self.0);
        while let Some(value) = pending.pop() {
            match value {
                // Taking the children first leaves `fields` empty, so its own
                // drop does not recurse.
                Value::Struct { mut fields, .. } => pending.append(&mut fields.0),
                Value::Array(items) => pending.extend(items),
                Value::Map(map) => pending.extend(map.into_values()),
                Value::Secret(inner) => pending.push(*inner),
                _ => {}
            }
        }
    }
}

/// One step of an iterative deep copy.
enum CloneTask<'a> {
    Visit(&'a Value),
    Struct(Rc<Shape>, usize),
    Array(usize),
    Map(Vec<MapKey>),
    Secret,
}

impl Clone for Value {
    /// Deep copy. Children are copied in order onto `done`, then each parent
    /// collects its last `n` results.
    fn clone(&self) -> Value {
        let mut tasks = vec![CloneTask::Visit(self)];
        let mut done: Vec<Value> = Vec::new();
        while let Some(task) = tasks.pop() {
            match task {
                CloneTask::Visit(value) => match value {
                    Value::Int(n) => done.push(Value::Int(*n)),
                    Value::Float(x) => done.push(Value::Float(*x)),
                    Value::Decimal(d) => done.push(Value::Decimal(*d)),
                    Value::Money(m) => done.push(Value::Money(*m)),
                    Value::Date(d) => done.push(Value::Date(*d)),
                    Value::Range(r) => done.push(Value::Range(*r)),
                    Value::Bool(b) => done.push(Value::Bool(*b)),
                    Value::Str(text) => done.push(Value::Str(text.clone())),
                    Value::Func(closure) => done.push(Value::Func(Rc::clone(closure))),
                    Value::Set(set) => done.push(Value::Set(set.clone())),
                    Value::Ref { scope, name, path } => done.push(Value::Ref {
                        scope: *scope,
                        name: name.clone(),
                        path: path.clone(),
                    }),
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
                },
                CloneTask::Secret => {
                    let inner = done.pop().unwrap_or(Value::Bool(false));
                    done.push(Value::Secret(Box::new(inner)));
                }
                CloneTask::Map(keys) => {
                    let values = done.split_off(done.len() - keys.len());
                    done.push(Value::Map(keys.into_iter().zip(values).collect()));
                }
                CloneTask::Array(n) => {
                    let items = done.split_off(done.len() - n);
                    done.push(Value::Array(items));
                }
                CloneTask::Struct(shape, n) => {
                    let fields = Fields(done.split_off(done.len() - n));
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
    render(value, false)
}

/// A value as it appears inside an array: strings quoted. Used where the
/// difference between `1` and `"1"` matters, as in `assert_eq` (v0.24).
/// A secret is written [`SECRET_MARK`] (v0.76).
pub(super) fn debug_value(value: &Value) -> String {
    render(value, true)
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

fn render(root: &Value, nested: bool) -> String {
    let mut out = String::new();
    let mut pieces = vec![Piece::Value(root, nested)];
    while let Some(piece) = pieces.pop() {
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
                out.push_str(&escape_display(text));
                out.push('"');
            }
            Value::Str(text) => out.push_str(text),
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
                let shown: Vec<String> = set.iter().map(MapKey::shown).collect();
                out.push('{');
                out.push_str(&shown.join(", "));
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
