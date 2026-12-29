//! Running the JSON built-ins (v0.77): `from_json`, `to_json`, and
//! `to_json_numbers`, each by the [`Codec`] the type checker made for the
//! call (`types::json`). [`crate::json`] reads and writes the text; this
//! file turns its trees into values and back, and checks the invariants
//! of every struct a document was decoded into.
//!
//! A decoded value that breaks an `invariant` of its struct (v0.74) is
//! the `Err` of the decode, like every other thing wrong with a
//! document, and it names the path of the struct. The value does not
//! exist either way: the clauses run on it before the program can see it,
//! in the order a literal would check them, the innermost struct first.
//! It is not the stop of `SFR-E0105`, because the program did not build a
//! wrong value: it was handed wrong data, which it must be able to
//! refuse and report.

use std::collections::{BTreeMap, BTreeSet};

use super::ops::Clause;
use super::value::{Fields, MapKey, RefStep, Value};
use super::{FrameKind, Rt, Vm};
use crate::ast::Builtin;
use crate::diagnostics::{ErrorId, MAX_NESTING};
use crate::json::{self, Codec, Decimals, EncodeError, Key, Record, Shape, Tree};
use crate::span::Span;

/// The variable that holds a decoded value while its invariants are checked.
pub(super) const HOLDER: &str = "<json>";

/// A decoded value whose invariants are being checked (v0.77): the
/// structs in it that have invariants and are not checked yet, the next
/// one last, each by its place in the value.
pub(super) struct Decoding {
    /// The scope that holds the value, under [`HOLDER`], and its variable.
    holder: usize,
    slot: usize,
    pending: Vec<Vec<RefStep>>,
    /// The struct being checked.
    at: Vec<RefStep>,
    span: Span,
    /// The value is the rows of a statement (v0.86), which is settled when
    /// they are read: [`Vm::settle`].
    rows: bool,
}

/// What converting a tree needs along the way.
struct Building<'a> {
    codec: &'a Codec,
    defaults: &'a [Option<Value>],
    /// The place of the part being built, in the whole value.
    path: Vec<RefStep>,
    /// The structs with invariants built so far, the innermost first.
    checks: Vec<Vec<RefStep>>,
    span: Span,
}

/// What converting a value to a tree needs along the way.
struct Writing<'a> {
    codec: &'a Codec,
    which: Builtin,
    span: Span,
}

/// A document `from_json` has read (v0.77), until the value is built:
/// the tree or the error, and the default values computed so far for the
/// fields the document leaves out.
pub(super) struct Parsed {
    tree: Result<Tree, String>,
    needed: Vec<bool>,
    defaults: Vec<Option<Value>>,
}

impl Vm<'_> {
    /// `SFR-E0064` at a JSON call (v0.77): the steps a decode or an
    /// encode costs are counted before its work is done, and a call that
    /// takes the run past its limit stops there, not at the next loop.
    fn json_steps(&mut self, steps: u64, span: Span) -> Rt<()> {
        self.charge_steps(steps);
        if self.steps <= self.max_steps {
            return Ok(());
        }
        let at = self.user_span(span);
        Err(self.diag(
            ErrorId::StepLimit,
            at,
            format!(
                "stopped after {} interpreter steps; this call reads or writes more JSON than the steps left allow",
                self.max_steps
            ),
            Some(format!("A decode or an encode costs one step for every 64 bytes of text and one for every value. Read or write less at a time, or raise the limit: `sarfar test --timeout-steps N` (the default for a test is {}), or for `sarfar mcp` the `max_steps` argument (the default is {}).", crate::DEFAULT_TEST_STEPS, crate::DEFAULT_MCP_STEPS)),
        ))
    }

    /// `from_json`, first part: the text on top of the stack is read as a
    /// document of the codec's type.
    pub(super) fn json_parse(&mut self, codec: &Codec, span: Span) -> Rt<()> {
        let text = self.pop_str(span)?;
        // The work is linear in the text: under a step limit it counts,
        // before it is done.
        self.json_steps(text.len() as u64 / 64, span)?;
        let tree = json::decode(&text, codec);
        let needed = match &tree {
            Ok(tree) => json::defaults_used(tree, codec.defaults),
            Err(_) => vec![false; codec.defaults],
        };
        self.parsed.push(Parsed {
            tree,
            needed,
            defaults: vec![None; codec.defaults],
        });
        Ok(())
    }

    /// Whether the document being decoded leaves out a field whose
    /// default is `index`.
    pub(super) fn json_needs(&self, index: usize) -> bool {
        self.parsed
            .last()
            .and_then(|parsed| parsed.needed.get(index).copied())
            .unwrap_or(false)
    }

    pub(super) fn json_default(&mut self, index: usize, value: Value) {
        if let Some(slot) = self
            .parsed
            .last_mut()
            .and_then(|parsed| parsed.defaults.get_mut(index))
        {
            *slot = Some(value);
        }
    }

    /// A call of a JSON built-in: for `to_json` and `to_json_numbers` the
    /// value is on the stack; for `from_json` the document was read by
    /// [`Vm::json_parse`].
    pub(super) fn json(&mut self, which: Builtin, codec: &Codec, span: Span) -> Rt<()> {
        match which {
            Builtin::FromJson => self.decode_json(codec, span),
            _ => {
                let decimals = if which == Builtin::ToJsonNumbers {
                    Decimals::Numbers
                } else {
                    Decimals::Strings
                };
                let value = match self.pop(span)? {
                    Value::Ref { slot, name, path } => {
                        self.value_at(slot, &path).cloned().ok_or_else(|| {
                            self.internal(span, &format!("loan of `{name}` outlived its owner"))
                        })?
                    }
                    value => value,
                };
                // The net under the type checker's rule (v0.76): a value
                // that holds a secret is never written, whatever its
                // type said.
                if super::value::holds_secret(&value) {
                    return Err(self.secret_shown(&format!("`{}`", which.name()), span));
                }
                // One step for every value written, before any is.
                if self.limited() {
                    self.json_steps(super::value::weight(&value), span)?;
                }
                let mut depth = 0;
                let writing = Writing { codec, which, span };
                let tree = self.tree_of(&value, codec.root, &mut depth, &writing)?;
                // The document's tree and its text are counted before the
                // text is kept (limits): a result too large for the memory
                // limit is `SFR-E0109` at the call.
                // The value written is held here, off the stack, so it is
                // added to what a count finds.
                let held = if self.budget.limited() {
                    super::budget::size(&value) + tree_bytes(&tree)
                } else {
                    0
                };
                if self.budget.limited() {
                    self.reserve(held, which.name(), span)?;
                }
                match json::encode(&tree, codec, decimals) {
                    Ok(text) => {
                        self.json_steps(text.len() as u64 / 64, span)?;
                        if self.budget.limited() {
                            self.reserve(
                                held + super::record::text_size(text.len() as u64),
                                which.name(),
                                span,
                            )?;
                        }
                        self.stack.push(Value::Str(text));
                        Ok(())
                    }
                    Err(EncodeError::TooDeep) => Err(self.too_deep(which, span)),
                    Err(EncodeError::WrongShape) => {
                        Err(self
                            .internal(span, "a value is not of the type its JSON is written for"))
                    }
                }
            }
        }
    }

    /// `SFR-E0047`: a value nested deeper than `from_json` reads.
    fn too_deep(&self, which: Builtin, span: Span) -> Box<crate::diagnostics::Diagnostic> {
        let name = which.name();
        self.diag(
            ErrorId::InvalidArgument,
            span,
            format!("`{name}` cannot write a value whose arrays and objects are nested more than {MAX_NESTING} levels deep"),
            Some(format!("`from_json` reads at most {MAX_NESTING} levels, so `{name}` writes no more: what it writes can always be read back. Write a flat form instead: an array of the elements, each with the position of the one it belongs to.")),
        )
    }

    fn decode_json(&mut self, codec: &Codec, span: Span) -> Rt<()> {
        let Some(parsed) = self.parsed.pop() else {
            return Err(self.internal(span, "a JSON call lost the document it read"));
        };
        let tree = match parsed.tree {
            Ok(tree) => tree,
            Err(message) => return self.decode_failed(message, span),
        };
        self.built(tree, codec, &parsed.defaults, span, false)
    }

    /// The value `tree` stands for, once its invariants hold: `Result.Ok`
    /// of it on the stack, else a `Result.Err`. `rows` for the rows of a
    /// statement (v0.86).
    pub(super) fn built(
        &mut self,
        tree: Tree,
        codec: &Codec,
        defaults: &[Option<Value>],
        span: Span,
        rows: bool,
    ) -> Rt<()> {
        // The values the document will become are counted before they are
        // built (limits): a document too large for the memory limit is
        // `SFR-E0109` at the call, and no value of it is made.
        if self.budget.limited() {
            self.reserve(tree_bytes(&tree), "from_json", span)?;
        }
        let mut building = Building {
            codec,
            defaults,
            path: Vec::new(),
            checks: Vec::new(),
            span,
        };
        let value = self.value_of(tree, codec.root, &mut building)?;
        // And what was built counts as what any built-in builds.
        if self.limited() {
            self.json_steps(super::value::weight(&value), span)?;
        }
        let mut pending = building.checks;
        if pending.is_empty() {
            if rows {
                if let Err(message) = self.settle(None)? {
                    return self.decode_failed(message, span);
                }
            }
            let ok = self.variant("Result.Ok", vec![value], span)?;
            self.stack.push(ok);
            return Ok(());
        }
        // The value is kept in a scope of its own while each invariant
        // runs on a loan of its struct; nothing else can reach it.
        pending.reverse();
        let holder = self.scopes.len();
        let slot = self.slots.len();
        self.push_scope();
        self.budget.add(super::budget::extra(&value));
        self.bind_at(slot, self.holder_name, value, false);
        self.check_next(Decoding {
            holder,
            slot,
            pending,
            at: Vec::new(),
            span,
            rows,
        })
    }

    pub(super) fn decode_failed(&mut self, message: String, span: Span) -> Rt<()> {
        let err = self.variant("Result.Err", vec![Value::Str(message)], span)?;
        self.budget.add(super::budget::extra(&err));
        self.stack.push(err);
        Ok(())
    }

    /// Check the next struct of a decoded value, or, when every one held,
    /// hand the value to the program as `Result.Ok`.
    pub(super) fn check_next(&mut self, mut decoding: Decoding) -> Rt<()> {
        let span = decoding.span;
        loop {
            let Some(at) = decoding.pending.pop() else {
                let value = self
                    .slots
                    .get_mut(decoding.slot)
                    .and_then(|slot| slot.value.take());
                self.truncate_scopes(decoding.holder);
                let Some(value) = value else {
                    return Err(self.internal(span, "a decoded value was lost"));
                };
                if decoding.rows {
                    if let Err(message) = self.settle(None)? {
                        return self.decode_failed(message, span);
                    }
                }
                let ok = self.variant("Result.Ok", vec![value], span)?;
                self.budget.add(super::record::places(1));
                self.stack.push(ok);
                return Ok(());
            };
            let name = match self.value_at(decoding.slot, &at) {
                Some(Value::Struct { shape, .. }) => shape.name.clone(),
                _ => return Err(self.internal(span, "a decoded struct was lost")),
            };
            let Some(invariant) = self.invariants.get(&name) else {
                continue;
            };
            decoding.at = at.clone();
            let slot = decoding.slot;
            self.contract_frame(invariant.func, FrameKind::Decoded(Box::new(decoding)), span)?;
            self.bind(invariant.this, Value::Bool(true), false);
            return self.bind_fields(invariant, slot, HOLDER, &at, span);
        }
    }

    /// A clause of an invariant does not hold for a struct of a decoded
    /// value: the decode is an `Err` that names the struct's path and the
    /// rule, and the value is dropped.
    pub(super) fn decoded_broken(&mut self, clause: &Clause) -> Rt<()> {
        let Some(frame) = self.pop_frame() else {
            return Err(self.internal(clause.span, "a contract ended outside its frame"));
        };
        let Some(FrameKind::Decoded(decoding)) = frame.kind.map(|kind| *kind) else {
            return Err(self.internal(clause.span, "a decode ended outside its frame"));
        };
        let path = self.json_path(decoding.slot, &decoding.at);
        let message = format!(
            "{path}: this `{}` does not meet `{}`",
            clause.owner,
            super::value::shorten_text(&clause.text)
        );
        self.truncate_scopes(decoding.holder);
        self.stack.truncate(frame.stack_base);
        if decoding.rows {
            let _ = self.settle(Some("rows".to_string()))?;
        }
        self.decode_failed(message, decoding.span)
    }

    /// The JSON path of the part at `at` of the decoded value being held.
    fn json_path(&self, slot: usize, at: &[RefStep]) -> String {
        let mut path = String::from("$");
        let mut value = self.value_at(slot, &[]);
        for step in at {
            let Some(current) = value else {
                break;
            };
            let next = match (current, step) {
                (Value::Array(items), RefStep::At(i)) => {
                    path.push_str(&format!("[{i}]"));
                    items.get(*i)
                }
                (Value::Struct { shape, fields }, RefStep::At(i)) => {
                    if shape.name.is_empty() {
                        // A tuple is an array.
                        path.push_str(&format!("[{i}]"));
                    } else if shape.name != "Option.Some" {
                        // A variant is an object under its own name.
                        if let Some((_, variant)) = shape.name.rsplit_once('.') {
                            if shape.owner != shape.name {
                                path.push_str(&format!(".{variant}"));
                            }
                        }
                        if let Some(field) = shape.fields.get(*i) {
                            path.push_str(&format!(".{field}"));
                        }
                    }
                    fields.get(*i)
                }
                // A secret is the value it holds: no step of the path.
                (Value::Secret(inner), RefStep::At(0)) => Some(&**inner),
                (Value::Map(map), RefStep::Key(key)) => {
                    match &**key {
                        MapKey::Str(text) => json::path_key(&mut path, text),
                        other => path.push_str(&format!("[\"{}\"]", other.shown())),
                    }
                    map.get(&**key)
                }
                _ => None,
            };
            value = next;
        }
        if path.chars().count() > 96 {
            let head: String = path.chars().take(48).collect();
            let count = path.chars().count();
            let tail: String = path.chars().skip(count - 48).collect();
            path = format!("{head}…{tail}");
        }
        path
    }

    fn record_value(
        &mut self,
        record: &Record,
        fields: Vec<Tree>,
        building: &mut Building,
    ) -> Rt<Value> {
        let span = building.span;
        let Some(shape) = self.shapes.get(&record.name).cloned() else {
            return Err(self.internal(span, &format!("unknown struct `{}`", record.name)));
        };
        if fields.len() != record.fields.len() || shape.fields.len() != fields.len() {
            return Err(self.internal(span, "a decoded struct has the wrong fields"));
        }
        let mut values = Vec::with_capacity(fields.len());
        for (i, (tree, field)) in fields.into_iter().zip(&record.fields).enumerate() {
            if shape.fields[i] != field.name {
                return Err(self.internal(span, "a decoded struct has its fields out of order"));
            }
            building.path.push(RefStep::At(i));
            values.push(self.value_of(tree, field.shape, building)?);
            building.path.pop();
        }
        if self.invariants.contains_key(&record.name) {
            building.checks.push(building.path.clone());
        }
        Ok(Value::Struct {
            shape,
            fields: Fields(values),
        })
    }

    /// The value a decoded tree stands for.
    fn value_of(&mut self, tree: Tree, shape: usize, building: &mut Building) -> Rt<Value> {
        let span = building.span;
        let codec = building.codec;
        let wrong = |vm: &Self| vm.internal(span, "a decoded value is not of its type");
        Ok(match (&codec.shapes[shape], tree) {
            (Shape::Int, Tree::Int(n)) => Value::Int(n),
            (Shape::Float, Tree::Float(x)) if x.is_finite() => Value::Float(x),
            (Shape::Decimal, Tree::Decimal(d)) => Value::Decimal(d),
            (Shape::Money(code), Tree::Money(m)) => {
                // Once more, where the value is made: an amount in
                // another currency never becomes a `money[X]` value.
                if code.is_some_and(|code| code != m.code()) {
                    return Err(wrong(self));
                }
                Value::Money(m)
            }
            (Shape::Date, Tree::Date(d)) => Value::Date(d),
            (Shape::Str, Tree::Str(s)) => Value::Str(s),
            (Shape::Bool, Tree::Bool(b)) => Value::Bool(b),
            (Shape::Array(elem), Tree::List(items)) => {
                let mut values = Vec::with_capacity(items.len());
                for (i, item) in items.into_iter().enumerate() {
                    building.path.push(RefStep::At(i));
                    values.push(self.value_of(item, *elem, building)?);
                    building.path.pop();
                }
                Value::Array(values)
            }
            (Shape::Tuple(parts), Tree::List(items)) if parts.len() == items.len() => {
                let mut values = Vec::with_capacity(items.len());
                for (i, (item, part)) in items.into_iter().zip(parts).enumerate() {
                    building.path.push(RefStep::At(i));
                    values.push(self.value_of(item, *part, building)?);
                    building.path.pop();
                }
                // Every tuple of a size shares one shape (limits).
                Value::Struct {
                    shape: self.tuple_shape(values.len()),
                    fields: Fields(values),
                }
            }
            (Shape::Set(_), Tree::Set(keys)) => {
                Value::Set(keys.into_iter().map(map_key).collect::<BTreeSet<_>>())
            }
            (Shape::Map { value, .. }, Tree::Map(entries)) => {
                let mut map = BTreeMap::new();
                for (key, tree) in entries {
                    let key = map_key(key);
                    building
                        .path
                        .push(RefStep::Key(std::rc::Rc::new(key.clone())));
                    let item = self.value_of(tree, *value, building)?;
                    building.path.pop();
                    map.insert(key, item);
                }
                Value::Map(map)
            }
            (Shape::Option(_), Tree::None) => self.variant("Option.None", Vec::new(), span)?,
            (Shape::Option(inner), Tree::Some(tree)) => {
                building.path.push(RefStep::At(0));
                let value = self.value_of(*tree, *inner, building)?;
                building.path.pop();
                self.variant("Option.Some", vec![value], span)?
            }
            (Shape::Struct(record), Tree::Struct(fields)) => {
                self.record_value(record, fields, building)?
            }
            (Shape::Enum { variants, .. }, Tree::Variant(index, fields)) => {
                let Some(variant) = variants.get(index) else {
                    return Err(wrong(self));
                };
                self.record_value(variant, fields, building)?
            }
            // A field the document left out, whose struct declares a
            // default: a fresh copy of the value computed for this call.
            (_, Tree::Default(index)) => match building.defaults.get(index) {
                Some(Some(value)) => value.clone(),
                _ => return Err(wrong(self)),
            },
            // A secret is its plain value, wrapped (v0.76).
            (Shape::Secret(inner), Tree::Secret(tree)) => {
                building.path.push(RefStep::At(0));
                let value = self.value_of(*tree, *inner, building)?;
                building.path.pop();
                Value::Secret(Box::new(value))
            }
            _ => return Err(wrong(self)),
        })
    }

    /// The tree of a value, by its type. Every array, object, and amount
    /// is one level; a value deeper than `from_json` reads is refused
    /// here, before anything walks further down.
    fn tree_of(&self, value: &Value, shape: usize, depth: &mut u32, writing: &Writing) -> Rt<Tree> {
        let (codec, span) = (writing.codec, writing.span);
        let wrong = || self.internal(span, "a value is not of the type its JSON is written for");
        let deeper = |depth: &mut u32| -> Rt<()> {
            *depth += 1;
            if *depth > MAX_NESTING {
                return Err(self.too_deep(writing.which, span));
            }
            Ok(())
        };
        let record = |record: &Record, fields: &Fields, depth: &mut u32| -> Rt<Vec<Tree>> {
            if record.fields.len() != fields.len() {
                return Err(wrong());
            }
            let mut trees = Vec::with_capacity(fields.len());
            for (field, value) in record.fields.iter().zip(fields.iter()) {
                trees.push(self.tree_of(value, field.shape, depth, writing)?);
            }
            Ok(trees)
        };
        let tree = match (&codec.shapes[shape], value) {
            (Shape::Int, Value::Int(n)) => Tree::Int(*n),
            (Shape::Float, Value::Float(x)) => Tree::Float(*x),
            (Shape::Decimal, Value::Decimal(d)) => Tree::Decimal(*d),
            (Shape::Money(code), Value::Money(m)) => {
                if code.is_some_and(|code| code != m.code()) {
                    return Err(wrong());
                }
                Tree::Money(*m)
            }
            (Shape::Date, Value::Date(d)) => Tree::Date(*d),
            (Shape::Str, Value::Str(s)) => Tree::Str(s.clone()),
            (Shape::Bool, Value::Bool(b)) => Tree::Bool(*b),
            (Shape::Array(elem), Value::Array(items)) => {
                deeper(depth)?;
                let mut trees = Vec::with_capacity(items.len());
                for item in items {
                    trees.push(self.tree_of(item, *elem, depth, writing)?);
                }
                *depth -= 1;
                Tree::List(trees)
            }
            (Shape::Tuple(parts), Value::Struct { shape, fields })
                if shape.name.is_empty() && parts.len() == fields.len() =>
            {
                deeper(depth)?;
                let mut trees = Vec::with_capacity(fields.len());
                for (item, part) in fields.iter().zip(parts) {
                    trees.push(self.tree_of(item, *part, depth, writing)?);
                }
                *depth -= 1;
                Tree::List(trees)
            }
            (Shape::Set(_), Value::Set(keys)) => Tree::Set(keys.iter().map(json_key).collect()),
            (Shape::Map { value, .. }, Value::Map(map)) => {
                deeper(depth)?;
                let mut entries = BTreeMap::new();
                for (key, item) in map {
                    entries.insert(json_key(key), self.tree_of(item, *value, depth, writing)?);
                }
                *depth -= 1;
                Tree::Map(entries)
            }
            (Shape::Option(inner), Value::Struct { shape, fields }) => match shape.name.as_str() {
                "Option.None" if fields.is_empty() => Tree::None,
                "Option.Some" if fields.len() == 1 => {
                    Tree::Some(Box::new(self.tree_of(&fields[0], *inner, depth, writing)?))
                }
                _ => return Err(wrong()),
            },
            (Shape::Struct(shape_record), Value::Struct { shape, fields })
                if shape.name == shape_record.name =>
            {
                deeper(depth)?;
                let trees = record(shape_record, fields, depth)?;
                *depth -= 1;
                Tree::Struct(trees)
            }
            (Shape::Enum { variants, .. }, Value::Struct { shape, fields }) => {
                let Some(index) = variants.iter().position(|v| v.name == shape.name) else {
                    return Err(wrong());
                };
                // A variant with fields is an object in an object.
                let levels = if fields.is_empty() { 0 } else { 2 };
                for _ in 0..levels {
                    deeper(depth)?;
                }
                let trees = record(&variants[index], fields, depth)?;
                *depth -= levels;
                Tree::Variant(index, trees)
            }
            _ => return Err(wrong()),
        };
        Ok(tree)
    }
}

fn map_key(key: Key) -> MapKey {
    match key {
        Key::Int(n) => MapKey::Int(n),
        Key::Str(s) => MapKey::Str(s),
        Key::Date(d) => MapKey::Date(d),
    }
}

fn json_key(key: &MapKey) -> Key {
    match key {
        MapKey::Int(n) => Key::Int(*n),
        MapKey::Str(s) => Key::Str(s.clone()),
        MapKey::Date(d) => Key::Date(*d),
    }
}

/// What the values a decoded document becomes take in the memory model
/// (limits, `budget.rs`), worked out from the tree before they are built.
pub(super) fn tree_bytes(tree: &Tree) -> u64 {
    use super::budget::{
        key_text, nodes, BLOCK_BYTES, MAP_NODE_BYTES, SET_NODE_BYTES, VALUE_BYTES,
    };
    let mut total = 0u64;
    let mut pending = vec![tree];
    while let Some(tree) = pending.pop() {
        total = total.saturating_add(VALUE_BYTES);
        match tree {
            Tree::Str(text) if !text.is_empty() => {
                total = total.saturating_add(text.len() as u64 + BLOCK_BYTES)
            }
            Tree::List(items) | Tree::Struct(items) | Tree::Variant(_, items) => {
                total = total.saturating_add(BLOCK_BYTES);
                pending.extend(items.iter());
            }
            Tree::Some(inner) | Tree::Secret(inner) => {
                total = total.saturating_add(BLOCK_BYTES);
                pending.push(inner);
            }
            Tree::Set(keys) => {
                total = total.saturating_add(nodes(keys.len()) * SET_NODE_BYTES);
                for k in keys {
                    total = total.saturating_add(key_text(&map_key(k.clone())));
                }
            }
            Tree::Map(map) => {
                total = total.saturating_add(nodes(map.len()) * MAP_NODE_BYTES);
                for (k, value) in map {
                    total = total.saturating_add(key_text(&map_key(k.clone())));
                    pending.push(value);
                }
            }
            _ => {}
        }
    }
    total
}
