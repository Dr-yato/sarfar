//! Interpreter for SARFAR v0.13.
//!
//! Calls use an explicit heap stack of frames, so SARFAR recursion does not grow
//! the Rust call stack. [`DEFAULT_RECURSION_LIMIT`] is a runaway guard (how many
//! frames the heap will hold), not a host-stack workaround. Override it with the
//! `SARFAR_RECURSION_LIMIT` environment variable (a positive integer). Values
//! that do not parse are ignored and the default is used.
//!
//! This is still not the compiler backend. `int` and `bool` are copied. `string`,
//! arrays, and structs are moved: a moved slot is empty, and a later read is an internal
//! error because the move checker should have rejected it. `clone` deep-copies.
//! Integer arithmetic uses checked `i64` operations. Overflow, division by zero,
//! and remainder by zero are runtime diagnostics, not wrapping and not Rust panics.

use std::collections::{HashMap, HashSet};
use std::env;
use std::rc::Rc;

use crate::ast::*;
use crate::diagnostics::{Diagnostic, ErrorId};
use crate::span::Span;

mod value;

use value::{display_value, values_equal, Fields, Shape, Value};

/// Default number of nested SARFAR calls the interpreter will run.
/// `main` does not count. Depth 10000 is well under this.
pub const DEFAULT_RECURSION_LIMIT: u32 = 100_000;

/// Same value as [`DEFAULT_RECURSION_LIMIT`]. The effective cap is [`recursion_limit`].
pub const RECURSION_LIMIT: u32 = DEFAULT_RECURSION_LIMIT;

/// Effective call-frame cap for this process.
pub fn recursion_limit() -> u32 {
    match env::var("SARFAR_RECURSION_LIMIT") {
        Ok(text) => match text.parse::<u32>() {
            Ok(limit) if limit >= 1 => limit,
            _ => DEFAULT_RECURSION_LIMIT,
        },
        Err(_) => DEFAULT_RECURSION_LIMIT,
    }
}

#[derive(Debug)]
pub struct ExecOutput {
    pub stdout: String,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn execute(
    file: &str,
    source: &str,
    program: &Program,
    types: &HashMap<Span, Type>,
) -> ExecOutput {
    let mut functions = Vec::new();
    let mut main_index = None;
    let user_fns = user_functions(program);
    for item in &program.items {
        match item {
            Item::Function(func) => {
                functions.push(compile_function(func, types, &user_fns));
            }
            Item::Main(main) => {
                main_index = Some(functions.len());
                functions.push(CompiledFn {
                    name: "<main>".to_string(),
                    params: Vec::new(),
                    code: compile_block(&main.body, types, &user_fns),
                });
            }
            Item::Struct(_) | Item::Enum(_) => {}
        }
    }
    let shapes = struct_fields(program)
        .into_iter()
        .map(|(name, fields)| {
            let shape = Rc::new(Shape {
                name: name.clone(),
                fields,
            });
            (name, shape)
        })
        .collect();
    let Some(main_index) = main_index else {
        return ExecOutput {
            stdout: String::new(),
            diagnostics: vec![internal(
                file,
                source,
                Span::point(1, 1),
                "interpreter started without a main block",
            )],
        };
    };
    let mut names = HashMap::new();
    for (index, func) in functions.iter().enumerate() {
        if func.name != "<main>" {
            names.insert(func.name.clone(), index);
        }
    }
    let mut vm = Vm {
        file,
        source,
        funcs: functions,
        names,
        shapes,
        frames: vec![Frame {
            func: main_index,
            ip: 0,
            scope_base: 0,
            loops: Vec::new(),
        }],
        scopes: Vec::new(),
        stack: Vec::new(),
        stdout: String::new(),
        limit: recursion_limit(),
    };
    match vm.run() {
        Ok(()) => ExecOutput {
            stdout: vm.stdout,
            diagnostics: Vec::new(),
        },
        Err(diag) => ExecOutput {
            stdout: vm.stdout,
            diagnostics: vec![*diag],
        },
    }
}

struct CompiledFn {
    name: String,
    params: Vec<String>,
    code: Vec<Op>,
}

#[derive(Clone)]
enum Op {
    Int(i64),
    Bool(bool),
    Str(String),
    Load {
        name: String,
        span: Span,
        /// Take a non-copy slot. A copy or a read leaves the slot filled.
        take: bool,
    },
    Bind {
        name: String,
        mutable: bool,
    },
    /// Run a built-in on its arguments, which are on the stack.
    Builtin {
        which: Builtin,
        span: Span,
    },
    /// Replace a loan on top of the stack with a copy of what it points at.
    /// Emitted after a call that returns a borrow when the result is read.
    Deref {
        span: Span,
    },
    /// Push a loan of a binding, or of a part of it, for a call argument or a
    /// `&mut` loop. Pops one value per `PathOp::Index`, pushed before it.
    Borrow {
        name: String,
        path: Vec<PathOp>,
        span: Span,
    },
    Assign {
        name: String,
        span: Span,
    },
    /// Pops the value, then one index per `PathOp::Index`, and writes the
    /// place `name` followed by `path`.
    PlaceAssign {
        name: String,
        path: Vec<PathOp>,
        span: Span,
    },
    /// Pop a struct, push a copy of one field.
    Field {
        name: String,
        span: Span,
    },
    /// Pop a struct or variant, push whether it is the variant `key`
    /// (`Enum.Variant`).
    IsVariant {
        key: String,
        span: Span,
    },
    /// Pop one value per field, in the order written, and build a struct, or
    /// the enum variant whose key is `name`.
    MakeStruct {
        name: String,
        fields: Vec<String>,
        span: Span,
    },
    Neg {
        span: Span,
    },
    Not {
        span: Span,
    },
    Binary {
        op: BinOp,
        span: Span,
    },
    Jump(usize),
    JumpIfFalse {
        target: usize,
        span: Span,
    },
    JumpIfTrue {
        target: usize,
        span: Span,
    },
    Dup,
    Pop,
    MakeArray(usize),
    Index {
        span: Span,
    },
    Echo,
    Concat {
        span: Span,
    },
    Stringify,
    Call {
        name: String,
        argc: usize,
        span: Span,
    },
    Return {
        span: Span,
    },
    Enter,
    Exit,
    /// Drop the innermost `repeat` / `for` bookkeeping of this frame. Emitted
    /// by `break` before it jumps out of such a loop.
    PopLoop,
    Repeat {
        after: usize,
        span: Span,
    },
    RepeatNext {
        body: usize,
        span: Span,
    },
    For {
        name: String,
        after: usize,
        span: Span,
    },
    ForNext {
        body: usize,
    },
    BindIter {
        span: Span,
    },
    Fail {
        span: Span,
        message: &'static str,
    },
}

/// One step of a place after its root name. Indexes come from the stack;
/// fields are resolved by name against the struct found at run time.
#[derive(Clone)]
enum PathOp {
    Index,
    Field(String),
}

struct Frame {
    func: usize,
    ip: usize,
    scope_base: usize,
    loops: Vec<Loop>,
}

enum Loop {
    Repeat {
        left: i64,
    },
    /// `for v in &mut xs`: iterate the owner in place, lending each element.
    ForLoan {
        scope: usize,
        owner: String,
        path: Vec<usize>,
        len: usize,
        index: usize,
        name: String,
    },
    For {
        items: Vec<Value>,
        index: usize,
        name: String,
    },
}

struct Slot {
    value: Option<Value>,
    mutable: bool,
}

type Rt<T> = Result<T, Box<Diagnostic>>;

struct Vm<'a> {
    file: &'a str,
    source: &'a str,
    funcs: Vec<CompiledFn>,
    names: HashMap<String, usize>,
    shapes: HashMap<String, Rc<Shape>>,
    frames: Vec<Frame>,
    scopes: Vec<HashMap<String, Slot>>,
    stack: Vec<Value>,
    stdout: String,
    limit: u32,
}

impl Vm<'_> {
    fn run(&mut self) -> Rt<()> {
        loop {
            let frame_idx = self.frames.len() - 1;
            let func = self.frames[frame_idx].func;
            let ip = self.frames[frame_idx].ip;
            if ip >= self.funcs[func].code.len() {
                if self.frames.len() == 1 {
                    return Ok(());
                }
                let span = Span::point(1, 1);
                return Err(self.internal(span, "function finished without returning"));
            }
            let op = self.funcs[func].code[ip].clone();
            self.frames[frame_idx].ip = ip + 1;
            self.step(op)?;
        }
    }

    fn step(&mut self, op: Op) -> Rt<()> {
        match op {
            Op::Int(n) => self.stack.push(Value::Int(n)),
            Op::Bool(b) => self.stack.push(Value::Bool(b)),
            Op::Str(text) => self.stack.push(Value::Str(text)),
            Op::Load { name, span, take } => {
                let value = self.lookup(&name, span, take)?;
                self.stack.push(value);
            }
            Op::Bind { name, mutable } => {
                let value = self.pop(Span::point(1, 1))?;
                self.bind(&name, value, mutable);
            }
            Op::Builtin { which, span } => self.builtin(which, span)?,
            Op::Deref { span } => match self.pop(span)? {
                Value::Ref { scope, name, path } => {
                    let value = self.value_at(scope, &name, &path).cloned().ok_or_else(|| {
                        self.internal(span, &format!("loan of `{name}` outlived its owner"))
                    })?;
                    self.stack.push(value);
                }
                other => self.stack.push(other),
            },
            Op::Borrow { name, path, span } => {
                let indexes = self.pop_indexes(&path, span)?;
                let Some(scope) = self.find_slot(&name) else {
                    return Err(self.internal(span, &format!("borrow of unknown name `{name}`")));
                };
                // Lending a loan passes on the original owner.
                let (scope, owner, mut resolved) = self.owner(scope, &name);
                self.resolve_path(scope, &owner, &mut resolved, &path, &indexes, span)?;
                self.stack.push(Value::Ref {
                    scope,
                    name: owner,
                    path: resolved,
                });
            }
            Op::Assign { name, span } => {
                let value = self.pop(span)?;
                self.assign(&name, value, span)?;
            }
            Op::PlaceAssign { name, path, span } => {
                let value = self.pop(span)?;
                let indexes = self.pop_indexes(&path, span)?;
                self.place_assign(&name, &path, &indexes, value, span)?;
            }
            Op::Field { name, span } => match self.pop(span)? {
                Value::Struct { shape, mut fields } => {
                    let i = self.field_slot(&shape, &name, span)?;
                    self.stack.push(fields.swap_remove(i));
                }
                _ => return Err(self.internal(span, "field of a non-struct")),
            },
            Op::IsVariant { key, span } => match self.pop(span)? {
                Value::Struct { shape, .. } => self.stack.push(Value::Bool(shape.name == key)),
                _ => return Err(self.internal(span, "matched a value that is not an enum")),
            },
            Op::MakeStruct { name, fields, span } => {
                let Some(shape) = self.shapes.get(&name).cloned() else {
                    return Err(self.internal(span, &format!("unknown struct `{name}`")));
                };
                let mut written = Vec::with_capacity(fields.len());
                for field in fields.iter().rev() {
                    written.push((field, self.pop(span)?));
                }
                let mut slots: Vec<Option<Value>> = vec![None; shape.fields.len()];
                for (field, value) in written {
                    let i = self.field_slot(&shape, field, span)?;
                    slots[i] = Some(value);
                }
                let values: Option<Vec<Value>> = slots.into_iter().collect();
                let Some(values) = values else {
                    return Err(self.internal(span, "struct literal left a field unset"));
                };
                self.stack.push(Value::Struct {
                    shape,
                    fields: Fields(values),
                });
            }
            Op::Neg { span } => {
                let n = self.pop_int(span)?;
                match n.checked_neg() {
                    Some(value) => self.stack.push(Value::Int(value)),
                    None => return Err(self.overflow(span, "-")),
                }
            }
            Op::Not { span } => {
                let value = self.pop_bool(span)?;
                self.stack.push(Value::Bool(!value));
            }
            Op::Binary { op, span } => {
                let right = self.pop(span)?;
                let left = self.pop(span)?;
                self.stack.push(self.binary(op, left, right, span)?);
            }
            Op::Jump(target) => self.set_ip(target),
            Op::JumpIfFalse { target, span } => {
                if !self.pop_bool(span)? {
                    self.set_ip(target);
                }
            }
            Op::JumpIfTrue { target, span } => {
                if self.pop_bool(span)? {
                    self.set_ip(target);
                }
            }
            Op::Dup => {
                let value = self.stack.last().cloned().ok_or_else(|| {
                    self.internal(Span::point(1, 1), "duplicated an empty value stack")
                })?;
                self.stack.push(value);
            }
            Op::Pop => {
                self.pop(Span::point(1, 1))?;
            }
            Op::MakeArray(count) => {
                let mut items = Vec::with_capacity(count);
                for _ in 0..count {
                    items.push(self.pop(Span::point(1, 1))?);
                }
                items.reverse();
                self.stack.push(Value::Array(items));
            }
            Op::Index { span } => {
                let index = self.pop_int(span)?;
                match self.pop(span)? {
                    Value::Array(items) => {
                        let i = self.as_index(index, items.len(), span)?;
                        self.stack.push(items[i].clone());
                    }
                    _ => return Err(self.internal(span, "indexed a non-array")),
                }
            }
            Op::Echo => {
                let value = self.pop(Span::point(1, 1))?;
                self.stdout.push_str(&display_value(&value));
                self.stdout.push('\n');
            }
            Op::Concat { span } => {
                let right = self.pop(span)?;
                let left = self.pop(span)?;
                match (left, right) {
                    (Value::Str(mut left), Value::Str(right)) => {
                        left.push_str(&right);
                        self.stack.push(Value::Str(left));
                    }
                    _ => return Err(self.internal(span, "concatenated non-strings")),
                }
            }
            Op::Stringify => {
                let value = self.pop(Span::point(1, 1))?;
                self.stack.push(Value::Str(display_value(&value)));
            }
            Op::Call { name, argc, span } => self.call(&name, argc, span)?,
            Op::Return { span } => self.ret(span)?,
            Op::Enter => self.scopes.push(HashMap::new()),
            Op::Exit => {
                self.scopes.pop();
            }
            Op::PopLoop => {
                self.frames.last_mut().expect("frame").loops.pop();
            }
            Op::Repeat { after, span } => {
                let n = self.pop_int(span)?;
                if n < 0 {
                    return Err(self.diag(
                        ErrorId::NegativeRepeat,
                        span,
                        format!("repeat count {n} is negative"),
                        Some("Use a repeat count of zero or greater.".into()),
                    ));
                }
                if n == 0 {
                    self.set_ip(after);
                } else {
                    self.frames
                        .last_mut()
                        .expect("frame")
                        .loops
                        .push(Loop::Repeat { left: n });
                }
            }
            Op::RepeatNext { body, span } => {
                let frame = self.frames.last_mut().expect("frame");
                let done = match frame.loops.last_mut() {
                    Some(Loop::Repeat { left }) => {
                        *left -= 1;
                        *left == 0
                    }
                    _ => return Err(self.internal(span, "repeat continuation without a repeat")),
                };
                if done {
                    frame.loops.pop();
                } else {
                    frame.ip = body;
                }
            }
            Op::For { name, after, span } => match self.pop(span)? {
                Value::Ref {
                    scope,
                    name: owner,
                    path,
                } => {
                    let len = match self.value_at(scope, &owner, &path) {
                        Some(Value::Array(items)) => items.len(),
                        _ => return Err(self.internal(span, "for loop loan was not an array")),
                    };
                    if len == 0 {
                        self.set_ip(after);
                    } else {
                        self.frames
                            .last_mut()
                            .expect("frame")
                            .loops
                            .push(Loop::ForLoan {
                                scope,
                                owner,
                                path,
                                len,
                                index: 0,
                                name,
                            });
                    }
                }
                Value::Array(items) => {
                    if items.is_empty() {
                        self.set_ip(after);
                    } else {
                        self.frames
                            .last_mut()
                            .expect("frame")
                            .loops
                            .push(Loop::For {
                                items,
                                index: 0,
                                name,
                            });
                    }
                }
                _ => return Err(self.internal(span, "for loop value was not an array")),
            },
            Op::ForNext { body } => {
                let frame = self.frames.last_mut().expect("frame");
                let done = match frame.loops.last_mut() {
                    Some(Loop::For { items, index, .. }) => {
                        *index += 1;
                        *index >= items.len()
                    }
                    Some(Loop::ForLoan { len, index, .. }) => {
                        *index += 1;
                        *index >= *len
                    }
                    _ => {
                        return Err(
                            self.internal(Span::point(1, 1), "for continuation without a for")
                        )
                    }
                };
                if done {
                    frame.loops.pop();
                } else {
                    frame.ip = body;
                }
            }
            Op::BindIter { span } => {
                let (name, item) = match self.frames.last().and_then(|frame| frame.loops.last()) {
                    Some(Loop::For { items, index, name }) => (name.clone(), items[*index].clone()),
                    Some(Loop::ForLoan {
                        scope,
                        owner,
                        path,
                        index,
                        name,
                        ..
                    }) => {
                        let mut path = path.clone();
                        path.push(*index);
                        (
                            name.clone(),
                            Value::Ref {
                                scope: *scope,
                                name: owner.clone(),
                                path,
                            },
                        )
                    }
                    _ => return Err(self.internal(span, "missing for binding")),
                };
                self.bind(&name, item, false);
            }
            Op::Fail { span, message } => return Err(self.internal(span, message)),
        }
        Ok(())
    }

    fn call(&mut self, name: &str, argc: usize, span: Span) -> Rt<()> {
        let call_depth = self.frames.len() - 1;
        if call_depth >= self.limit as usize {
            return Err(self.diag(
                ErrorId::RecursionLimit,
                span,
                format!(
                    "recursion limit of {} calls exceeded while calling `{name}`",
                    self.limit
                ),
                Some(
                    "Reduce recursion, or rewrite the function with `repeat`. This limit is a heap-frame cap on the interpreter, not a language rule. Set SARFAR_RECURSION_LIMIT to change it.".into(),
                ),
            ));
        }
        let Some(&func_index) = self.names.get(name) else {
            return Err(self.internal(span, "call to an unknown function"));
        };
        if self.funcs[func_index].params.len() != argc {
            return Err(self.internal(span, "call arity did not match the function"));
        }
        let mut args = Vec::with_capacity(argc);
        for _ in 0..argc {
            args.push(self.pop(span)?);
        }
        args.reverse();
        let params = self.funcs[func_index].params.clone();
        self.frames.push(Frame {
            func: func_index,
            ip: 0,
            scope_base: self.scopes.len(),
            loops: Vec::new(),
        });
        self.scopes.push(HashMap::new());
        for (param, value) in params.into_iter().zip(args) {
            self.bind(&param, value, false);
        }
        Ok(())
    }

    fn ret(&mut self, span: Span) -> Rt<()> {
        if self.frames.len() == 1 {
            return Err(self.diag(
                ErrorId::ReturnOutside,
                span,
                "`return` is only valid inside a function",
                Some("Remove the `return`. `main` does not return a value.".into()),
            ));
        }
        let value = self.pop(span)?;
        let frame = self.frames.pop().expect("frame");
        self.scopes.truncate(frame.scope_base);
        self.stack.push(value);
        Ok(())
    }

    fn set_ip(&mut self, ip: usize) {
        self.frames.last_mut().expect("frame").ip = ip;
    }

    fn binary(&self, op: BinOp, left: Value, right: Value, span: Span) -> Rt<Value> {
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                let l = self.expect_int(left, span)?;
                let r = self.expect_int(right, span)?;
                Ok(Value::Int(self.arith(op, l, r, span)?))
            }
            BinOp::Eq => Ok(Value::Bool(self.values_equal(&left, &right, span)?)),
            BinOp::NotEq => Ok(Value::Bool(!self.values_equal(&left, &right, span)?)),
            BinOp::Lt | BinOp::LtEq | BinOp::Gt | BinOp::GtEq => {
                let ord = self.values_cmp(&left, &right, span)?;
                let result = match op {
                    BinOp::Lt => ord.is_lt(),
                    BinOp::LtEq => ord.is_le(),
                    BinOp::Gt => ord.is_gt(),
                    BinOp::GtEq => ord.is_ge(),
                    _ => false,
                };
                Ok(Value::Bool(result))
            }
            BinOp::And | BinOp::Or => Err(self.internal(span, "logical operator was not lowered")),
        }
    }

    fn arith(&self, op: BinOp, left: i64, right: i64, span: Span) -> Rt<i64> {
        let value = match op {
            BinOp::Add => left.checked_add(right),
            BinOp::Sub => left.checked_sub(right),
            BinOp::Mul => left.checked_mul(right),
            BinOp::Div => {
                if right == 0 {
                    return Err(self.div0(span, false));
                }
                left.checked_div(right)
            }
            BinOp::Rem => {
                if right == 0 {
                    return Err(self.div0(span, true));
                }
                left.checked_rem(right)
            }
            _ => None,
        };
        value.ok_or_else(|| self.overflow(span, op.symbol()))
    }

    fn values_equal(&self, left: &Value, right: &Value, span: Span) -> Rt<bool> {
        values_equal(left, right)
            .ok_or_else(|| self.internal(span, "compared values of different types"))
    }

    fn values_cmp(&self, left: &Value, right: &Value, span: Span) -> Rt<std::cmp::Ordering> {
        match (left, right) {
            (Value::Int(a), Value::Int(b)) => Ok(a.cmp(b)),
            (Value::Str(a), Value::Str(b)) => Ok(a.cmp(b)),
            _ => Err(self.internal(span, "ordered comparison of unsupported values")),
        }
    }

    fn builtin(&mut self, which: Builtin, span: Span) -> Rt<()> {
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
    fn loaned_array(&mut self, span: Span) -> Rt<&mut Vec<Value>> {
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
    fn find_slot(&self, name: &str) -> Option<usize> {
        (0..self.scopes.len())
            .rev()
            .find(|&i| self.scopes[i].contains_key(name))
    }

    /// Follow a loan to the binding that owns the value, and the element path.
    fn owner(&self, scope: usize, name: &str) -> (usize, String, Vec<usize>) {
        match self.scopes[scope]
            .get(name)
            .and_then(|slot| slot.value.as_ref())
        {
            Some(Value::Ref { scope, name, path }) => (*scope, name.clone(), path.clone()),
            _ => (scope, name.to_string(), Vec::new()),
        }
    }

    fn value_at(&self, scope: usize, owner: &str, path: &[usize]) -> Option<&Value> {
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

    fn value_at_mut(&mut self, scope: usize, owner: &str, path: &[usize]) -> Option<&mut Value> {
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

    fn lookup(&mut self, name: &str, span: Span, take: bool) -> Rt<Value> {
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
    fn writable(&mut self, name: &str, span: Span) -> Rt<(usize, String, Vec<usize>)> {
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

    fn assign(&mut self, name: &str, value: Value, span: Span) -> Rt<()> {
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
    fn place_assign(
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
    fn pop_indexes(&mut self, path: &[PathOp], span: Span) -> Rt<Vec<i64>> {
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
    fn resolve_path(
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

    fn field_slot(&self, shape: &Shape, field: &str, span: Span) -> Rt<usize> {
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

    fn bind(&mut self, name: &str, value: Value, mutable: bool) {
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

    fn as_index(&self, idx: i64, len: usize, span: Span) -> Rt<usize> {
        match usize::try_from(idx) {
            Ok(i) if i < len => Ok(i),
            _ => Err(self.diag(
                ErrorId::IndexOob,
                span,
                format!("index {idx} is out of bounds for an array of length {len}"),
                Some("Use an index from 0 up to the array length minus one.".into()),
            )),
        }
    }

    fn pop(&mut self, span: Span) -> Rt<Value> {
        self.stack
            .pop()
            .ok_or_else(|| self.internal(span, "value stack underflow"))
    }

    fn pop_int(&mut self, span: Span) -> Rt<i64> {
        let value = self.pop(span)?;
        self.expect_int(value, span)
    }

    fn pop_bool(&mut self, span: Span) -> Rt<bool> {
        let value = self.pop(span)?;
        self.expect_bool(value, span)
    }

    fn expect_int(&self, value: Value, span: Span) -> Rt<i64> {
        match value {
            Value::Int(n) => Ok(n),
            _ => Err(self.internal(span, "expected an int value")),
        }
    }

    fn expect_bool(&self, value: Value, span: Span) -> Rt<bool> {
        match value {
            Value::Bool(b) => Ok(b),
            _ => Err(self.internal(span, "expected a bool value")),
        }
    }

    fn div0(&self, span: Span, rem: bool) -> Box<Diagnostic> {
        let which = if rem { "remainder" } else { "division" };
        self.diag(
            ErrorId::DivByZero,
            span,
            format!("{which} by zero"),
            Some("Guard the right-hand side so it cannot be zero.".into()),
        )
    }

    fn overflow(&self, span: Span, op: &str) -> Box<Diagnostic> {
        self.diag(
            ErrorId::Overflow,
            span,
            format!("integer overflow evaluating `{op}`"),
            Some(
                "SARFAR integers are signed 64-bit and checked. They do not wrap. Use a smaller magnitude or split the computation.".into(),
            ),
        )
    }

    fn internal(&self, span: Span, message: &str) -> Box<Diagnostic> {
        Box::new(internal(self.file, self.source, span, message))
    }

    fn diag(
        &self,
        id: ErrorId,
        span: Span,
        message: impl Into<String>,
        suggestion: Option<String>,
    ) -> Box<Diagnostic> {
        Box::new(Diagnostic::new(
            self.file,
            self.source,
            id,
            span,
            message,
            suggestion,
        ))
    }
}

#[derive(Clone, Copy)]
enum Use {
    Move,
    Read,
}

/// A loop being compiled: where `break` and `continue` jump, and how many open
/// blocks they must close on the way.
struct LoopCx {
    /// Open-block depth just outside the loop body.
    body_depth: usize,
    /// `repeat` and `for` keep an entry in `Frame::loops` that `break` must drop.
    frame_loop: bool,
    breaks: Vec<usize>,
    continues: Vec<usize>,
}

struct Compiler<'a> {
    code: Vec<Op>,
    /// Number of `Enter`s not yet matched by an `Exit` on the straight-line path.
    depth: usize,
    loops: Vec<LoopCx>,
    types: &'a HashMap<Span, Type>,
    /// Declared functions; a call to another built-in name is the built-in.
    user_fns: &'a HashSet<String>,
}

fn compile_function(
    func: &Function,
    types: &HashMap<Span, Type>,
    user_fns: &HashSet<String>,
) -> CompiledFn {
    CompiledFn {
        name: func.name.clone(),
        params: func.params.iter().map(|param| param.name.clone()).collect(),
        code: compile_block(&func.body, types, user_fns),
    }
}

fn compile_block(
    block: &Block,
    types: &HashMap<Span, Type>,
    user_fns: &HashSet<String>,
) -> Vec<Op> {
    let mut compiler = Compiler {
        code: Vec::new(),
        types,
        user_fns,
        depth: 0,
        loops: Vec::new(),
    };
    compiler.block(block);
    compiler.code
}

/// Hidden local holding a `match` subject. `$` cannot start a SARFAR name.
const MATCH_SLOT: &str = "$match";

fn is_place(expr: &Expr) -> bool {
    place_parts(expr).is_some()
}

impl Compiler<'_> {
    fn block(&mut self, block: &Block) {
        self.enter();
        for stmt in &block.stmts {
            self.stmt(stmt);
        }
        self.exit();
    }

    fn enter(&mut self) {
        self.code.push(Op::Enter);
        self.depth += 1;
    }

    fn exit(&mut self) {
        self.code.push(Op::Exit);
        self.depth -= 1;
    }

    fn open_loop(&mut self, frame_loop: bool) {
        self.loops.push(LoopCx {
            body_depth: self.depth,
            frame_loop,
            breaks: Vec::new(),
            continues: Vec::new(),
        });
    }

    /// Point the loop's `continue`s at `next` and its `break`s at `after`.
    fn close_loop(&mut self, next: usize, after: usize) {
        if let Some(cx) = self.loops.pop() {
            for jump in cx.continues {
                self.patch_jump(jump, next);
            }
            for jump in cx.breaks {
                self.patch_jump(jump, after);
            }
        }
    }

    /// `break` / `continue`: close the blocks opened since the loop body began,
    /// then jump. Only `break` drops the loop's frame entry.
    fn loop_jump(&mut self, is_break: bool) {
        let Some(cx) = self.loops.last() else {
            return;
        };
        let (open, frame_loop) = (self.depth - cx.body_depth, cx.frame_loop);
        for _ in 0..open {
            self.code.push(Op::Exit);
        }
        if is_break && frame_loop {
            self.code.push(Op::PopLoop);
        }
        let jump = self.emit(Op::Jump(0));
        if let Some(cx) = self.loops.last_mut() {
            if is_break {
                cx.breaks.push(jump);
            } else {
                cx.continues.push(jump);
            }
        }
    }

    fn stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let {
                name,
                init,
                mutable,
                ..
            } => {
                self.expr(init, Use::Move);
                self.code.push(Op::Bind {
                    name: name.clone(),
                    mutable: *mutable,
                });
            }
            Stmt::Assign {
                name, value, span, ..
            } => {
                self.expr(value, Use::Move);
                self.code.push(Op::Assign {
                    name: name.clone(),
                    span: *span,
                });
            }
            Stmt::PlaceAssign {
                name,
                path,
                value,
                span,
                ..
            } => {
                let mut ops = Vec::with_capacity(path.len());
                for step in path {
                    match step {
                        Step::Index(index) => {
                            self.expr(index, Use::Move);
                            ops.push(PathOp::Index);
                        }
                        Step::Field { name, .. } => ops.push(PathOp::Field(name.clone())),
                    }
                }
                self.expr(value, Use::Move);
                self.code.push(Op::PlaceAssign {
                    name: name.clone(),
                    path: ops,
                    span: *span,
                });
            }
            Stmt::Echo { value, .. } => {
                self.expr(value, Use::Read);
                self.code.push(Op::Echo);
            }
            Stmt::Return { value, span } => {
                self.expr(value, Use::Move);
                self.code.push(Op::Return { span: *span });
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                span,
            } => {
                self.expr(cond, Use::Read);
                let jump_else = self.emit(Op::JumpIfFalse {
                    target: 0,
                    span: *span,
                });
                self.block(then_branch);
                let jump_end = self.emit(Op::Jump(0));
                let else_ip = self.code.len();
                match else_branch {
                    None => {}
                    Some(ElseBranch::Block(block)) => self.block(block),
                    Some(ElseBranch::If(inner)) => self.stmt(inner),
                }
                let end = self.code.len();
                self.patch_jump_if_false(jump_else, else_ip);
                self.patch_jump(jump_end, end);
            }
            Stmt::Repeat { count, body, span } => {
                self.expr(count, Use::Read);
                let setup = self.emit(Op::Repeat {
                    after: 0,
                    span: *span,
                });
                let body_ip = self.code.len();
                self.open_loop(true);
                self.block(body);
                let next = self.code.len();
                self.code.push(Op::RepeatNext {
                    body: body_ip,
                    span: *span,
                });
                let after = self.code.len();
                self.close_loop(next, after);
                self.code[setup] = Op::Repeat { after, span: *span };
            }
            Stmt::For {
                name,
                iter,
                body,
                span,
                ..
            } => {
                // `for v in &xs` iterates a copy; the checker forbids writes to
                // `xs` and moves of `v` in the body, so no one can tell it apart
                // from iterating `xs` in place.
                match iter {
                    // `for v in &mut xs` iterates `xs` in place and lends each element.
                    Expr::Borrow { mutable: true, .. } => self.expr(iter, Use::Read),
                    Expr::Borrow { expr, .. } => self.expr(expr, Use::Read),
                    _ => self.expr(iter, Use::Move),
                }
                let setup = self.emit(Op::For {
                    name: name.clone(),
                    after: 0,
                    span: *span,
                });
                let body_ip = self.code.len();
                self.open_loop(true);
                self.enter();
                self.code.push(Op::BindIter { span: *span });
                for stmt in &body.stmts {
                    self.stmt(stmt);
                }
                self.exit();
                let next = self.code.len();
                self.code.push(Op::ForNext { body: body_ip });
                let after = self.code.len();
                self.close_loop(next, after);
                self.code[setup] = Op::For {
                    name: name.clone(),
                    after,
                    span: *span,
                };
            }
            Stmt::Expr { expr, .. } => {
                self.expr(expr, Use::Move);
                self.code.push(Op::Pop);
            }
            Stmt::Block { body, .. } => self.block(body),
            Stmt::While { cond, body, span } => {
                let top = self.code.len();
                self.expr(cond, Use::Read);
                let exit_jump = self.emit(Op::JumpIfFalse {
                    target: 0,
                    span: *span,
                });
                self.open_loop(false);
                self.block(body);
                self.code.push(Op::Jump(top));
                let after = self.code.len();
                self.close_loop(top, after);
                self.patch_jump_if_false(exit_jump, after);
            }
            Stmt::Match {
                subject,
                arms,
                else_arm,
                span,
            } => self.match_stmt(subject, arms, else_arm, *span),
            Stmt::Break { .. } => self.loop_jump(true),
            Stmt::Continue { .. } => self.loop_jump(false),
        }
    }

    /// The subject goes into a hidden local for the whole `match`. Each arm
    /// tests the variant, binds copies of the fields it names in its own
    /// scope, and jumps to the end.
    fn match_stmt(
        &mut self,
        subject: &Expr,
        arms: &[MatchArm],
        else_arm: &Option<Block>,
        span: Span,
    ) {
        let enum_name = match self.types.get(&subject.span()).map(Type::referent) {
            Some(Type::Enum(name)) => name.clone(),
            _ => String::new(),
        };
        self.expr(subject, Use::Read);
        self.enter();
        self.code.push(Op::Bind {
            name: MATCH_SLOT.to_string(),
            mutable: false,
        });
        let mut ends = Vec::new();
        for arm in arms {
            self.load_match_slot(span);
            self.code.push(Op::IsVariant {
                key: variant_key(&enum_name, &arm.variant),
                span,
            });
            let skip = self.emit(Op::JumpIfFalse { target: 0, span });
            self.enter();
            for binding in &arm.bindings {
                self.load_match_slot(span);
                self.code.push(Op::Field {
                    name: binding.field.clone(),
                    span,
                });
                self.code.push(Op::Bind {
                    name: binding.name.clone(),
                    mutable: false,
                });
            }
            for stmt in &arm.body.stmts {
                self.stmt(stmt);
            }
            self.exit();
            ends.push(self.emit(Op::Jump(0)));
            let next = self.code.len();
            self.patch_jump_if_false(skip, next);
        }
        match else_arm {
            Some(block) => self.block(block),
            None => self.code.push(Op::Fail {
                span,
                message: "no `match` arm matched",
            }),
        }
        let end = self.code.len();
        for jump in ends {
            self.patch_jump(jump, end);
        }
        self.exit();
    }

    fn load_match_slot(&mut self, span: Span) {
        self.code.push(Op::Load {
            name: MATCH_SLOT.to_string(),
            span,
            take: false,
        });
    }

    fn non_copy(&self, span: Span) -> bool {
        match self.types.get(&span) {
            Some(ty) => !ty.is_copy(),
            None => true,
        }
    }

    fn expr(&mut self, expr: &Expr, mode: Use) {
        match expr {
            Expr::Error { span } => self.code.push(Op::Fail {
                span: *span,
                message: "evaluated an invalid expression",
            }),
            Expr::Int { value, .. } => self.code.push(Op::Int(*value)),
            Expr::Bool { value, .. } => self.code.push(Op::Bool(*value)),
            Expr::Str { parts, span } => {
                self.code.push(Op::Str(String::new()));
                for part in parts {
                    match part {
                        StrPart::Text(text) => self.code.push(Op::Str(text.clone())),
                        StrPart::Expr(inner) => {
                            self.expr(inner, Use::Read);
                            self.code.push(Op::Stringify);
                        }
                    }
                    self.code.push(Op::Concat { span: *span });
                }
            }
            Expr::Name { name, span } => {
                let take = matches!(mode, Use::Move) && self.non_copy(*span);
                self.code.push(Op::Load {
                    name: name.clone(),
                    span: *span,
                    take,
                });
            }
            Expr::Clone { expr, .. } => self.expr(expr, Use::Read),
            Expr::Borrow { expr, span, .. } => match place_parts(expr) {
                Some((name, _, steps)) => {
                    let mut ops = Vec::with_capacity(steps.len());
                    for step in &steps {
                        match step {
                            PlaceStep::Index(index) => {
                                self.expr(index, Use::Move);
                                ops.push(PathOp::Index);
                            }
                            PlaceStep::Field(field, _) => {
                                ops.push(PathOp::Field(field.to_string()))
                            }
                        }
                    }
                    self.code.push(Op::Borrow {
                        name: name.to_string(),
                        path: ops,
                        span: *span,
                    });
                }
                None => self.code.push(Op::Fail {
                    span: *span,
                    message: "borrowed something that is not a place",
                }),
            },
            Expr::Unary { op, expr, span } => {
                self.expr(expr, Use::Read);
                match op {
                    UnaryOp::Neg => self.code.push(Op::Neg { span: *span }),
                    UnaryOp::Not => self.code.push(Op::Not { span: *span }),
                }
            }
            Expr::Binary {
                op,
                left,
                right,
                span,
            } => match op {
                BinOp::And => {
                    self.expr(left, Use::Read);
                    self.code.push(Op::Dup);
                    let jump = self.emit(Op::JumpIfFalse {
                        target: 0,
                        span: *span,
                    });
                    self.code.push(Op::Pop);
                    self.expr(right, Use::Read);
                    let end = self.code.len();
                    self.patch_jump_if_false(jump, end);
                }
                BinOp::Or => {
                    self.expr(left, Use::Read);
                    self.code.push(Op::Dup);
                    let jump = self.emit(Op::JumpIfTrue {
                        target: 0,
                        span: *span,
                    });
                    self.code.push(Op::Pop);
                    self.expr(right, Use::Read);
                    let end = self.code.len();
                    self.patch_jump_if_true(jump, end);
                }
                other => {
                    self.expr(left, Use::Read);
                    self.expr(right, Use::Read);
                    self.code.push(Op::Binary {
                        op: *other,
                        span: *span,
                    });
                }
            },
            Expr::Call { callee, args, span }
                if builtin_target(callee, self.user_fns).is_some() =>
            {
                let Some(which) = builtin_target(callee, self.user_fns) else {
                    return;
                };
                // `push` moves its value in; `pop` and `push` get a `&mut` loan.
                let mode = if which.reads_only() {
                    Use::Read
                } else {
                    Use::Move
                };
                for arg in args {
                    self.expr(arg, mode);
                }
                self.code.push(Op::Builtin { which, span: *span });
            }
            Expr::Call { callee, args, span } => {
                let Expr::Name { name, .. } = callee.as_ref() else {
                    self.code.push(Op::Fail {
                        span: *span,
                        message: "call target was not a name",
                    });
                    return;
                };
                for arg in args {
                    self.expr(arg, Use::Move);
                }
                self.code.push(Op::Call {
                    name: name.clone(),
                    argc: args.len(),
                    span: *span,
                });
                // A call whose result is read (not passed on as a borrow) gets a
                // copy of what a returned loan points at. For any other result
                // `Deref` does nothing.
                if !self.types.get(span).is_some_and(Type::is_ref) {
                    self.code.push(Op::Deref { span: *span });
                }
            }
            Expr::Index { recv, index, span } => {
                let recv_mode = if is_place(recv) { Use::Read } else { Use::Move };
                self.expr(recv, recv_mode);
                self.expr(index, Use::Move);
                self.code.push(Op::Index { span: *span });
            }
            // `Enum.Variant`: the type checker gives a type name no type of its own.
            Expr::Field {
                recv, field, span, ..
            } if matches!(recv.as_ref(), Expr::Name { .. })
                && !self.types.contains_key(&recv.span()) =>
            {
                if let Expr::Name { name, .. } = recv.as_ref() {
                    self.code.push(Op::MakeStruct {
                        name: variant_key(name, field),
                        fields: Vec::new(),
                        span: *span,
                    });
                }
            }
            Expr::Field {
                recv, field, span, ..
            } => {
                let recv_mode = if is_place(recv) { Use::Read } else { Use::Move };
                self.expr(recv, recv_mode);
                self.code.push(Op::Field {
                    name: field.clone(),
                    span: *span,
                });
            }
            Expr::Array { elems, .. } => {
                for elem in elems {
                    self.expr(elem, Use::Move);
                }
                self.code.push(Op::MakeArray(elems.len()));
            }
            Expr::Struct {
                enum_name,
                name,
                fields,
                span,
                ..
            } => {
                for field in fields {
                    self.expr(&field.value, Use::Move);
                }
                let name = match enum_name {
                    Some((enum_name, _)) => variant_key(enum_name, name),
                    None => name.clone(),
                };
                self.code.push(Op::MakeStruct {
                    name,
                    fields: fields.iter().map(|f| f.name.clone()).collect(),
                    span: *span,
                });
            }
        }
    }

    fn emit(&mut self, op: Op) -> usize {
        let index = self.code.len();
        self.code.push(op);
        index
    }

    fn patch_jump(&mut self, index: usize, target: usize) {
        if let Op::Jump(slot) = &mut self.code[index] {
            *slot = target;
        }
    }

    fn patch_jump_if_false(&mut self, index: usize, target: usize) {
        if let Op::JumpIfFalse { target: slot, .. } = &mut self.code[index] {
            *slot = target;
        }
    }

    fn patch_jump_if_true(&mut self, index: usize, target: usize) {
        if let Op::JumpIfTrue { target: slot, .. } = &mut self.code[index] {
            *slot = target;
        }
    }
}

fn internal(file: &str, source: &str, span: Span, message: &str) -> Diagnostic {
    Diagnostic::new(
        file,
        source,
        ErrorId::Internal,
        span,
        format!("internal interpreter error: {message}"),
        Some(
            "This is a bug in sarfarc, not in your program. The checker should have rejected this before execution.".into(),
        ),
    )
}
