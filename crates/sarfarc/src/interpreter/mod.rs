//! Interpreter for SARFAR v0.91.
//!
//! Calls use an explicit heap stack of frames, so SARFAR recursion does not grow
//! the Rust call stack. [`DEFAULT_RECURSION_LIMIT`] is a runaway guard (how many
//! frames the heap will hold), not a host-stack workaround. Override it with the
//! `SARFAR_RECURSION_LIMIT` environment variable (a positive integer). Values
//! that do not parse are ignored and the default is used.
//!
//! This is still not the compiler backend. Values of a copied type are copied:
//! `int`, `bool`, and, since v0.68, `string`, whose slot is never emptied (each
//! use copies the bytes). Arrays, maps, structs, and the other containers are
//! moved, strings inside them included: a moved slot is empty, and a later read
//! is an internal error because the move checker should have rejected it.
//! `clone` deep-copies.
//! Integer arithmetic uses checked `i64` operations. Overflow, division by zero,
//! and remainder by zero are runtime diagnostics, not wrapping and not Rust panics.

use std::collections::HashMap;
use std::env;
use std::rc::Rc;

use crate::ast::*;
use crate::diagnostics::{Diagnostic, ErrorId};
use crate::run_options::RunOptions;
use crate::span::Span;

mod append;
mod approvals;
mod budget;
mod builtins;
mod compile;
mod dates;
mod db;
mod decimals;
mod flat;
mod floats;
mod format;
mod hot;
mod io;
pub use io::output_lost;
mod json;
mod maps;
mod memory;
mod money;
mod ops;
mod ranges;
mod reads;
mod record;
mod secrets;
mod sets;
mod slots;
mod text;
mod value;

use compile::{
    compile_block, compile_constants, compile_function, compile_invariants, constant_order,
};
use ops::{Clause, Loop, Op};
use ranges::RangeVal;
use record::Alloc;
use slots::{Names, Scope, Slot, Var};
use value::{
    debug_short, display_short, keys_weight, values_equal, weight, Closure, Fields, MapKey, Name,
    RefStep, Shape, Steps, Unequal, Value,
};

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
    /// The JSON text of the result of a call of an entry (v0.78),
    /// when the call returned. `None` for every other run.
    pub result: Option<String>,
    /// What a person is asked, or said no to, when that stopped the run
    /// (v0.87).
    pub approval: Option<Box<crate::approvals::Pending>>,
    /// Interpreter steps taken (v0.79, for the audit log's totals). Since
    /// v0.84 not kept by a run without a limit or a log.
    pub steps: u64,
    /// What the operation that met the step limit would have charged past
    /// it (v0.79): `steps` never counts it, so it is never above the
    /// limit. Zero when the run did not stop at the limit.
    pub steps_over: u64,
    /// For a test whose output was cut for its report (limits): how many
    /// bytes it printed in all.
    pub stdout_cut: Option<u64>,
    /// The largest count of the program's values measured (v0.79): see
    /// `budget`. Zero when nothing was counted.
    pub memory_peak: u64,
}

impl ExecOutput {
    /// Of a program that did not start.
    pub(crate) fn stopped(diagnostic: Diagnostic) -> ExecOutput {
        ExecOutput {
            stdout: String::new(),
            diagnostics: vec![diagnostic],
            result: None,
            approval: None,
            steps: 0,
            steps_over: 0,
            stdout_cut: None,
            memory_peak: 0,
        }
    }
}

/// Run `main` of a checked and lowered program (the library entry point,
/// without an audit log).
pub fn execute(
    file: &str,
    source: &str,
    program: &Program,
    types: &HashMap<Span, Type>,
    checks: &crate::currency::CurrencyChecks,
    json: &crate::json::Codecs,
    options: &RunOptions,
) -> ExecOutput {
    execute_audited(file, source, program, types, checks, json, options, None)
}

/// [`execute`], writing the run's events to `audit` when it is given (v0.79).
#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_audited(
    file: &str,
    source: &str,
    program: &Program,
    types: &HashMap<Span, Type>,
    checks: &crate::currency::CurrencyChecks,
    json: &crate::json::Codecs,
    options: &RunOptions,
    audit: Option<&mut crate::audit::Recorder>,
) -> ExecOutput {
    let prepared = Prepared::new(program, types, checks, json);
    let Some(main_index) = prepared.main else {
        return ExecOutput::stopped(internal(
            file,
            source,
            Span::point(1, 1),
            "interpreter started without a main block",
        ));
    };
    prepared.run(file, source, main_index, options, audit, false)
}

/// Run a call of an `@entry` function (v0.78): the code the
/// compiler wrote for it is the last `test` block of `program`, after the
/// program's own. The constants are computed first, as for `main`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_entry(
    file: &str,
    source: &str,
    program: &Program,
    types: &HashMap<Span, Type>,
    checks: &crate::currency::CurrencyChecks,
    json: &crate::json::Codecs,
    options: &RunOptions,
    audit: Option<&mut crate::audit::Recorder>,
) -> ExecOutput {
    let prepared = Prepared::new(program, types, checks, json);
    let Some((_, index)) = prepared.tests.last() else {
        return ExecOutput::stopped(internal(
            file,
            source,
            Span::point(1, 1),
            "a call of an entry has no code to run",
        ));
    };
    prepared.run(file, source, *index, options, audit, false)
}
/// The most of what one test printed that its report keeps (limits).
pub const MAX_TEST_OUTPUT: usize = 64 << 10;
/// The most of what all the tests of a run printed that the report keeps.
pub const MAX_TESTS_OUTPUT: usize = 4 << 20;

/// One `test` block's run (v0.24).
#[derive(Debug)]
pub struct TestRun {
    pub name: String,
    pub output: ExecOutput,
}

/// Run every `test` block that `select` picks, in program order, each in a
/// fresh interpreter: nothing a test does is visible to the next (v0.24).
/// `select` is [`crate::TestOptions::selects`]. Also returns how many were
/// filtered out and how many skipped (v0.40).
#[allow(clippy::too_many_arguments)]
pub fn execute_tests(
    file: &str,
    source: &str,
    program: &Program,
    types: &HashMap<Span, Type>,
    checks: &crate::currency::CurrencyChecks,
    json: &crate::json::Codecs,
    options: &RunOptions,
    select: &dyn Fn(&str) -> Option<bool>,
) -> (Vec<TestRun>, usize, usize) {
    let prepared = Prepared::new(program, types, checks, json);
    let mut runs = Vec::new();
    let mut filtered_out = 0;
    let mut skipped = 0;
    let mut kept = 0usize;
    for (name, index) in &prepared.tests {
        match select(name) {
            None => filtered_out += 1,
            Some(false) => skipped += 1,
            Some(true) => {
                let mut output = prepared.run(file, source, *index, options, None, true);
                // What a test printed is kept for its report only up to a
                // cap, and all the tests' together up to another (limits:
                // 330 tests of 8 MiB each held 2.6 GB until the report).
                let room = MAX_TESTS_OUTPUT.saturating_sub(kept).min(MAX_TEST_OUTPUT);
                if output.stdout.len() > room {
                    output.stdout_cut = Some(output.stdout.len() as u64);
                    let mut end = room;
                    while !output.stdout.is_char_boundary(end) {
                        end -= 1;
                    }
                    output.stdout.truncate(end);
                    output.stdout.shrink_to_fit();
                }
                kept += output.stdout.len();
                runs.push(TestRun {
                    name: name.clone(),
                    output,
                })
            }
        }
    }
    (runs, filtered_out, skipped)
}

/// A program compiled to ops once, ready to run from `main` or from any test.
struct Prepared {
    funcs: Vec<CompiledFn>,
    names: HashMap<String, usize>,
    /// Each declared function as a value (v0.79): one closure shared by
    /// every copy, name and all, so a function value is as small as the
    /// memory count says.
    func_values: HashMap<String, Rc<Closure>>,
    shapes: HashMap<String, Rc<Shape>>,
    main: Option<usize>,
    /// Each `test` block's name and the index of its compiled body.
    tests: Vec<(String, usize)>,
    /// Index in `funcs` of the first closure body (v0.25).
    lambda_base: usize,
    /// Index in `funcs` of the code that computes the constants (v0.36).
    constants: Option<usize>,
    /// The structs that have invariants (v0.74), by shape name.
    invariants: HashMap<String, Invariant>,
    /// A run-time currency check (v0.75) that belongs to code that was
    /// compiled and is in none of it: the program does not start.
    unchecked: Option<Span>,
    /// The names of the variables (v0.83), for messages and for the memory
    /// count, and the number of the one [`json::HOLDER`] is.
    var_names: Vec<Name>,
    holder_name: u32,
    /// Where each function and each loop begins (v0.89).
    heads: Vec<flat::Head>,
    whole: flat::Whole,
    /// The variants of enums whose variants all have no fields, by
    /// [`Shape::tag`] (v0.93).
    tags: Vec<Rc<Shape>>,
    /// The shapes of [`builtins::PRELUDE_VARIANTS`].
    variants: [Option<Rc<Shape>>; 4],
}

/// How the invariants of a struct are checked (v0.74): the hidden function
/// at `func`, with `this` bound to the value checked, or to nothing when
/// the value lives elsewhere, and each of `fields`, the fields its clauses
/// name, to a loan of that field of the value.
struct Invariant {
    func: usize,
    this: Var,
    fields: Vec<(String, Var)>,
}

/// How the `ensures` clauses of a function are checked (v0.74): when it
/// returns, the hidden function at `checker` gets the returned value as
/// `result` and the copy of each parameter made on entry, which `kept`
/// says where to find.
struct Ensures {
    checker: usize,
    kept: Vec<Var>,
    /// The function returns a `Result`: only the value inside `Ok` is
    /// checked, and an `Err` is returned as it is.
    of_result: bool,
}

/// What a frame is running (v0.74).
/// What a frame that checks a contract checks. Every other frame has none.
enum FrameKind {
    /// The `ensures` clauses of a function that has just returned. With a
    /// shape, the value checked came out of `Result.Ok` and goes back in.
    Ensures(Option<Rc<Shape>>),
    /// The invariants of a struct value that was just built, which the
    /// frame hands back.
    Built,
    /// The invariants of a struct after a field in it was assigned, with
    /// what to write instead when the struct is a variable.
    Assigned(Option<String>),
    /// The invariants of one struct of a value `from_json` decoded
    /// (v0.77), with the structs still to check. A clause that does not
    /// hold makes the decode an `Err`; when all hold, the frame hands the
    /// program `Result.Ok` of the value.
    Decoded(Box<json::Decoding>),
}

impl Prepared {
    fn new(
        program: &Program,
        types: &HashMap<Span, Type>,
        checks: &crate::currency::CurrencyChecks,
        json: &crate::json::Codecs,
    ) -> Prepared {
        // Where the code that is compiled stands in the source.
        let mut compiled: Vec<Span> = Vec::new();
        let mut funcs: Vec<CompiledFn> = Vec::new();
        let mut invariants: HashMap<String, Invariant> = HashMap::new();
        let mut main = None;
        let mut tests = Vec::new();
        let user_fns = user_functions(program);
        let lambdas = std::cell::RefCell::new(Vec::new());
        let consts: Vec<&ConstDecl> = program
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Const(decl) => Some(decl),
                _ => None,
            })
            .collect();
        // What the invariants checked while a constant is built read.
        let needs = crate::contracts::constant_needs(program);
        // The enums whose variants all have no fields (v0.93).
        let tags = program.items.iter().filter_map(|item| match item {
            Item::Enum(decl) if decl.variants.iter().all(|v| v.fields.is_empty()) => {
                Some(decl.name.clone())
            }
            _ => None,
        });
        let consts = constant_order(&consts, &needs);
        let checks = &compile::Checks {
            all: checks,
            tags: tags.collect(),
            json,
            emitted: std::cell::RefCell::new(std::collections::HashSet::new()),
            names: std::cell::RefCell::new(Names::default()),
            consts: consts
                .iter()
                .enumerate()
                .map(|(at, decl)| (const_slot(&decl.name), at as u32))
                .collect(),
        };
        for item in &program.items {
            match item {
                Item::Function(func) => {
                    let (mut body, checker) =
                        compile_function(func, types, checks, &user_fns, &lambdas);
                    compiled.push(func.body.span);
                    compiled.extend(func.contracts.iter().map(|clause| clause.cond.span()));
                    // The hidden function that checks the `ensures`
                    // clauses (v0.74) follows the function it belongs to.
                    let checker = checker.map(|(checker, kept)| {
                        body.ensures = Some(Ensures {
                            checker: funcs.len() + 1,
                            kept,
                            of_result: matches!(
                                &func.ret,
                                Type::Named(name, args) | Type::Enum(name, args)
                                    if name == "Result" && args.len() == 2
                            ),
                        });
                        checker
                    });
                    funcs.push(body);
                    funcs.extend(checker);
                }
                // A struct's invariants (v0.74) are one hidden function.
                Item::Struct(decl) if !decl.invariants.is_empty() => {
                    let (code, this, fields) =
                        compile_invariants(decl, types, checks, &user_fns, &lambdas);
                    compiled.extend(decl.invariants.iter().map(|clause| clause.cond.span()));
                    invariants.entry(decl.name.clone()).or_insert(Invariant {
                        func: funcs.len(),
                        this,
                        fields,
                    });
                    funcs.push(code);
                }
                Item::Main(body) => {
                    compiled.push(body.body.span);
                    main = Some(funcs.len());
                    let (code, kinds) =
                        compile_block(&body.body, types, checks, &user_fns, true, &lambdas);
                    funcs.push(CompiledFn {
                        name: "<main>".to_string(),
                        params: Vec::new(),
                        code,
                        kinds,
                        ensures: None,
                        ..CompiledFn::default()
                    });
                }
                // A test runs like `main`: `?` stops it, `return` is not allowed.
                Item::Test(test) => {
                    compiled.push(test.body.span);
                    tests.push((test.name.clone(), funcs.len()));
                    let (code, kinds) =
                        compile_block(&test.body, types, checks, &user_fns, true, &lambdas);
                    funcs.push(CompiledFn {
                        name: format!("<test {}>", test.name),
                        params: Vec::new(),
                        code,
                        kinds,
                        ensures: None,
                        ..CompiledFn::default()
                    });
                }
                // `impl` blocks were rewritten into functions by the type checker.
                Item::Struct(_)
                | Item::Enum(_)
                | Item::Impl(_)
                | Item::Trait(_)
                | Item::Import(_)
                | Item::Const(_)
                | Item::Allow(_) => {}
            }
        }
        let constants = (!consts.is_empty()).then(|| {
            funcs.push(CompiledFn {
                name: "<constants>".to_string(),
                params: Vec::new(),
                code: compile_constants(&consts, types, checks, &user_fns, &lambdas),
                ensures: None,
                ..CompiledFn::default()
            });
            funcs.len() - 1
        });
        let displays = shape_displays(program);
        let owners = shape_owners(program);
        let mut tags = Vec::new();
        let shapes: HashMap<String, Rc<Shape>> = struct_fields(program)
            .into_iter()
            .map(|(name, fields)| {
                let display = displays.get(&name).cloned().unwrap_or_else(|| name.clone());
                let owner = owners.get(&name).cloned().unwrap_or_default();
                let mut shape = Shape::new(name.clone(), fields, display, owner);
                let tag = checks.tags.contains(&shape.owner);
                shape.tag = tag.then_some(tags.len() as u32);
                let shape = Rc::new(shape);
                if shape.tag.is_some() {
                    tags.push(Rc::clone(&shape));
                }
                (name, shape)
            })
            .collect();
        let mut names = HashMap::new();
        for (index, func) in funcs.iter().enumerate() {
            if !func.name.starts_with('<') {
                names.insert(func.name.clone(), index);
            }
        }
        let func_values = names
            .iter()
            .map(|(name, &func)| {
                let closure = Closure {
                    counted: std::cell::Cell::new(0),
                    func,
                    captured: Vec::new(),
                    name: Some(name.clone()),
                };
                (name.clone(), Rc::new(closure))
            })
            .collect();
        let lambda_base = funcs.len();
        funcs.extend(lambdas.into_inner());
        compiled.extend(consts.iter().map(|decl| decl.init.span()));
        // Every check of a value that code compiled above can produce is
        // in that code (v0.75). One that is not would let an amount into
        // a `money[X]` place unchecked, so the program does not start.
        let emitted = checks.emitted.borrow();
        let inside = |outer: &Span, inner: &Span| {
            let at = |pos: crate::span::Pos| (pos.line, pos.column);
            at(outer.start) <= at(inner.start) && at(inner.end) <= at(outer.end)
        };
        let mut missed: Vec<Span> = checks
            .all
            .keys()
            .filter(|span| !emitted.contains(span) && compiled.iter().any(|c| inside(c, span)))
            .copied()
            .collect();
        missed.sort_by_key(|span| (span.start.line, span.start.column));
        let unchecked = missed.first().copied();
        let holder_name = checks.names.borrow_mut().id(json::HOLDER);
        let var_names = checks.names.take().into_list();
        // The fast paths (v0.83), once every function has its position.
        let unwraps = reads::UNWRAPS
            .iter()
            .filter_map(|name| {
                let func = funcs.get(*names.get(*name)?)?;
                Some((name.to_string(), Rc::new(reads::unwrap_of(&func.code)?)))
            })
            .collect();
        let heads = std::cell::RefCell::new(hot::Heads::new(funcs.len()));
        let linked = hot::Program {
            heads: &heads,
            funcs: &names,
            unwraps: &unwraps,
            shapes: &shapes,
            checked: &|name| invariants.contains_key(name),
        };
        for (at, func) in funcs.iter_mut().enumerate() {
            func.fast = hot::link(at, &func.code, &func.kinds, &linked);
            func.entry_bytes = hot::entry_bytes(&func.params, &var_names);
            func.simple_params = func
                .params
                .iter()
                .enumerate()
                .all(|(i, var)| var.at as usize == i);
        }
        Prepared {
            heads: heads.into_inner().list,
            whole: flat::Whole::of(&funcs),
            var_names,
            holder_name,
            variants: builtins::PRELUDE_VARIANTS.map(|name| shapes.get(name).cloned()),
            unchecked,
            funcs,
            names,
            func_values,
            shapes,
            tags,
            main,
            tests,
            lambda_base,
            constants,
            invariants,
        }
    }

    /// Run the compiled body at `entry` in a fresh interpreter.
    /// `in_test` says whose advice a stop gives (v0.79): `sarfar test`'s
    /// or `sarfar run`'s.
    fn run<'a>(
        &'a self,
        file: &'a str,
        source: &'a str,
        entry: usize,
        options: &'a RunOptions,
        audit: Option<&'a mut crate::audit::Recorder>,
        in_test: bool,
    ) -> ExecOutput {
        let audited = audit.is_some();
        if let Some(span) = self.unchecked {
            return ExecOutput {
                stdout: String::new(),
                diagnostics: vec![internal(
                    file,
                    source,
                    span,
                    "a currency check was not compiled, so the program was not run",
                )],
                result: None,
                approval: None,
                steps: 0,
                steps_over: 0,
                stdout_cut: None,
                memory_peak: 0,
            };
        }
        let mut vm = Vm {
            file,
            source,
            funcs: &self.funcs,
            names: &self.names,
            func_values: &self.func_values,
            shapes: &self.shapes,
            tags: &self.tags,
            lambda_base: self.lambda_base,
            steps: 0,
            max_steps: options.max_steps.unwrap_or(u64::MAX),
            frames: vec![Frame {
                func: entry,
                ip: 0,
                scope_base: 0,
                base: 0,
                stack_base: 0,
                loops: Loops::default(),
                call_span: None,
                kind: None,
                again: 0,
            }],
            scopes: Vec::new(),
            slots: Vec::new(),
            loops: Vec::new(),
            base: 0,
            var_names: &self.var_names,
            holder_name: self.holder_name,
            variants: &self.variants,
            heads: &self.heads,
            heat: flat::heat(self.heads.len()),
            flat: Some(Box::new(flat::Flat::new(&self.whole))),
            tuple_shapes: HashMap::new(),
            stack: Vec::new(),
            stdout: String::new(),
            limit: recursion_limit(),
            io: io::Io::new(options),
            invariants: &self.invariants,
            checking: Vec::new(),
            returned: None,
            parsed: Vec::new(),
            db: db::Sessions::default(),
            asking: approvals::Asking::default(),
            in_test,
            budget: budget::Budget::new(options.max_memory, audited),
            counted_lists: 0,
            absent: Vec::new(),
            output_used: 0,
            max_output: options.max_output.unwrap_or(u64::MAX),
            guarded: crate::audit::guarded_path(options),
            audit,
        };
        // The constants are computed first, into an outermost scope that
        // stays for the whole run (v0.36).
        if let Some(init) = self.constants {
            vm.push_scope();
            vm.frames[0].func = init;
            if let Err(diag) = vm.run() {
                let diag = vm.in_contract(*diag);
                return ExecOutput {
                    steps: vm.steps.min(vm.max_steps),
                    steps_over: vm.steps.saturating_sub(vm.max_steps),
                    stdout_cut: None,
                    memory_peak: vm.peak(),
                    stdout: vm.stdout,
                    diagnostics: vec![diag],
                    result: None,
                    approval: None,
                };
            }
            vm.base = vm.slots.len();
            vm.frames = vec![Frame {
                func: entry,
                ip: 0,
                scope_base: vm.scopes.len(),
                base: vm.base,
                stack_base: 0,
                loops: Loops::default(),
                call_span: None,
                kind: None,
                again: 0,
            }];
            // A step limit is for `main` or the test (v0.40). Constants
            // cannot loop or call, so computing them always ends, and it
            // does not use up the test's steps.
            vm.steps = 0;
        }
        let result = vm.run();
        vm.close_databases();
        let result = vm.asked_as_expected(result);
        let (steps, memory_peak) = (vm.steps.min(vm.max_steps), vm.peak());
        let steps_over = vm.steps.saturating_sub(vm.max_steps);
        match result {
            Ok(()) => ExecOutput {
                stdout: vm.stdout,
                diagnostics: Vec::new(),
                result: vm.io.result,
                approval: None,
                steps,
                steps_over,
                stdout_cut: None,
                memory_peak,
            },
            Err(diag) => {
                let diag = vm.in_contract(*diag);
                ExecOutput {
                    stdout: vm.stdout,
                    diagnostics: vec![diag],
                    result: None,
                    approval: vm.asking.pending,
                    steps,
                    steps_over,
                    stdout_cut: None,
                    memory_peak,
                }
            }
        }
    }
}

#[derive(Default)]
struct CompiledFn {
    name: String,
    params: Vec<Var>,
    code: Vec<Op>,
    /// The kinds of the plain values that some of its ops leave, as the type
    /// checker typed them, by position, and of what it returns (v0.89).
    kinds: Vec<(u32, flat::Kind)>,
    gives: Option<flat::Kind>,
    /// How its `ensures` clauses are checked when it returns (v0.74).
    ensures: Option<Ensures>,
    /// What the run may do in one go, for each op of `code` (v0.83).
    fast: hot::Fast,
    /// What a call adds to the memory estimate.
    entry_bytes: u64,
    /// Whether each parameter is the variable of its own position, as it
    /// is unless two have one name.
    simple_params: bool,
}

/// The loops of a frame, which are among those of every frame in
/// `Vm::loops`.
#[derive(Clone, Copy, Default)]
struct Loops {
    base: u32,
    /// The room the memory model counts for them: that of the list each
    /// frame had until v0.83, which doubled as it filled.
    room: u32,
}

impl Loops {
    #[inline(always)]
    fn at(base: usize) -> Loops {
        Loops {
            base: base as u32,
            room: 0,
        }
    }
}

struct Frame {
    func: usize,
    ip: usize,
    scope_base: usize,
    /// Where its variables begin in `Vm::slots` (v0.83).
    base: usize,
    /// Operand-stack height when the frame began. `return` cuts the stack back
    /// to it, because `?` (v0.17) can return from the middle of an expression
    /// with partial operands still on the stack.
    stack_base: usize,
    loops: Loops,
    /// The call that made this frame; `None` for `main` or a test. Used to
    /// report a stop inside the prelude where the program called it (v0.35).
    /// For a frame that checks a contract (v0.74), what is being checked:
    /// the `return`, the struct literal, or the assignment.
    call_span: Option<Span>,
    kind: Option<Box<FrameKind>>,
    /// Where the region that left this frame for one op goes on after it, as
    /// one more than its position in `Flat::doors` (v0.93); 0 for none.
    again: u32,
}

type Rt<T> = Result<T, Box<Diagnostic>>;

struct Vm<'a> {
    file: &'a str,
    source: &'a str,
    funcs: &'a [CompiledFn],
    names: &'a HashMap<String, usize>,
    func_values: &'a HashMap<String, Rc<Closure>>,
    shapes: &'a HashMap<String, Rc<Shape>>,
    tags: &'a [Rc<Shape>],
    /// Index in `funcs` of the first closure body (v0.25).
    lambda_base: usize,
    /// Steps taken so far, and how many may be taken before a loop or call
    /// stops with `SFR-E0064` (v0.40). A step is an op, plus, under a
    /// limit, the [`weight`] of what it copies or a built-in builds.
    /// Without a limit, `u64::MAX`, which is never reached.
    steps: u64,
    max_steps: u64,
    frames: Vec<Frame>,
    /// The blocks that are running, in every frame, and the variables they
    /// have bound (v0.83): a variable is found by its position, which the
    /// op that names it holds, at any depth of blocks and of recursion.
    scopes: Vec<Scope>,
    slots: Vec<Slot>,
    /// The loops that are running, in every frame (v0.84).
    loops: Vec<Loop>,
    /// Where the running frame's variables begin in `slots`.
    base: usize,
    var_names: &'a [Name],
    holder_name: u32,
    variants: &'a [Option<Rc<Shape>>; 4],
    /// Where functions and loops begin, how soon each is compiled to work in
    /// registers, and that code (v0.89, see `flat`).
    heads: &'a [flat::Head],
    heat: Vec<u32>,
    flat: Option<Box<flat::Flat>>,
    /// The shape of a tuple of each size made so far (v0.79): every
    /// tuple of a size shares one.
    tuple_shapes: HashMap<usize, Rc<Shape>>,
    stack: Vec<Value>,
    stdout: String,
    limit: u32,
    /// Arguments, standard input, streaming, and file permissions (v0.18).
    io: io::Io<'a>,
    /// The structs that have invariants (v0.74), by shape name.
    invariants: &'a HashMap<String, Invariant>,
    /// The contract clauses whose conditions are running, innermost last
    /// (v0.74).
    checking: Vec<Rc<Clause>>,
    /// Where the last `return` that ran is written (v0.74).
    returned: Option<Span>,
    /// The documents `from_json` has read and not yet built a value
    /// from (v0.77), the innermost last: between the two, the default
    /// values the document needs are computed.
    parsed: Vec<json::Parsed>,
    /// The sessions with databases (v0.86).
    db: db::Sessions,
    /// What was asked of a person (v0.87).
    asking: approvals::Asking,
    /// Running a test (v0.79): a stop gives `sarfar test`'s advice.
    in_test: bool,
    /// The memory budget (v0.79).
    budget: budget::Budget,
    /// What the estimate counts of the interpreter's own lists (v0.84).
    counted_lists: u64,
    /// The texts that were moved from their variables where the ops copy them,
    /// the last one last (v0.93, see `append`).
    absent: Vec<append::Absent>,
    /// Bytes of output so far, and the cap on them (v0.79; `u64::MAX`
    /// without one).
    output_used: u64,
    max_output: u64,
    /// The audit log (v0.79), and its file, which the program may never
    /// read or write.
    audit: Option<&'a mut crate::audit::Recorder>,
    guarded: Option<std::path::PathBuf>,
}

impl<'a> Vm<'a> {
    fn run(&mut self) -> Rt<()> {
        // The memory count starts from what is there: the first frame and
        // scope, and what the constants left (v0.79).
        if self.budget.on {
            let now = self.measure();
            self.budget.measured(now);
            self.counted_lists = self.lists();
        }
        let counts = self.metered();
        loop {
            // As far as the fast paths go, then one op (v0.83).
            if counts {
                self.run_hot::<true>();
            } else {
                self.run_hot::<false>();
            }
            if self.run_op()? {
                return Ok(());
            }
        }
    }

    /// Run the next op, and count it. `true` when the program has ended.
    fn run_op(&mut self) -> Rt<bool> {
        let frame_idx = self.frames.len() - 1;
        let func = self.frames[frame_idx].func;
        let ip = self.frames[frame_idx].ip;
        if ip >= self.funcs[func].code.len() {
            if self.frames.len() == 1 {
                return Ok(true);
            }
            let span = Span::point(1, 1);
            return Err(self.internal(span, "function finished without returning"));
        }
        // The op is read where it is, never copied (v0.79): copying a
        // literal of eight megabytes on every run of it was work no
        // step paid for.
        let funcs: &'a [CompiledFn] = self.funcs;
        let op: &'a Op = &funcs[func].code[ip];
        self.frames[frame_idx].ip = ip + 1;
        if self.budget.on {
            let alloc = Alloc::of(op);
            if !self.absent.is_empty() {
                self.bring_back(op);
            }
            self.step(op)?;
            self.account(alloc, func, ip)?;
        } else {
            self.step(op)?;
        }
        self.steps += 1;
        // Checked after every op (v0.79): once `N` steps are spent no
        // further op runs, loop or not. A program that ends at the
        // `N`th step ends.
        if self.steps >= self.max_steps && !self.finished() {
            self.check_steps(frame_idx, ip)?;
        }
        Ok(false)
    }

    /// Where the running code stopped at the step limit, when the op that
    /// spent the last step neither jumped back nor called (v0.79): inside a
    /// loop of its function, the loop; else inside a call, the call; else
    /// the op itself, in straight-line code.
    fn stopped_here(&self) -> Box<Diagnostic> {
        let Some(frame) = self.frames.last() else {
            return self.step_diag(None, false);
        };
        let code = &self.funcs[frame.func].code;
        let at = frame.ip.saturating_sub(1);
        // The innermost loop around `at`: of the jumps back from `at` or
        // after it to `at` or before it, the one that jumps furthest in.
        let back = code
            .iter()
            .enumerate()
            .skip(at)
            .filter_map(|(j, op)| match op {
                Op::Jump(target)
                | Op::ForNext { body: target }
                | Op::RepeatNext { body: target, .. }
                    if *target <= at =>
                {
                    Some((j, *target))
                }
                _ => None,
            })
            .max_by_key(|&(_, target)| target);
        if let Some((j, target)) = back {
            let span = code
                .get(j)
                .and_then(Op::span)
                .or_else(|| code.get(target..)?.iter().find_map(Op::span));
            return self.step_diag(span, true);
        }
        if self.frames.len() > 1 {
            return self.step_diag(frame.call_span, true);
        }
        // The op, or the nearest one before it with a place, or else the
        // first after it (the literal its values are for).
        let span = code
            .get(..=at.min(code.len().saturating_sub(1)))
            .and_then(|code| code.iter().rev().find_map(Op::span))
            .or_else(|| code.get(at..)?.iter().find_map(Op::span));
        self.step_diag(span, false)
    }

    /// Charge `n` steps for work about to be done, and stop first if
    /// they pass the limit (v0.79): a built-in that will touch a million
    /// values costs a million steps before it touches them.
    pub(super) fn pre_charge(&mut self, n: u64) -> Rt<()> {
        if !self.limited() || n == 0 {
            return Ok(());
        }
        self.steps = self.steps.saturating_add(n);
        if self.steps > self.max_steps {
            return Err(self.stopped_here());
        }
        Ok(())
    }

    /// The step limit (v0.40). Every op is a step, in the program, the
    /// prelude, and closures alike, and copies and built-ins add their
    /// size (see [`weight`]). Since v0.79 the op that passes the limit
    /// stops the run, wherever it is: straight-line code with heavy
    /// built-ins is bounded too, not only loops and calls. `frame_idx` and
    /// `ip` are where the op that just ran was.
    fn finished(&self) -> bool {
        self.frames.len() == 1 && self.frames[0].ip >= self.funcs[self.frames[0].func].code.len()
    }

    fn check_steps(&self, frame_idx: usize, ip: usize) -> Rt<()> {
        let called = self.frames.len() > frame_idx + 1;
        let went_back = self.frames.len() == frame_idx + 1 && self.frames[frame_idx].ip <= ip;
        if called {
            // The call that was just made.
            let span = self.frames.last().and_then(|frame| frame.call_span);
            return Err(self.step_diag(span, true));
        }
        if went_back {
            // The loop: the op that jumped back, or the first op with a
            // span where it jumped to, which is the loop's condition or the
            // start of its body.
            let frame = &self.frames[frame_idx];
            let code = &self.funcs[frame.func].code;
            let span = code
                .get(ip)
                .and_then(Op::span)
                .or_else(|| code.get(frame.ip..)?.iter().find_map(Op::span));
            return Err(self.step_diag(span, true));
        }
        Err(self.stopped_here())
    }

    /// `SFR-E0064` at `span`; `looped` when a loop jumped back or a call
    /// was made.
    fn step_diag(&self, span: Option<Span>, looped: bool) -> Box<Diagnostic> {
        // Inside the prelude, point at the program's own call.
        let at = self.user_span(span.unwrap_or(Span::point(1, 1)));
        // `sarfar run --max-steps` (v0.79) names its own flag; a test and
        // `sarfar mcp` keep the advice of v0.44.
        let fix = if self.in_test || self.io.interface() == crate::Interface::Mcp {
            format!("Check that the loop's condition can become false, or that the recursion stops. If the work is only long, raise the limit: `sarfar test --timeout-steps N` (the default for a test is {}), or for `sarfar mcp` the `max_steps` argument (the default is {}).", crate::DEFAULT_TEST_STEPS, crate::DEFAULT_MCP_STEPS)
        } else {
            format!(
                "Check that the loop's condition can become false, or that the recursion stops. If the work is only long, raise the limit: `sarfar {} --max-steps {}` doubles it.",
                self.io.command(),
                self.max_steps.saturating_mul(2))
        };
        self.diag(
            ErrorId::StepLimit,
            at,
            if looped {
                format!(
                    "stopped after {} interpreter steps; this loop or call may never end",
                    self.max_steps
                )
            } else {
                format!(
                    "stopped after {} interpreter steps, the limit, in the middle of this work",
                    self.max_steps
                )
            },
            Some(fix),
        )
    }

    /// Whether a step limit is set. Only then is the work of copies and
    /// built-ins measured, so `sarfar run` does none of it (v0.40).
    fn limited(&self) -> bool {
        self.max_steps != u64::MAX
    }

    /// Count `n` steps more than the op itself (v0.40).
    fn charge_steps(&mut self, n: u64) {
        if self.limited() {
            self.steps = self.steps.saturating_add(n);
        }
    }

    /// Count a copy of `value`: see [`weight`] (v0.40). It is also an
    /// allocation for the memory budget (v0.79).
    fn charge(&mut self, value: &Value) {
        if self.limited() {
            self.steps = self.steps.saturating_add(weight(value));
        }
        if self.budget.on {
            self.budget.add(budget::extra(value));
        }
    }

    fn step(&mut self, op: &'a Op) -> Rt<()> {
        match *op {
            Op::Int(n) => self.stack.push(Value::Int(n)),
            Op::Float(x) => self.stack.push(Value::Float(x)),
            Op::Decimal(d) => self.stack.push(Value::Decimal(d)),
            Op::Bool(b) => self.stack.push(Value::Bool(b)),
            Op::Str(ref text) => {
                // A literal is a new copy of its text each time it runs:
                // under a step limit it costs a step per 1,024 bytes, as
                // any copy does (v0.79).
                let value = Value::Str(text.clone());
                self.charge_steps(weight(&value));
                self.stack.push(value);
            }
            Op::Load { var, span, take } => {
                let value = self.lookup(var, span, take)?;
                self.stack.push(value);
            }
            Op::Bind { var, mutable } => {
                let value = self.pop(Span::point(1, 1))?;
                self.bind(var, value, mutable);
            }
            Op::Builtin { which, argc, span } => {
                // What a built-in may build from little is counted before
                // it is built (v0.79), in steps and in memory; so is what
                // it reads through a loan.
                let mut sized = false;
                if self.limited() || self.budget.limited() {
                    self.pre_charge(self.loan_weight(which, argc))?;
                    self.pre_charge(self.text_read_weight(which, argc))?;
                    if let Some((bytes, steps)) = self.result_size(which, argc) {
                        sized = true;
                        self.pre_charge(steps)?;
                        if self.budget.limited() {
                            self.reserve(bytes, which.name(), span)?;
                        }
                    }
                }
                self.builtin(which, argc, span)?;
                // Under a step limit, what a built-in builds counts too
                // (v0.40); what it moves out of an array or map does not.
                if self.limited()
                    && !sized
                    && !matches!(
                        which,
                        Builtin::Pop | Builtin::MapRemove | Builtin::MapInsert
                    )
                {
                    let extra = self.stack.last().map_or(0, weight);
                    self.charge_steps(extra);
                }
            }
            Op::Json {
                which,
                ref codec,
                span,
            } => self.json(which, codec, span)?,
            Op::Database { ref call, span } => self.database(call, span)?,
            Op::Approval { ref names, span } => self.approval(names, span)?,
            Op::JsonParse { ref codec, span } => self.json_parse(codec, span)?,
            Op::JsonNeeds { index, target } => {
                if !self.json_needs(index) {
                    self.set_ip(target);
                }
            }
            Op::JsonDefault { index } => {
                let value = self.pop(Span::point(1, 1))?;
                self.json_default(index, value);
            }
            Op::CheckCurrency { ref check, span } => self.check_currency(check, span)?,
            Op::AssertCurrency { code, each, span } => self.assert_currency(code, each, span)?,
            Op::Deref { span } => match self.pop(span)? {
                Value::Ref { slot, name, path } => {
                    let value = self.value_at(slot, &path).cloned().ok_or_else(|| {
                        self.internal(span, &format!("loan of `{name}` outlived its owner"))
                    })?;
                    self.charge(&value);
                    self.stack.push(value);
                }
                other => self.stack.push(other),
            },
            Op::Borrow {
                var,
                ref path,
                span,
            } => {
                let indexes = self.pop_indexes(path, span)?;
                // Lending a loan passes on the original owner.
                let (slot, owner, mut resolved) = self.owner(var);
                self.resolve_path(slot, &owner, &mut resolved, path, &indexes, span)?;
                self.stack.push(Value::Ref {
                    slot,
                    name: owner,
                    path: resolved,
                });
            }
            Op::ReadPlace {
                var,
                ref path,
                span,
            } => {
                let indexes = self.pop_indexes(path, span)?;
                let (slot, owner, mut resolved) = self.owner(var);
                self.resolve_path(slot, &owner, &mut resolved, path, &indexes, span)?;
                let value = self
                    .value_at(slot, &resolved)
                    .cloned()
                    .ok_or_else(|| self.internal(span, &format!("use of moved value `{owner}`")))?;
                self.charge(&value);
                self.stack.push(value);
            }
            Op::Assign { var, span } => {
                let value = self.pop(span)?;
                self.assign(var, value, span)?;
            }
            Op::PlaceAssign {
                var,
                ref path,
                span,
            } => {
                let value = self.pop(span)?;
                let indexes = self.pop_indexes(path, span)?;
                let (slot, owner, resolved, own) =
                    self.place_assign(var, path, &indexes, value, span)?;
                // The invariants of every struct the place is inside (v0.74).
                if !self.invariants.is_empty() {
                    self.check_assigned(var, slot, &owner, &resolved, own, span)?;
                }
            }
            Op::Field { ref name, span } => match self.pop(span)? {
                Value::Struct { shape, mut fields } => {
                    let i = self.field_slot(&shape, name, span)?;
                    self.stack.push(fields.swap_remove(i));
                }
                // `r.start`, `r.end`, `r.step` (v0.58).
                Value::Range(range) => match range.field(name) {
                    Some(n) => self.stack.push(Value::Int(n)),
                    None => return Err(self.internal(span, "unknown field of a range")),
                },
                _ => return Err(self.internal(span, "field of a non-struct")),
            },
            Op::IsVariant { ref key, span } => match self.pop(span)? {
                Value::Struct { shape, .. } => self.stack.push(Value::Bool(shape.name == *key)),
                _ => return Err(self.internal(span, "matched a value that is not an enum")),
            },
            Op::MakeStruct {
                ref name,
                ref fields,
                base,
                span,
            } => {
                let Some(shape) = self.shapes.get(name).cloned() else {
                    return Err(self.internal(span, &format!("unknown struct `{name}`")));
                };
                // `..base` (v0.41): every field starts as the base's.
                let mut slots: Vec<Option<Value>> = if base {
                    match self.pop(span)? {
                        Value::Struct { mut fields, .. } => std::mem::take(&mut fields.0)
                            .into_iter()
                            .map(Some)
                            .collect(),
                        _ => return Err(self.internal(span, "`..base` is not a struct")),
                    }
                } else {
                    vec![None; shape.fields.len()]
                };
                let mut written = Vec::with_capacity(fields.len());
                for field in fields.iter().rev() {
                    written.push((field, self.pop(span)?));
                }
                for (field, value) in written {
                    let i = self.field_slot(&shape, field, span)?;
                    slots[i] = Some(value);
                }
                let values: Option<Vec<Value>> = slots.into_iter().collect();
                let Some(values) = values else {
                    return Err(self.internal(span, "struct literal left a field unset"));
                };
                let built = Value::Struct {
                    shape,
                    fields: Fields(values),
                };
                // A struct with invariants (v0.74) is handed to the code
                // that checks them, which hands it back.
                match self.invariants.get(name) {
                    Some(invariant) => self.check_built(invariant, built, span)?,
                    None => self.stack.push(built),
                }
            }
            Op::Neg { span } => match self.pop(span)? {
                Value::Int(n) => match n.checked_neg() {
                    Some(value) => self.stack.push(Value::Int(value)),
                    None => return Err(self.overflow(span, "-")),
                },
                Value::Float(x) => self.stack.push(Value::Float(-x)),
                // v0.71: the smallest decimal has no negation; say so as a
                // decimal, not as an integer.
                Value::Decimal(d) => match d.checked_neg() {
                    Ok(d) => self.stack.push(Value::Decimal(d)),
                    Err(e) => return Err(self.decimal_error(e, "-", false, span)),
                },
                Value::Money(m) => match m.checked_neg() {
                    Ok(m) => self.stack.push(Value::Money(m)),
                    Err(e) => return Err(self.money_error(e, "-", span)),
                },
                _ => return Err(self.internal(span, "negated a value that is not a number")),
            },
            Op::Not { span } => {
                let value = self.pop_bool(span)?;
                self.stack.push(Value::Bool(!value));
            }
            Op::Binary { op, span } => {
                let right = self.pop(span)?;
                let left = self.pop(span)?;
                // `int / int` drops its remainder: the audit log records
                // each division that had one (v0.79).
                let dropped = match (&left, &right) {
                    (Value::Int(l), Value::Int(r))
                        if op == BinOp::Div && *r != 0 && self.audited() =>
                    {
                        (l.checked_rem(*r).is_some_and(|rem| rem != 0)).then_some((*l, *r))
                    }
                    _ => None,
                };
                let result = self.binary(op, left, right, span)?;
                if let (Some((l, r)), Value::Int(q)) = (dropped, &result) {
                    let exact = crate::exact::Ratio::from_int(i128::from(l))
                        .div(&crate::exact::Ratio::from_int(i128::from(r)));
                    let rounded = crate::exact::Ratio::from_int(i128::from(*q));
                    self.record_lossy(span, "/", "Down", exact, rounded, q.to_string())?;
                }
                self.stack.push(result);
            }
            Op::DecimalArith {
                op,
                span,
                ref operands,
            } => {
                let right = self.pop_decimal(span)?;
                let left = self.pop_decimal(span)?;
                let result = self.exact_decimal_arith(op, left, right, operands, span)?;
                self.stack.push(Value::Decimal(result));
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
                self.charge(&value);
                self.stack.push(value);
            }
            Op::Pop => {
                self.pop(Span::point(1, 1))?;
            }
            Op::MakeMap(count) => {
                let mut pairs = Vec::with_capacity(count);
                for _ in 0..count {
                    let value = self.pop(Span::point(1, 1))?;
                    let key = self.pop(Span::point(1, 1))?;
                    pairs.push((key, value));
                }
                let mut map = std::collections::BTreeMap::new();
                // Entries were popped last first; insert in written order so a
                // repeated key keeps its last value.
                for (key, value) in pairs.into_iter().rev() {
                    let key = MapKey::from_value(key).ok_or_else(|| {
                        self.internal(Span::point(1, 1), "map key is not int or string")
                    })?;
                    map.insert(key, value);
                }
                self.stack.push(Value::Map(map));
            }
            // A tuple is a struct with an unnamed shape whose fields are
            // `0`, `1`, ..., so `t.0`, `t.0 = v`, and `&t.0` work as for
            // fields (v0.32).
            Op::MakeTuple(count) => {
                let mut items = Vec::with_capacity(count);
                for _ in 0..count {
                    items.push(self.pop(Span::point(1, 1))?);
                }
                items.reverse();
                let shape = self.tuple_shape(count);
                self.stack.push(Value::Struct {
                    shape,
                    fields: Fields(items),
                });
            }
            Op::MakeSet(count) => {
                let mut set = std::collections::BTreeSet::new();
                for _ in 0..count {
                    let value = self.pop(Span::point(1, 1))?;
                    let key = MapKey::from_value(value).ok_or_else(|| {
                        self.internal(Span::point(1, 1), "set value is not int or string")
                    })?;
                    set.insert(key);
                }
                self.stack.push(Value::Set(set));
            }
            Op::Untuple { count, span } => match self.pop(span)? {
                Value::Struct { mut fields, .. } if fields.len() == count => {
                    self.stack.append(&mut fields.0);
                }
                _ => return Err(self.internal(span, "took apart a value that is not a tuple")),
            },
            Op::Unfields { ref names, span } => match self.pop(span)? {
                Value::Struct { shape, mut fields } => {
                    // Each field is taken once: a name appears once per
                    // pattern.
                    for name in names {
                        let i = self.field_slot(&shape, name, span)?;
                        let value = std::mem::replace(&mut fields[i], Value::Bool(false));
                        self.stack.push(value);
                    }
                }
                _ => return Err(self.internal(span, "took apart a value that is not a struct")),
            },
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
                        let item = items[i].clone();
                        self.charge(&item);
                        self.stack.push(item);
                    }
                    _ => return Err(self.internal(span, "indexed a non-array")),
                }
            }
            Op::Echo { span } => {
                let value = self.pop(span)?;
                let mut line = self.shown_text(&value, "echo", true, span)?;
                line.push('\n');
                self.write_out(&line, "echo", span)?;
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
            Op::Stringify { output, span } => {
                let value = self.pop(span)?;
                let text = self.shown_text(&value, "the text of an interpolation", false, span)?;
                if !output {
                    self.float_text(&value, "interpolation", &text, span)?;
                }
                self.stack.push(Value::Str(text));
            }
            Op::Call {
                ref name,
                argc,
                span,
            } => self.call(name, argc, span)?,
            Op::CallDyn {
                ref method,
                argc,
                span,
            } => self.call_dyn(method, argc, span)?,
            Op::Return { span } => self.ret(span)?,
            Op::Try { in_main, span } => self.try_op(in_main, span)?,
            Op::Enter => self.push_scope(),
            Op::Exit => {
                self.pop_scope();
            }
            Op::PopLoop => {
                self.pop_loop();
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
                    self.push_loop(Loop::Repeat { left: n });
                }
            }
            Op::RepeatNext { body, span } => {
                let frame = self.frames.last_mut().expect("frame");
                let done = match self.loops.last_mut() {
                    Some(Loop::Repeat { left }) => {
                        *left -= 1;
                        *left == 0
                    }
                    _ => return Err(self.internal(span, "repeat continuation without a repeat")),
                };
                if done {
                    self.pop_loop();
                } else {
                    frame.ip = body;
                }
            }
            Op::ForRange {
                var,
                inclusive,
                after,
                span,
            } => {
                let end = self.pop_int(span)?;
                let start = self.pop_int(span)?;
                // The last number counted. No `+ 1` ever runs past it, so
                // ranges that end at `int`'s limits do not overflow.
                let last = if inclusive {
                    (start <= end).then_some(end)
                } else {
                    (start < end).then(|| end - 1)
                };
                match last {
                    None => self.set_ip(after),
                    Some(last) => self.push_loop(Loop::Range {
                        current: start,
                        last,
                        step: 1,
                        var,
                    }),
                }
            }
            Op::MakeRange { inclusive } => {
                let span = Span::point(1, 1);
                let end = self.pop_int(span)?;
                let start = self.pop_int(span)?;
                self.stack
                    .push(Value::Range(Box::new(RangeVal::new(start, end, inclusive))));
            }
            Op::For {
                var,
                index: index_var,
                after,
                span,
                ..
            } => match self.pop(span)? {
                Value::Ref {
                    slot,
                    name: owner,
                    path,
                } => {
                    let (len, keys) = match self.value_at(slot, &path) {
                        Some(Value::Array(items)) => (items.len(), None),
                        // `for key, value in &mut m` (v0.51): the body cannot
                        // name the map, so the keys taken here stay its keys.
                        Some(Value::Map(map)) => (
                            map.len(),
                            Some(map.keys().cloned().map(Rc::new).collect::<Vec<_>>()),
                        ),
                        _ => return Err(self.internal(span, "for loop loan was not an array")),
                    };
                    // Copying the keys counts, as copying a set does (v0.40),
                    // and they take memory (v0.79).
                    if let Some(keys) = &keys {
                        self.charge_steps(keys_weight(keys.iter().map(|key| &**key)));
                        let made: u64 = keys.iter().map(|key| budget::key_size(key)).sum();
                        self.budget.add(made);
                    }
                    if len == 0 {
                        self.set_ip(after);
                    } else {
                        self.push_loop(Loop::ForLoan {
                            slot,
                            owner,
                            path,
                            len,
                            index: 0,
                            var,
                            index_var,
                            keys,
                            reads: false,
                        });
                    }
                }
                Value::Array(items) => {
                    if items.is_empty() {
                        self.set_ip(after);
                    } else {
                        self.push_loop(Loop::For {
                            items,
                            index: 0,
                            var,
                            index_var,
                            keys: None,
                            gone: 0,
                        });
                    }
                }
                // A map (v0.33), copied or moved in: its keys, or its keys
                // and values, in key order.
                Value::Map(map) => {
                    if map.is_empty() {
                        self.set_ip(after);
                    } else {
                        let (items, keys) = if index_var.is_some() {
                            let keys: Vec<Value> = map.keys().map(MapKey::to_value).collect();
                            (map.into_values().collect(), Some(keys))
                        } else {
                            (map.keys().map(MapKey::to_value).collect(), None)
                        };
                        // The keys are new values (v0.79).
                        if self.budget.on {
                            let made: u64 = keys
                                .iter()
                                .flatten()
                                .map(|key: &Value| budget::size(key))
                                .sum();
                            self.budget.add(made);
                        }
                        self.push_loop(Loop::For {
                            items,
                            index: 0,
                            var,
                            index_var,
                            keys,
                            gone: 0,
                        });
                    }
                }
                // A set (v0.38), copied or moved in: its values in order.
                Value::Set(set) => {
                    if set.is_empty() {
                        self.set_ip(after);
                    } else {
                        let items = set.iter().map(MapKey::to_value).collect();
                        self.push_loop(Loop::For {
                            items,
                            index: 0,
                            var,
                            index_var,
                            keys: None,
                            gone: 0,
                        });
                    }
                }
                // A `range` value (v0.58), with its step.
                Value::Range(range) => match range.last() {
                    None => self.set_ip(after),
                    Some(last) => self.push_loop(Loop::Range {
                        current: range.start,
                        last,
                        step: range.step,
                        var,
                    }),
                },
                _ => return Err(self.internal(span, "for loop value was not an array")),
            },
            Op::ForNext { body } => {
                let frame = self.frames.last_mut().expect("frame");
                let done = match self.loops.last_mut() {
                    Some(Loop::For { items, index, .. }) => {
                        *index += 1;
                        *index >= items.len()
                    }
                    Some(Loop::ForLoan { len, index, .. }) => {
                        *index += 1;
                        *index >= *len
                    }
                    Some(Loop::Range {
                        current,
                        last,
                        step,
                        ..
                    }) => match current.checked_add(*step) {
                        // Never past `last`, so this always adds.
                        Some(next) if *current != *last => {
                            *current = next;
                            false
                        }
                        _ => true,
                    },
                    _ => {
                        return Err(
                            self.internal(Span::point(1, 1), "for continuation without a for")
                        )
                    }
                };
                if done {
                    self.pop_loop();
                } else {
                    frame.ip = body;
                }
            }
            Op::BindIter { span } => {
                let (var, item, position) = match self.loops.last() {
                    Some(Loop::For {
                        items,
                        index,
                        var,
                        index_var,
                        keys,
                        ..
                    }) => (
                        *var,
                        items[*index].clone(),
                        index_var.map(|var| {
                            let position = match keys {
                                Some(keys) => keys[*index].clone(),
                                None => Value::Int(*index as i64),
                            };
                            (var, position)
                        }),
                    ),
                    Some(Loop::ForLoan {
                        slot,
                        owner,
                        path,
                        index,
                        var,
                        index_var,
                        keys,
                        ..
                    }) => {
                        let mut path = path.clone();
                        // A map's value is lent by its key, which the
                        // first name gets as a copy (v0.51).
                        let position = match keys {
                            Some(keys) => {
                                path.push(RefStep::Key(Rc::clone(&keys[*index])));
                                keys[*index].to_value()
                            }
                            None => {
                                path.push(RefStep::At(*index));
                                Value::Int(*index as i64)
                            }
                        };
                        (
                            *var,
                            Value::Ref {
                                slot: *slot,
                                name: Rc::clone(owner),
                                path,
                            },
                            index_var.map(|var| (var, position)),
                        )
                    }
                    Some(Loop::Range { current, var, .. }) => (*var, Value::Int(*current), None),
                    _ => return Err(self.internal(span, "missing for binding")),
                };
                self.charge(&item);
                // `for i, x in xs` (v0.28): the position first.
                if let Some((index_var, position)) = position {
                    self.charge(&position);
                    self.bind(index_var, position, false);
                }
                self.bind(var, item, false);
            }
            Op::Assert { eq, ref text, span } => self.assert(eq, text, span)?,
            Op::FuncRef { ref name, span } => {
                let Some(closure) = self.func_values.get(name) else {
                    return Err(self.internal(span, "a function value names an unknown function"));
                };
                self.stack.push(Value::Func(Rc::clone(closure)));
            }
            Op::MakeClosure { lambda, count } => {
                let mut captured = Vec::with_capacity(count);
                for _ in 0..count {
                    captured.push(self.pop(Span::point(1, 1))?);
                }
                captured.reverse();
                self.stack.push(Value::Func(Rc::new(Closure {
                    counted: std::cell::Cell::new(0),
                    func: self.lambda_base + lambda,
                    captured,
                    name: None,
                })));
            }
            Op::CallValue { argc, span } => {
                let mut args = Vec::with_capacity(argc);
                for _ in 0..argc {
                    args.push(self.pop(span)?);
                }
                args.reverse();
                let Value::Func(closure) = self.pop(span)? else {
                    return Err(self.internal(span, "called a value that is not a function"));
                };
                // Each call binds its own copy of the captured values.
                let mut values = closure.captured.clone();
                for value in &values {
                    self.charge(value);
                }
                values.extend(args);
                self.enter_function(closure.func, values, span, || {
                    closure.name.clone().unwrap_or_else(|| "a closure".into())
                })?;
            }
            Op::Fail { span, message } => return Err(self.internal(span, message)),
            Op::ContractBegin(ref clause) => self.checking.push(Rc::clone(clause)),
            Op::ContractCheck(ref clause) => {
                let holds = self.pop_bool(clause.span)?;
                self.checking.pop();
                if !holds {
                    // An invariant that a decoded value breaks (v0.77) is
                    // the `Err` of the decode: the data was wrong, not
                    // the program.
                    if matches!(
                        self.frames.last().and_then(|frame| frame.kind.as_deref()),
                        Some(FrameKind::Decoded(_))
                    ) {
                        return self.decoded_broken(clause);
                    }
                    let diag = self.contract_broken(clause);
                    self.audit_contract_failed(clause, diag.span)?;
                    return Err(diag);
                }
                if let Some(audit) = self.audit.as_mut() {
                    audit.passed(clause.span, clause.kind.word(), &clause.owner, &clause.text);
                }
            }
            Op::Snapshot { var, into } => {
                let at = Span::point(1, 1);
                let kept = self.slots.get(self.slot_of(var));
                let Some(value) = kept.and_then(|slot| slot.value.clone()) else {
                    return Err(self.internal(at, "a contract kept a moved parameter"));
                };
                self.charge(&value);
                self.bind(into, value, false);
            }
            Op::ContractDone { slot } => self.contract_done(slot)?,
        }
        Ok(())
    }

    fn call(&mut self, name: &str, argc: usize, span: Span) -> Rt<()> {
        let Some(&func_index) = self.names.get(name) else {
            return Err(self.internal(span, "call to an unknown function"));
        };
        let mut args = Vec::with_capacity(argc);
        for _ in 0..argc {
            args.push(self.pop(span)?);
        }
        args.reverse();
        self.enter_function(func_index, args, span, || format!("`{name}`"))
    }

    /// A method of a `dyn` value (v0.56): `Type.method` for the type of the
    /// receiver, or of the value it lends. A struct or variant value knows
    /// its type, and every other value that can implement a trait is one
    /// by its kind.
    fn call_dyn(&mut self, method: &str, argc: usize, span: Span) -> Rt<()> {
        let at = self.stack.len().checked_sub(argc);
        let receiver = match at.and_then(|i| self.stack.get(i)) {
            Some(Value::Ref { slot, path, .. }) => self.value_at(*slot, path),
            other => other,
        };
        let owner = match receiver {
            Some(Value::Struct { shape, .. }) if !shape.owner.is_empty() => shape.owner.as_str(),
            Some(Value::Int(_)) => "int",
            Some(Value::Float(_)) => "float",
            Some(Value::Str(_)) => "string",
            Some(Value::Bool(_)) => "bool",
            Some(Value::Money(_)) => "money",
            Some(Value::Date(_)) => "date",
            _ => return Err(self.internal(span, "a `dyn` method called on a value of no type")),
        };
        let name = method_key(owner, method);
        self.call(&name, argc, span)
    }

    /// Push a frame for `funcs[func_index]` with its parameters bound to
    /// `args`. `label` names the callee in the recursion-limit message.
    fn enter_function(
        &mut self,
        func_index: usize,
        args: Vec<Value>,
        span: Span,
        label: impl FnOnce() -> String,
    ) -> Rt<()> {
        let call_depth = self.frames.len() - 1;
        if call_depth >= self.limit as usize {
            return Err(self.diag(
                ErrorId::RecursionLimit,
                span,
                format!(
                    "recursion limit of {} calls exceeded while calling {}",
                    self.limit,
                    label()
                ),
                Some(
                    "Reduce recursion, or rewrite the function with `repeat`. This limit is a heap-frame cap on the interpreter, not a language rule. Set SARFAR_RECURSION_LIMIT to change it.".into(),
                ),
            ));
        }
        let funcs: &'a [CompiledFn] = self.funcs;
        let Some(func) = funcs.get(func_index) else {
            return Err(self.internal(span, "call to an unknown function"));
        };
        if func.params.len() != args.len() {
            return Err(self.internal(span, "call arity did not match the function"));
        }
        self.push_frame(Frame {
            func: func_index,
            ip: 0,
            scope_base: self.scopes.len(),
            base: self.slots.len(),
            stack_base: self.stack.len(),
            loops: Loops::at(self.loops.len()),
            call_span: Some(span),
            kind: None,
            again: 0,
        });
        self.push_scope();
        for (param, value) in func.params.iter().zip(args) {
            self.bind(*param, value, false);
        }
        Ok(())
    }

    /// Which `return` a broken `ensures` points at, when the one at `span`
    /// runs (v0.74). The method the compiler writes for a default method an
    /// `impl` leaves out (v0.29) only passes on what the default returned:
    /// then it is that one's.
    #[inline(always)]
    fn note_return(&mut self, span: Span) -> Span {
        let span = match self.returned {
            Some(real) if crate::prelude::in_prelude(span.start.line) => real,
            _ => span,
        };
        self.returned = Some(span);
        span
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
        let frame = self.pop_frame().expect("frame");
        let span = self.note_return(span);
        // The function's `ensures` clauses (v0.74) take the frame's place:
        // the value goes back to the caller once they hold.
        let funcs: &'a [CompiledFn] = self.funcs;
        if let Some(ensures) = &funcs[frame.func].ensures {
            let (checked, wrap) = match value {
                Value::Struct { shape, mut fields }
                    if ensures.of_result && shape.name == "Result.Ok" =>
                {
                    match fields.pop() {
                        Some(inner) => (Some(inner), Some(shape)),
                        None => return Err(self.internal(span, "`Result.Ok` without a value")),
                    }
                }
                // An `Err` says nothing a clause could check.
                value if ensures.of_result => {
                    self.truncate_scopes(frame.scope_base);
                    self.stack.truncate(frame.stack_base);
                    self.stack.push(value);
                    return Ok(());
                }
                value => (Some(value), None),
            };
            let mut bound = Vec::with_capacity(ensures.kept.len() + 1);
            if let Some(checked) = checked {
                bound.push(checked);
            }
            for var in &ensures.kept {
                let kept = self
                    .slots
                    .get_mut(var.slot(frame.base))
                    .and_then(|slot| slot.value.take());
                let Some(kept) = kept else {
                    return Err(self.internal(span, "a contract lost a parameter it kept"));
                };
                bound.push(kept);
            }
            let checker = ensures.checker;
            self.truncate_scopes(frame.scope_base);
            self.stack.truncate(frame.stack_base);
            self.push_frame(Frame {
                func: checker,
                ip: 0,
                scope_base: self.scopes.len(),
                base: self.slots.len(),
                stack_base: self.stack.len(),
                loops: Loops::at(self.loops.len()),
                call_span: Some(span),
                kind: Some(Box::new(FrameKind::Ensures(wrap))),
                again: 0,
            });
            self.push_scope();
            for (param, value) in funcs[checker].params.iter().zip(bound) {
                self.bind(*param, value, false);
            }
            return Ok(());
        }
        self.truncate_scopes(frame.scope_base);
        self.stack.truncate(frame.stack_base);
        self.stack.push(value);
        Ok(())
    }

    /// Check the invariants of `built`, a struct value just made by the
    /// literal at `span` (v0.74): a frame that binds each field the
    /// clauses name to a loan of that field, and hands the value back.
    fn check_built(&mut self, invariant: &Invariant, built: Value, span: Span) -> Rt<()> {
        self.contract_frame(invariant.func, FrameKind::Built, span)?;
        self.bind(invariant.this, built, false);
        let slot = self.slot_of(invariant.this);
        self.bind_fields(invariant, slot, crate::contracts::SELF_SLOT, &[], span)
    }

    /// After an assignment to the place `resolved` inside `owner`: check
    /// the invariants of every struct the place is inside, the innermost
    /// first (v0.74). `own` is how many steps of `resolved` the statement
    /// wrote itself, after the steps of the loan `var` holds, if it is one.
    fn check_assigned(
        &mut self,
        var: Var,
        slot: usize,
        owner: &str,
        resolved: &[RefStep],
        own: usize,
        span: Span,
    ) -> Rt<()> {
        let base = resolved.len() - own;
        let mut inside = Vec::new();
        for at in 0..resolved.len() {
            if let Some(Value::Struct { shape, .. }) = self.value_at(slot, &resolved[..at]) {
                if let Some(invariant) = self.invariants.get(&shape.name) {
                    inside.push((at, invariant));
                }
            }
        }
        let itself = self.slot_of(var) == slot;
        // The frame pushed last runs first.
        for (at, invariant) in inside {
            // What to write instead, when the struct is the variable itself.
            let whole = (at == base).then(|| {
                let name = self.name_of(var);
                if base == 0 && itself {
                    name.to_string()
                } else {
                    format!("clone({name})")
                }
            });
            self.contract_frame(invariant.func, FrameKind::Assigned(whole), span)?;
            self.bind(invariant.this, Value::Bool(true), false);
            self.bind_fields(invariant, slot, owner, &resolved[..at], span)?;
        }
        Ok(())
    }

    /// Push a frame that runs the hidden function `func` to check a
    /// contract at `span`.
    fn contract_frame(&mut self, func: usize, kind: FrameKind, span: Span) -> Rt<()> {
        if self.frames.len() > self.limit as usize {
            return Err(self.diag(
                ErrorId::RecursionLimit,
                span,
                format!(
                    "recursion limit of {} calls exceeded while checking an invariant",
                    self.limit
                ),
                Some("An invariant that builds a value of its own struct checks itself without end. Compare the fields without building one. Set SARFAR_RECURSION_LIMIT to change the limit.".into()),
            ));
        }
        self.push_frame(Frame {
            func,
            ip: 0,
            scope_base: self.scopes.len(),
            base: self.slots.len(),
            stack_base: self.stack.len(),
            loops: Loops::at(self.loops.len()),
            call_span: Some(span),
            kind: Some(Box::new(kind)),
            again: 0,
        });
        self.push_scope();
        Ok(())
    }

    /// Bind each field an invariant names, in the innermost scope, to a
    /// loan of that field of the struct at `path` inside `owner`.
    fn bind_fields(
        &mut self,
        invariant: &Invariant,
        slot: usize,
        owner: &str,
        path: &[RefStep],
        span: Span,
    ) -> Rt<()> {
        let Some(Value::Struct { shape, .. }) = self.value_at(slot, path) else {
            return Err(self.internal(
                span,
                "an invariant was checked on a value that is not a struct",
            ));
        };
        let shape = shape.clone();
        let owner: Name = Rc::new(owner.to_string());
        for (field, var) in &invariant.fields {
            let at = self.field_slot(&shape, field, span)?;
            let mut path = Steps::from(path);
            path.push(RefStep::At(at));
            let lent = Value::Ref {
                slot,
                name: Rc::clone(&owner),
                path,
            };
            self.budget.add(budget::extra(&lent));
            self.bind(*var, lent, false);
        }
        Ok(())
    }

    /// The end of a frame that checked a contract (v0.74): every clause
    /// held, so the value in `slot` goes where the frame's kind says.
    fn contract_done(&mut self, slot: Var) -> Rt<()> {
        let at = Span::point(1, 1);
        let frame = self.pop_frame().expect("frame");
        let value = self
            .slots
            .get_mut(slot.slot(frame.base))
            .and_then(|found| found.value.take());
        self.truncate_scopes(frame.scope_base);
        self.stack.truncate(frame.stack_base);
        let Some(value) = value else {
            return Err(self.internal(at, "a contract lost the value it checked"));
        };
        match frame.kind.map(|kind| *kind) {
            Some(FrameKind::Ensures(Some(shape))) => {
                self.budget.add(record::places(1));
                self.stack.push(Value::Struct {
                    shape,
                    fields: Fields(vec![value]),
                });
            }
            Some(FrameKind::Ensures(None) | FrameKind::Built) => self.stack.push(value),
            Some(FrameKind::Assigned(_)) => {}
            // The next struct of the decoded value, or the value itself.
            Some(FrameKind::Decoded(decoding)) => return self.check_next(*decoding),
            None => return Err(self.internal(at, "a contract ended outside its frame")),
        }
        Ok(())
    }

    /// `SFR-E0105`: the clause whose condition was just false. It points
    /// at the code that broke the rule: the call for a `requires`, the
    /// `return` for an `ensures`, the literal or the assignment for an
    /// invariant. The message names the rule, where it is declared, and
    /// the value of each name in it.
    fn contract_broken(&mut self, clause: &Clause) -> Box<Diagnostic> {
        let ended = clause.kind == ContractKind::Ensures && self.returned_nothing(clause.span);
        let frame = self.frames.last().expect("frame");
        let at = self.user_span(frame.call_span.unwrap_or(clause.span));
        let owner = &clause.owner;
        let cond = &clause.cond;
        let (what, fix) = match (frame.kind.as_deref(), clause.kind) {
            (Some(FrameKind::Assigned(whole)), _) => (
                format!("after this assignment the `{owner}` does not meet"),
                match whole {
                    Some(whole) => {
                        let name = whole
                            .strip_prefix("clone(")
                            .and_then(|rest| rest.strip_suffix(')'))
                            .unwrap_or(whole);
                        format!("Assign only what keeps `{cond}` true. To change fields that only hold together, build the new value in one step and assign it whole: `{name} = {owner}(field: value, ..{whole})`. Do not change the rule to make the assignment pass.")
                    }
                    None => format!("Assign only what keeps `{cond}` true. To change fields that only hold together, build a new `{owner}` in one step, with every changed field in one literal, and assign that. Do not change the rule to make the assignment pass."),
                },
            ),
            (_, ContractKind::Invariant) => (
                format!("this `{owner}` does not meet"),
                format!("Build a `{owner}` only from values for which `{cond}` holds: correct the fields given here, or check them first and report an error. Do not change the rule to make the value pass."),
            ),
            // A function declared without `-> type` (v0.72) returns the
            // empty tuple: it ended, at a bare `return` or at its end.
            (_, ContractKind::Ensures) if ended => (
                format!("`{owner}` ended without meeting"),
                format!("Change the body of `{owner}` so that `{cond}` holds whenever it ends, here included. The rule is part of the declaration: do not change it to make the body pass."),
            ),
            (_, ContractKind::Ensures) => (
                format!("`{owner}` returned a value that does not meet"),
                format!("Change the body of `{owner}` so that `{cond}` holds for the value returned here. The rule is part of the declaration: do not change it to make the body pass."),
            ),
            (_, ContractKind::Requires) => (
                format!("this call of `{owner}` does not meet"),
                format!("Call `{owner}` only with arguments for which `{cond}` holds: check them before this call, or correct the code that computes them. Do not change the rule to make the call pass."),
            ),
        };
        let line = self.declared_line(clause, at);
        // The trait by the name it is declared with: the program may
        // reach it through an alias or under another name of a list.
        let inherited = match &clause.inherited {
            Some(from) => format!(", which it inherits from `{}`", declared_name(from)),
            None => String::new(),
        };
        let mut values = Vec::new();
        for name in &clause.names {
            if let Ok(value) = self.lookup_named(name, clause.span) {
                values.push(format!("{name} = {}", debug_short(&value)));
            }
        }
        let shown = if values.is_empty() {
            String::new()
        } else {
            format!(": {}", values.join(", "))
        };
        self.diag(
            ErrorId::ContractBroken,
            at,
            format!(
                "contract broken: {what} `{}` ({line}){inherited}{shown}",
                clause.text
            ),
            Some(fix),
        )
    }

    /// Whether the `ensures` frame being checked holds the empty tuple a
    /// function without a result returns (v0.72).
    fn returned_nothing(&mut self, span: Span) -> bool {
        matches!(
            self.lookup_named(RESULT, span),
            Ok(Value::Struct { shape, fields }) if shape.name.is_empty() && fields.0.is_empty()
        )
    }

    /// Where a clause is declared, for a message about `at`: its line, and
    /// that it is another file's when it is.
    fn declared_line(&self, clause: &Clause, at: Span) -> String {
        let line = crate::sources::local_line(clause.span.start.line);
        if crate::sources::file_index(clause.span.start.line)
            == crate::sources::file_index(at.start.line)
        {
            format!("line {line}")
        } else {
            // An inherited clause is declared with its trait.
            let declared = match &clause.inherited {
                Some(from) => declared_name(from),
                None => clause.owner.as_str(),
            };
            format!("line {line} of the file that declares `{declared}`")
        }
    }

    /// A stop that is not a broken contract, but happened while a clause's
    /// condition ran (v0.74): the message says which clause.
    fn in_contract(&self, mut diag: Diagnostic) -> Diagnostic {
        if let Some(clause) = self.checking.last() {
            let line = self.declared_line(clause, diag.span);
            diag.message = format!(
                "{}, while checking `{}` of `{}` ({line})",
                diag.message, clause.text, clause.owner
            );
        }
        diag
    }

    /// `x?`: push the payload of `Some` / `Ok`; otherwise return the failure
    /// from this function, or stop the program in `main`.
    fn try_op(&mut self, in_main: bool, span: Span) -> Rt<()> {
        let Value::Struct { shape, mut fields } = self.pop(span)? else {
            return Err(self.internal(span, "`?` on a value that is not an enum"));
        };
        match shape.name.as_str() {
            "Option.Some" | "Result.Ok" => {
                let payload = fields
                    .pop()
                    .ok_or_else(|| self.internal(span, "`?` payload missing"))?;
                self.stack.push(payload);
                Ok(())
            }
            "Option.None" | "Result.Err" if in_main => {
                let message = match fields.first() {
                    Some(error) => format!("unhandled error: {}", display_short(error)),
                    None => "unhandled `None`".to_string(),
                };
                Err(self.diag(
                    ErrorId::Unhandled,
                    span,
                    message,
                    Some("Handle the failure with `match` or `unwrap_or` before using the value, or move this code into a function that returns `Option` or `Result`.".into()),
                ))
            }
            "Option.None" | "Result.Err" => {
                self.stack.push(Value::Struct { shape, fields });
                self.ret(span)
            }
            _ => Err(self.internal(span, "`?` on an enum that is not Option or Result")),
        }
    }

    /// `assert` / `assert_eq` (v0.24).
    fn assert(&mut self, eq: bool, text: &str, span: Span) -> Rt<()> {
        let message = if eq {
            let right = self.pop(span)?;
            let left = self.pop(span)?;
            if self.equal(&left, &right, "assert_eq", span)? {
                None
            } else {
                Some(format!(
                    "assertion failed: `{text}` (left: {}, right: {})",
                    debug_short(&left),
                    debug_short(&right)
                ))
            }
        } else if self.pop_bool(span)? {
            None
        } else {
            Some(format!("assertion failed: `{text}`"))
        };
        match message {
            None => {
                self.stack.push(Value::Bool(true));
                Ok(())
            }
            Some(message) => Err(self.diag(
                ErrorId::AssertFailed,
                span,
                message,
                Some("The program checked something that did not hold here. Fix the code under test, or the expectation if that is what is wrong.".into()),
            )),
        }
    }

    fn set_ip(&mut self, ip: usize) {
        self.frames.last_mut().expect("frame").ip = ip;
    }

    fn binary(&self, op: BinOp, left: Value, right: Value, span: Span) -> Rt<Value> {
        // v0.76: a secret is compared with `==` and `!=` only, and enters
        // no arithmetic; the checker refuses the rest, and this is the net.
        // No program is known to reach it: an operator other than `==` and
        // `!=` never takes a type parameter or a `dyn`, so the checker sees
        // every secret operand. It stays as a second line of defence.
        if !matches!(op, BinOp::Eq | BinOp::NotEq)
            && (matches!(left, Value::Secret(_)) || matches!(right, Value::Secret(_)))
        {
            return Err(self.secret_shown(&format!("`{}`", op.symbol()), span));
        }
        match op {
            // v0.46: money on either side of `+`, `-`, or `*`.
            BinOp::Add | BinOp::Sub | BinOp::Mul
                if matches!(left, Value::Money(_)) || matches!(right, Value::Money(_)) =>
            {
                self.money_arith(op, left, right, span)
            }
            BinOp::Add if matches!(left, Value::Str(_)) => match (left, right) {
                (Value::Str(mut text), Value::Str(more)) => {
                    text.push_str(&more);
                    Ok(Value::Str(text))
                }
                _ => Err(self.internal(span, "concatenated a string with a non-string")),
            },
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem
                if matches!(left, Value::Float(_)) =>
            {
                match (left, right) {
                    (Value::Float(l), Value::Float(r)) => {
                        Ok(Value::Float(self.float_arith(op, l, r, span)?))
                    }
                    _ => Err(self.internal(span, "mixed a float with a value that is not one")),
                }
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem
                if matches!(left, Value::Decimal(_)) =>
            {
                match (left, right) {
                    (Value::Decimal(l), Value::Decimal(r)) => {
                        Ok(Value::Decimal(self.decimal_arith(op, l, r, span)?))
                    }
                    _ => Err(self.internal(span, "mixed a decimal with a value that is not one")),
                }
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                let l = self.expect_int(left, span)?;
                let r = self.expect_int(right, span)?;
                Ok(Value::Int(self.arith(op, l, r, span)?))
            }
            BinOp::Eq => Ok(Value::Bool(self.equal(&left, &right, "==", span)?)),
            BinOp::NotEq => Ok(Value::Bool(!self.equal(&left, &right, "!=", span)?)),
            BinOp::Lt | BinOp::LtEq | BinOp::Gt | BinOp::GtEq => {
                let ord = self.values_cmp(&left, &right, op.symbol(), span)?;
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

    /// `==` and everything that compares like it (`contains`, `assert_eq`),
    /// named `what` in a diagnostic.
    fn equal(&self, left: &Value, right: &Value, what: &str, span: Span) -> Rt<bool> {
        values_equal(left, right).map_err(|why| match why {
            Unequal::Kinds => self.internal(span, "compared values of different types"),
            Unequal::Currencies(e) => self.money_error(e, what, span),
        })
    }

    fn values_cmp(
        &self,
        left: &Value,
        right: &Value,
        what: &str,
        span: Span,
    ) -> Rt<std::cmp::Ordering> {
        match (left, right) {
            (Value::Int(a), Value::Int(b)) => Ok(a.cmp(b)),
            (Value::Float(a), Value::Float(b)) => Ok(a.total_cmp(b)),
            (Value::Decimal(a), Value::Decimal(b)) => Ok(a.compare(*b)),
            (Value::Date(a), Value::Date(b)) => Ok(a.cmp(b)),
            (Value::Money(a), Value::Money(b)) => {
                a.compare(*b).map_err(|e| self.money_error(e, what, span))
            }
            (Value::Str(a), Value::Str(b)) => Ok(a.cmp(b)),
            _ => Err(self.internal(span, "ordered comparison of unsupported values")),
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

/// The type each struct and variant shape belongs to (v0.56), whose
/// methods a `dyn` value of it dispatches to.
fn shape_owners(program: &Program) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for item in &program.items {
        match item {
            Item::Struct(s) => {
                out.insert(s.name.clone(), s.name.clone());
            }
            Item::Enum(e) => {
                for v in &e.variants {
                    out.insert(variant_key(&e.name, &v.name), e.name.clone());
                }
            }
            _ => {}
        }
    }
    out
}

/// How each struct and variant shape prints (v0.53): `Circle` and
/// `Shape.Square` for `shapes.Circle` and `shapes.Shape.Square`.
fn shape_displays(program: &Program) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for item in &program.items {
        match item {
            Item::Struct(s) => {
                out.insert(s.name.clone(), declared_name(&s.name).to_string());
            }
            Item::Enum(e) => {
                for v in &e.variants {
                    out.insert(
                        variant_key(&e.name, &v.name),
                        variant_key(declared_name(&e.name), &v.name),
                    );
                }
            }
            _ => {}
        }
    }
    out
}
