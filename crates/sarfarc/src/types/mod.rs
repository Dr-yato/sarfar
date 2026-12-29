//! Dedicated static type pass for SARFAR v0.2.
//!
//! Runs after parsing and before the interpreter, on both `check` and `run`.
//! Every expression is given a type (see [`TypeCheck::expr_types`], postorder).
//! Locals are inferred from `:=`. Function parameters and return types are the
//! annotation boundary. This pass does not execute the program and does not
//! implement ownership or regions. See `docs/types.md`.

use std::collections::HashMap;

use crate::ast::*;

mod approvals;
mod bound_methods;
mod builtins;
mod calls;
mod closures;
mod constants;
mod contracts;
mod currency;
mod dates;
mod db;
mod desugar;
mod division;
mod entry;
mod generics;
mod json;
mod loop_vars;
mod lower;
mod maps;
mod method_values;
mod methods;
mod money;
mod one_field;
mod option_reads;
mod patterns;
mod reborrow;
mod results;
mod secrets;
mod sets;
mod stmts;
mod trait_objects;
mod traits;
mod user_types;
mod values;

/// `ty` with each type parameter that `args` names put in (v0.79, for
/// the review).
pub(crate) fn substitute_params(ty: &Type, args: &HashMap<String, Type>) -> Type {
    if args.is_empty() {
        return ty.clone();
    }
    generics::substitute(ty, args)
}

pub(crate) use builtins::{
    a_number_of, MAX_BASE, MAX_DECIMAL_PLACES, MAX_FLOAT_PLACES, MIN_BASE, ZERO_STEP_FIX,
};

use crate::diagnostics::{
    Diagnostic, ErrorId, MAX_DIAGNOSTICS, MAX_PROGRAM_TYPE_PARTS, MAX_TYPE_PARTS,
};
use crate::run_options::Interface;
use crate::span::Span;
use money::money_fix;

pub(crate) use builtins::{builtin_forms, builtin_signature, is_method_of as builtin_is_method_of};
use std::collections::HashSet;

/// Diagnostics plus the type of every expression, in postorder.
///
/// A node is recorded after its children. Interpolation expressions, call
/// arguments, array elements, and binary operands are children.
pub struct TypeCheck {
    pub diagnostics: Vec<Diagnostic>,
    pub expr_types: Vec<Type>,
    /// Type of each expression node, keyed by that node's span.
    pub types_by_span: HashMap<Span, Type>,
    /// The program the move checker reads (v0.14): method calls rewritten to
    /// plain calls and `impl` functions moved to the top level as `Type.name`.
    /// A trait's methods appear as body-less functions `Trait.method`, which
    /// is what a call through a bound calls.
    pub program: Program,
    /// The program the interpreter runs (v0.23): `program` with every call
    /// through a bound resolved to the implementing type's function, by
    /// specialising each bounded generic function per type it is used with.
    pub lowered: Program,
    /// Where a value whose currency is known only while the program runs
    /// enters a `money[X]` place (v0.75), by the span of the expression:
    /// the interpreter checks the value there (`SFR-E0108`).
    pub currency_checks: crate::currency::CurrencyChecks,
    /// What each call of `from_json`, `to_json`, or `to_json_numbers`
    /// reads or writes (v0.77), by the span of the call: the interpreter
    /// decodes and encodes by this table alone.
    pub json: crate::json::Codecs,
    /// The `@entry` functions (v0.78) whose marks checked, with
    /// what a call of each reads and writes.
    pub entries: Vec<crate::entry::EntrySig>,
}

pub fn check_program(file: &str, source: &str, program: &Program) -> Vec<Diagnostic> {
    typecheck(file, source, program).diagnostics
}

/// The type pass for `sarfar check`, the language server, and navigation.
/// The program needs `main` unless the file is a test file (v0.47): one
/// that declares `test` blocks itself, not only in files it imports.
pub fn typecheck(file: &str, source: &str, program: &Program) -> TypeCheck {
    typecheck_with(file, source, program, MainRule::UnlessTestFile)
}

/// [`typecheck`] for running the program (v0.47), which always needs
/// `main`. For a test file, the fix says how to run its tests through
/// `interface`: `sarfar test`, or the `sarfar_test` tool of `sarfar mcp`.
pub fn typecheck_run(
    file: &str,
    source: &str,
    program: &Program,
    interface: Interface,
) -> TypeCheck {
    typecheck_with(file, source, program, MainRule::Always(interface))
}

/// [`typecheck`] for an editor (v0.54): a file with no `main` that declares
/// items is a library, and needs no `main` either.
pub fn typecheck_editor(file: &str, source: &str, program: &Program) -> TypeCheck {
    typecheck_with(file, source, program, MainRule::UnlessTestFileOrLibrary)
}

/// [`typecheck`] for `sarfar test` (v0.24), where a program made only of
/// declarations and `test` blocks needs no `main`.
pub fn typecheck_tests(file: &str, source: &str, program: &Program) -> TypeCheck {
    typecheck_with(file, source, program, MainRule::Never)
}

/// Whether the file itself (not one it imports) declares a function,
/// struct, enum, trait, `impl` block, or constant (v0.54).
fn declares_items(program: &Program) -> bool {
    program.items.iter().any(|item| {
        let span = match item {
            Item::Function(func) => func.span,
            Item::Struct(decl) => decl.span,
            Item::Enum(decl) => decl.span,
            Item::Trait(decl) => decl.span,
            Item::Impl(block) => block.span,
            Item::Const(decl) => decl.span,
            _ => return false,
        };
        crate::sources::in_main_file(span.start.line)
    })
}

/// When a program needs a `main` block (`SFR-E0013`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MainRule {
    /// Running the program, through this interface.
    Always(Interface),
    /// `sarfar check` (v0.47): unless the file declares tests.
    UnlessTestFile,
    /// Editors (v0.54): unless the file declares tests, or declares a
    /// function, struct, enum, trait, `impl` block, or constant, which
    /// makes it a library another file imports.
    UnlessTestFileOrLibrary,
    /// `sarfar test` (v0.24).
    Never,
}

fn typecheck_with(file: &str, source: &str, program: &Program, main_rule: MainRule) -> TypeCheck {
    let mut cx = Checker {
        file: file.to_string(),
        source: source.to_string(),
        diagnostics: Vec::new(),
        expr_types: Vec::new(),
        types_by_span: HashMap::new(),
        functions: HashMap::new(),
        structs: HashMap::new(),
        enums: HashMap::new(),
        type_params: HashMap::new(),
        type_scope: Vec::new(),
        traits: HashMap::new(),
        trait_impls: HashSet::new(),
        bounds_scope: Vec::new(),
        self_ty: None,
        call_info: HashMap::new(),
        current_ret: None,
        self_methods: HashSet::new(),
        rewrites: HashMap::new(),
        pretyped: HashMap::new(),
        scopes: Vec::new(),
        allow_borrow: false,
        in_test: false,
        param_scope: None,
        loops: 0,
        value_depth: 0,
        tail_ok: false,
        diverged_tail: false,
        main_rule,
        lambdas: std::cell::RefCell::new(Vec::new()),
        lambda_top: false,
        arm_guard: None,
        result_hint: None,
        branch_hint: None,
        unit_patterns: HashSet::new(),
        one_field: HashMap::new(),
        near_fields: Vec::new(),
        const_names: HashSet::new(),
        variant_names: HashSet::new(),
        reborrows: HashSet::new(),
        read_options: HashSet::new(),
        prelude_fns: HashSet::new(),
        consts: HashMap::new(),
        defaults: HashMap::new(),
        in_default: false,
        param_names: HashMap::new(),
        fn_value_types: HashMap::new(),
        loop_vars: HashMap::new(),
        dyn_traits: trait_objects::DynTraits::default(),
        rule_enums: Vec::new(),
        mixed_hint: None,
        let_name: None,
        annotation: None,
        bound_capture: None,
        const_init: None,
        division: division::Division::default(),
        lends: HashSet::new(),
        read_borrows: HashSet::new(),
        lend_arg: false,
        stmt_call: false,
        headers: HashMap::new(),
        current_fn: None,
        prelude_methods: HashSet::new(),
        contract: None,
        inherited: HashMap::new(),
        currency_checks: HashMap::new(),
        json: HashMap::new(),
        struct_rules: HashMap::new(),
        place_hint: None,
        currency_soft: false,
        widening: None,
        pending: (None, None),
        hint_is_soft: false,
        branch_place: None,
        soft_branches: false,
        branch_soft: false,
        secret_display: None,
        entries: Vec::new(),
        type_parts: 0,
        pattern_work: std::cell::Cell::new(0),
        lambda_written: false,
        pattern_work_out: std::cell::Cell::new(false),
    };
    // Default trait methods become functions and forwarders (v0.29).
    let expanded = traits::expand_defaults(program);
    let program = &expanded;
    // Which traits may follow `dyn` (v0.56), before any type is resolved.
    cx.dyn_traits = trait_objects::DynTraits::new(program);
    // A module's own enums named like the prelude's rule enums (v0.73).
    for item in &program.items {
        if let Item::Enum(decl) = item {
            if decl.name.contains('.') && crate::ast::is_rounding_enum(declared_name(&decl.name)) {
                cx.rule_enums.push((
                    declared_name(&decl.name).to_string(),
                    crate::sources::file_index(decl.span.start.line),
                ));
            }
        }
    }
    generics::TOO_LARGE.with(|flag| flag.set(false));
    cx.register(program);
    cx.check_items(program);
    // A substitution refused outside any expression (v0.79) is reported
    // too: its `Error` must never pass silently.
    if generics::TOO_LARGE.with(|flag| flag.replace(false))
        && !cx
            .diagnostics
            .iter()
            .any(|d| d.id == ErrorId::TooDeep.code())
    {
        cx.type_too_large(Span::point(1, 1));
    }
    cx.finish_division_fixes();
    // Hover shows a named function value's own type, even where it lends
    // its argument and so is used at another type (v0.50).
    for (span, ty) in std::mem::take(&mut cx.fn_value_types) {
        cx.types_by_span.insert(span, ty);
    }
    let rewritten = desugar::rewrite_program(
        program,
        &cx.rewrites,
        &cx.unit_patterns,
        &cx.one_field,
        &cx.lends,
        &cx.reborrows,
        &cx.read_options,
        &cx.read_borrows,
    );
    let lowered = cx.lower(&rewritten);
    TypeCheck {
        diagnostics: cx.diagnostics,
        expr_types: cx.expr_types,
        types_by_span: cx.types_by_span,
        program: rewritten,
        lowered,
        currency_checks: cx.currency_checks,
        json: cx.json,
        entries: cx.entries,
    }
}

#[derive(Clone)]
struct FuncSig {
    params: Vec<Type>,
    ret: Type,
    /// `(type parameter, trait)` bounds of a generic function (v0.23).
    bounds: Vec<(String, String)>,
}

/// What lets a type parameter of a call give way to plain `money` for a
/// later argument (v0.75): the parameters of the arguments checked
/// before it, each of which must still fit, and the type parameters that
/// the expected type of the call's result fixed, which never give way,
/// since that type is a declaration.
#[derive(Clone, Default)]
struct Widening {
    earlier: Vec<Type>,
    fixed: HashSet<String>,
}

#[derive(Clone)]
struct Binding {
    ty: Type,
    mutable: bool,
    span: Span,
}

struct Seed {
    name: String,
    ty: Type,
    mutable: bool,
    span: Span,
}

struct Checker {
    file: String,
    source: String,
    diagnostics: Vec<Diagnostic>,
    expr_types: Vec<Type>,
    types_by_span: HashMap<Span, Type>,
    functions: HashMap<String, FuncSig>,
    /// Declared structs: field names and types in declaration order (v0.12).
    structs: HashMap<String, user_types::Fields>,
    /// Declared enums: variants in declaration order, each with its fields (v0.13).
    enums: HashMap<String, Vec<(String, user_types::Fields)>>,
    /// Type parameters of each generic struct and enum (v0.16).
    type_params: HashMap<String, Vec<String>>,
    /// Type parameters visible where a type is being resolved.
    type_scope: Vec<String>,
    /// Declared traits and their method signatures, written with `Self` (v0.23).
    traits: HashMap<String, traits::TraitInfo>,
    /// `(trait, type name)` for every `impl Trait for Type` (v0.23).
    trait_impls: HashSet<(String, String)>,
    /// `(type parameter, trait)` bounds of the function being checked.
    bounds_scope: Vec<(String, String)>,
    /// What `Self` means: the implementing type inside an `impl` (v0.23).
    self_ty: Option<Type>,
    /// Calls that go through a bound or to a bounded function, by call span.
    call_info: HashMap<Span, lower::CallInfo>,
    /// Return type of the function being checked; `None` in `main` (v0.17).
    current_ret: Option<Type>,
    /// `Type.name` keys of `impl` functions that take `self` (v0.14).
    self_methods: HashSet<String>,
    /// Method calls, by call span, as the plain calls they stand for.
    rewrites: HashMap<Span, Expr>,
    /// Receivers already checked, by span, with the type their rewritten
    /// call should see. Consumed by the next `check_expr` of that span, so a
    /// chain of method calls is checked in linear time.
    pretyped: HashMap<Span, Type>,
    scopes: Vec<HashMap<String, Binding>>,
    /// Set right before checking a call argument or a `for` source, the only
    /// places a borrow may appear. `synth` consumes it, so nested expressions
    /// never inherit it.
    allow_borrow: bool,
    /// Inside a `test` block of the program: `expect_approved` and
    /// `expect_denied` stand nowhere else (v0.87).
    in_test: bool,
    /// Scope index holding the current function's parameters. A returned
    /// borrow must root in one of them (`SFR-E0036`).
    param_scope: Option<usize>,
    /// Number of loops around the current statement; `break` / `continue`
    /// need at least one (`SFR-E0038`).
    loops: u32,
    /// Number of `if` / `match` branches used as values around the current
    /// statement (v0.22). `break` / `continue` cannot leave one.
    value_depth: u32,
    /// Set right before checking the last expression of a value branch when
    /// it is itself an `if` / `match`, so that one may have no value of its
    /// own (every branch leaves). `synth` consumes it.
    tail_ok: bool,
    /// Set by a tail `if` / `match` whose every branch leaves the function.
    diverged_tail: bool,
    /// When there is no `main`, whether that is `SFR-E0013`: always for
    /// `run`, never for `sarfar test` (v0.24), and for `check` unless the
    /// file is a test file (v0.47).
    main_rule: MainRule,
    /// Closures being checked, innermost last, with the outer bindings each
    /// one uses (v0.25). A cell because [`Checker::lookup`] records them.
    lambdas: std::cell::RefCell<Vec<closures::LambdaCx>>,
    /// Set right before checking a closure's body: a body without a value
    /// is `SFR-E0015`, as for a function. `check_block_impl` consumes it.
    lambda_top: bool,
    /// Default field values of each struct, by struct name (v0.41).
    defaults: HashMap<String, Vec<(String, Expr)>>,
    /// Checking a default value: a struct literal in it names every field.
    in_default: bool,
    /// What is known of the result type of the closure being inferred,
    /// with type parameters not known yet as `Error` (v0.45). Set right
    /// before checking the body's value or a returned value; `synth`
    /// consumes it, and only a struct or variant literal, or an `if` /
    /// `match` passing it to its branches, uses it: to start its type
    /// arguments, as `Result.Ok(value: n)` learns `E` from `Result[U, E]`.
    result_hint: Option<Type>,
    /// The same for the value of the next branch of an `if` / `match`
    /// whose type no branch has given yet. `check_block_impl` consumes it.
    branch_hint: Option<Type>,
    /// The guard of the `match` arm whose body is checked next (v0.27).
    /// `check_block_impl` consumes it and checks it after the arm's bindings.
    arm_guard: Option<Expr>,
    /// Names after `field:` in a pattern that are unit variants of the
    /// field's enum, by span (v0.31). Desugaring turns them into patterns.
    unit_patterns: HashSet<Span>,
    /// The names in `Some(d)`, a pattern of a variant with one field that
    /// names something else than that field, by span, with the field's name
    /// (v0.81, `one_field.rs`). Desugaring writes `value: d`.
    one_field: HashMap<Span, String>,
    /// Names of that sort in the arm being checked that look like a
    /// mistyped field name.
    near_fields: Vec<one_field::NearField>,
    /// The names of all constants and of all variants, as declared.
    const_names: HashSet<String>,
    variant_names: HashSet<String>,
    /// Names of `&mut` borrows written as the argument that a built-in
    /// takes as `&mut` (v0.81): `push(rows, v)` where `rows` is a
    /// `&mut [T]`. Desugaring writes the `&mut`.
    reborrows: HashSet<Span>,
    /// `Option` and `Result` places that a method taking `self` whole only
    /// copies, by span (v0.81): `l.paid.unwrap_or(zero)`.
    /// Desugaring writes the `clone`.
    read_options: HashSet<Span>,
    /// The prelude's functions in this program (v0.81).
    prelude_fns: HashSet<String>,
    /// Top-level constants and their types (v0.36).
    consts: HashMap<String, Type>,
    /// Parameter names of each `impl` function, by `Type.name` key, for
    /// messages that write a call (v0.50).
    param_names: HashMap<String, Vec<String>>,
    /// The own type of each function or method named as a value, by span,
    /// which hover shows (v0.50).
    fn_value_types: HashMap<Span, Type>,
    /// The names `for` loops bind, by the span that declares them, for the
    /// fixes of writing one (v0.54).
    loop_vars: HashMap<Span, loop_vars::LoopVar>,
    /// Every trait and whether it may follow `dyn` (v0.56).
    dyn_traits: trait_objects::DynTraits,
    /// Enums of a module named like a rule enum of the prelude,
    /// `Rounding`, `Leftover`, `MonthEnd`, or `DayCount`, by that name and
    /// the file that declares them, which they hide the prelude's in
    /// (v0.73).
    rule_enums: Vec<(String, Option<usize>)>,
    /// Set right before checking an element of an array literal against the
    /// type of its first element: that type, and the name the array is
    /// bound to, if any. `check_expr` consumes it, and a mismatch suggests
    /// `[dyn Trait]` when both types implement one (v0.56).
    mixed_hint: Option<(Type, Option<String>)>,
    /// Set right before checking the initializer of `name := ...` without a
    /// type. `synth` consumes it; an array literal passes it to its
    /// elements' `mixed_hint`.
    let_name: Option<String>,
    /// The receiver of the bound method whose closure is checked next
    /// (v0.65). `synth_lambda` consumes it.
    bound_capture: Option<bound_methods::BoundCapture>,
    /// The constant whose value is checked, if any (v0.65): a bound
    /// method or a variant's function in it is `SFR-E0062`.
    const_init: Option<String>,
    /// The `Type.name` keys of the methods the prelude declares (v0.74),
    /// which a program's `impl` may not declare again.
    prelude_methods: HashSet<String>,
    /// The contract clause being checked, if any (v0.74).
    contract: Option<contracts::ContractCx>,
    /// The `impl` methods that inherit the clauses of a trait method
    /// (v0.74), by `Type.name` key. Lowering copies the clauses in.
    inherited: HashMap<String, contracts::Inherited>,
    /// The run-time currency checks found so far (v0.75), by the span of
    /// the expression whose value is checked. See [`currency`].
    currency_checks: crate::currency::CurrencyChecks,
    /// The codec of each JSON call checked so far (v0.77), by the span of
    /// the call. See [`json`].
    json: crate::json::Codecs,
    /// The invariants of each struct, as written (v0.77): a fix that
    /// writes a struct out without a field keeps the rules that do not
    /// name it.
    struct_rules: HashMap<String, Vec<String>>,
    /// Set right before checking an expression whose value goes to a
    /// place a diagnostic can name (v0.75): a parameter, a field, a
    /// local. `check_expr` consumes it, so nested expressions never
    /// inherit it.
    place_hint: Option<currency::Place>,
    /// Set right before checking an expression against a type it is only
    /// compared or joined with (v0.75), the other side of `==`, a later
    /// element of an array literal: a difference in currencies alone is
    /// then left to the caller, and the expression keeps its own type.
    /// `check_expr` consumes it.
    currency_soft: bool,
    /// Set right before checking a call argument against a parameter
    /// that mentions type parameters (v0.75): the parameters of the
    /// arguments checked before it. With them, a type parameter that was
    /// fixed as `money[EUR]` may become plain `money` for an argument
    /// that needs it, when every earlier argument still fits.
    /// `check_against` consumes it.
    widening: Option<Widening>,
    /// What `check_against` hands the check of a value that differs from
    /// its pattern in currencies only (v0.75): the earlier parameters, as
    /// in `widening`, and the place the value goes to. Whatever checks the
    /// value in between takes it and puts it back, so a call inside the
    /// value never sees it.
    pending: (Option<Widening>, Option<currency::Place>),
    /// Set right before a call or a struct literal is typed whose expected
    /// type is only what it is joined or compared with (v0.75), a later
    /// element of an array literal: the type parameters that type gives
    /// are a first guess, not a declaration, and give way like any
    /// other. `synth_call` and `check_fields` consume it.
    hint_is_soft: bool,
    /// The place the value of the `if` or `match` being checked goes to
    /// (v0.75): each branch's value goes there. Set by `check_expr` right
    /// before it synthesizes such an expression, and by `check_branch`
    /// for the block of a branch; `synth` and `check_block_impl` consume
    /// it.
    branch_place: Option<currency::Place>,
    /// Set by a soft `check_expr` right before it synthesizes its
    /// expression: an `if` or a `match` there joins its branches with the
    /// type it is given, as the expression itself is joined. `synth`
    /// consumes it.
    soft_branches: bool,
    /// Set right before checking a branch of an `if` or a `match` whose
    /// branches are joined: the value it ends in is checked softly.
    /// `check_block_impl` consumes it.
    branch_soft: bool,
    /// The type parts held so far for the whole program (v0.79), capped
    /// at [`MAX_PROGRAM_TYPE_PARTS`]; past it every expression's type is
    /// `Error`, reported once.
    type_parts: usize,
    /// The work spent checking the `match` being checked for missing
    /// cases, and whether it ran out (limits; see `patterns.rs`).
    pattern_work: std::cell::Cell<u64>,
    /// Set while the checker types a closure it wrote itself (a bound
    /// method): its rewrite keeps its body (limits).
    lambda_written: bool,
    pattern_work_out: std::cell::Cell<bool>,
    /// Where a local's type is written, `: [dyn Same]` in
    /// `xs: [dyn Same] := []`, while it is resolved (v0.63), so that
    /// `SFR-E0079` can point at the `dyn` type rather than at the name.
    annotation: Option<Span>,
    /// What the fixes of `SFR-E0099` need (v0.71): constants that are
    /// decimal literals, and locals that are only a refused quotient.
    division: division::Division,
    /// Places lent without a written `&` (v0.72), by span: an argument of
    /// type `T` where the parameter is `&T`, and the source of a `for`
    /// loop over a borrow. The rewrite writes the `&`, so the move checker
    /// and the interpreter see the borrow as if it had been written.
    lends: HashSet<Span>,
    /// `&place` arguments of built-ins that only read them (v0.72), by
    /// the span of the borrow: the rewrite drops the `&`, and the move
    /// checker and the interpreter see a read of the place.
    read_borrows: HashSet<Span>,
    /// Set right before checking a call argument (v0.72): a place of type
    /// `T` there is lent where `&T` is expected. `check_expr` consumes it.
    lend_arg: bool,
    /// Set right before checking an expression statement (v0.72), the one
    /// place a call of a function that returns nothing may be written.
    /// `check_expr` consumes it.
    stmt_call: bool,
    /// Each declared function as its declaration starts, by its key:
    /// `post(acct: int, delta: money)`, for the fixes of `SFR-E0101` and
    /// `SFR-E0102` (v0.72).
    headers: HashMap<String, String>,
    /// The key of the function whose body is checked (v0.72).
    current_fn: Option<String>,
    /// Set right before checking an expression whose value is shown as
    /// text if it has the type expected (v0.76): the right side of
    /// `string + x`, the message of `panic`, the text of `write_file`.
    /// A secret there is reported as shown, with `mask` or `redact` in the
    /// fix, not as read. `check_expr` consumes it.
    secret_display: Option<&'static str>,
    /// The `@entry` functions that checked (v0.78), in program
    /// order, with what a call of each decodes and encodes.
    entries: Vec<crate::entry::EntrySig>,
}

/// How many letters lie between two names, when they are few enough for
/// one to be a slip of the other (v0.92).
fn near(name: &str, known: &str) -> Option<usize> {
    let most = match name.len() {
        0..=2 => return None,
        3..=5 => 1,
        _ => 2,
    };
    if name.len().abs_diff(known.len()) > most || name.len() > 64 {
        return None;
    }
    let known: Vec<char> = known.chars().collect();
    let mut row: Vec<usize> = (0..=known.len()).collect();
    for (at, ch) in name.chars().enumerate() {
        let mut before = std::mem::replace(&mut row[0], at + 1);
        for (to, other) in known.iter().enumerate() {
            let changed = before + usize::from(ch != *other);
            before = row[to + 1];
            row[to + 1] = changed.min(before + 1).min(row[to] + 1);
        }
    }
    row.last().copied().filter(|apart| *apart <= most)
}

impl Checker {
    fn register(&mut self, program: &Program) {
        self.register_user_types(program);
        // Default field values (v0.41), of the first struct of each name.
        for item in &program.items {
            if let Item::Struct(decl) = item {
                if !self.defaults.contains_key(&decl.name) {
                    let defaults = decl
                        .fields
                        .iter()
                        .filter_map(|f| f.default.clone().map(|d| (f.name.clone(), d)))
                        .collect();
                    self.defaults.insert(decl.name.clone(), defaults);
                }
            }
        }
        self.register_traits(program);
        // The prelude as it is before a program is added (v0.74): a
        // function of the program named like one of its functions took
        // that one's place in `program`.
        let prelude = crate::prelude::items();
        let mut mains = 0u32;
        let mut first_main: Option<Span> = None;
        let mut test_names: HashMap<&str, Span> = HashMap::new();
        for item in &program.items {
            match item {
                // Checked after functions, below (v0.36).
                Item::Const(_) => {}
                // The code written for a call of an entry (v0.78)
                // is a test no program can name, whatever its own tests
                // are called.
                Item::Test(test) if crate::entry::in_driver(test.name_span.start.line) => {}
                Item::Test(test) => {
                    if let Some(first) = test_names.get(test.name.as_str()) {
                        let line = crate::sources::local_line(first.start.line);
                        self.emit(
                            ErrorId::DuplicateDef,
                            test.name_span,
                            format!(
                                "a test named \"{}\" already exists (line {line})",
                                test.name
                            ),
                            Some(
                                "Give each test its own name, so a failure says which one it was."
                                    .into(),
                            ),
                            None,
                            None,
                        );
                    } else {
                        test_names.insert(&test.name, test.name_span);
                    }
                }
                Item::Main(main) => {
                    mains += 1;
                    if mains == 1 {
                        first_main = Some(main.span);
                    } else {
                        let line = first_main.map(|s| s.start.line).unwrap_or(1);
                        self.emit(
                            ErrorId::DuplicateMain,
                            main.span,
                            format!("duplicate `main` (the first one is on line {line})"),
                            Some("Keep a single `main { ... }` block.".into()),
                            None,
                            None,
                        );
                    }
                }
                Item::Struct(_)
                | Item::Enum(_)
                | Item::Impl(_)
                | Item::Trait(_)
                | Item::Import(_)
                | Item::Allow(_) => {}
                Item::Function(func) => {
                    // The name of a built-in or of a prelude function is
                    // taken (v0.74).
                    self.reserved_function(func, &prelude);
                    if self.functions.contains_key(&func.name) {
                        self.emit(
                            ErrorId::DuplicateDef,
                            func.name_span,
                            format!("function `{}` is already defined", func.name),
                            Some("Rename one of the functions, or remove the duplicate.".into()),
                            None,
                            None,
                        );
                    } else if self.structs.contains_key(&func.name)
                        || self.enums.contains_key(&func.name)
                        || self.traits.contains_key(&func.name)
                    {
                        self.emit(
                            ErrorId::DuplicateDef,
                            func.name_span,
                            format!("`{}` is already defined as a type or trait", func.name),
                            Some("Functions, structs, enums, and traits share one namespace. Rename the function or the type.".into()),
                            None,
                            None,
                        );
                    } else {
                        let names: Vec<String> =
                            func.type_params.iter().map(|(n, _)| n.clone()).collect();
                        let (params, ret) = self.with_type_scope(&names, |cx| {
                            let params = func
                                .params
                                .iter()
                                .map(|p| cx.resolve_type_quiet(&p.ty))
                                .collect();
                            (params, cx.resolve_type_quiet(&func.ret))
                        });
                        let bounds = func
                            .bounds
                            .iter()
                            .map(|b| (b.param.clone(), b.trait_name.clone()))
                            .collect();
                        self.headers.insert(func.name.clone(), header(func));
                        if crate::prelude::in_prelude(func.name_span.start.line) {
                            self.prelude_fns.insert(func.name.clone());
                        }
                        // v0.75: a diagnostic about currencies names the
                        // parameter a value goes to.
                        self.param_names.insert(
                            func.name.clone(),
                            func.params.iter().map(|p| p.name.clone()).collect(),
                        );
                        self.functions.insert(
                            func.name.clone(),
                            FuncSig {
                                params,
                                ret,
                                bounds,
                            },
                        );
                    }
                }
            }
        }
        self.register_impls(program);
        self.register_constants(program);
        self.note_names_that_test();
        // A test file declares tests itself; tests of an imported file do
        // not make the file that imports it one.
        let test_file = test_names
            .values()
            .any(|span| crate::sources::in_main_file(span.start.line));
        let (required, how_to_test) = match self.main_rule {
            MainRule::Always(Interface::Cli) => (true, format!("`sarfar test {}`", self.file)),
            MainRule::Always(Interface::Mcp) => (true, "the `sarfar_test` tool".to_string()),
            MainRule::UnlessTestFile => (!test_file, String::new()),
            MainRule::UnlessTestFileOrLibrary => {
                (!test_file && !declares_items(program), String::new())
            }
            MainRule::Never => (false, String::new()),
        };
        if mains == 0 && required {
            let entry = "an entry block:\nmain {\n    echo(\"hello\")\n}";
            // A file of `@entry` functions (v0.78) is called, not run.
            let called = program.items.iter().find_map(|item| match item {
                Item::Function(f)
                    if f.entry.is_some() && crate::sources::in_main_file(f.span.start.line) =>
                {
                    Some(f.name.clone())
                }
                _ => None,
            });
            let fix = if let Some(name) = called {
                let how = match self.main_rule {
                    MainRule::Always(Interface::Mcp) => {
                        format!("the `sarfar_call` tool with `\"function\": \"{name}\"`")
                    }
                    _ => format!("`sarfar call {} {name} --args '{{...}}'`", self.file),
                };
                format!("This file has `@entry` functions and no `main`: call one with {how}, or add {entry}")
            } else if test_file {
                format!("This file has `test` blocks and no `main`: run its tests with {how_to_test}, or add {entry}")
            } else if declares_items(program) {
                format!("Add {entry}\nor, if other files import this one, check it with them, `sarfar check` in its package, or mark what it gives them `pub`.")
            } else {
                format!("Add {entry}")
            };
            self.emit(
                ErrorId::MissingMain,
                Span::point(1, 1),
                "this file has no `main` block",
                Some(fix),
                None,
                None,
            );
        }
    }

    fn check_items(&mut self, program: &Program) {
        for item in &program.items {
            match item {
                // Default field values are checked once, here (v0.41).
                Item::Struct(decl) => {
                    self.check_struct_defaults(decl);
                    self.check_invariants(decl);
                }
                // A trait method's clauses are checked once, here (v0.74).
                Item::Trait(decl) => self.check_trait_contracts(decl),
                Item::Enum(_) | Item::Import(_) | Item::Const(_) | Item::Allow(_) => {}
                Item::Impl(block) => self.check_impl(block),
                Item::Function(func) => self.check_function(func),
                Item::Main(main) => {
                    let _ = self.check_block(&main.body, None, Vec::new());
                }
                // A test body follows `main`'s rules (v0.24).
                Item::Test(test) => {
                    self.in_test = !crate::entry::in_driver(test.name_span.start.line);
                    let _ = self.check_block(&test.body, None, Vec::new());
                    self.in_test = false;
                }
            }
        }
    }

    fn check_function(&mut self, func: &Function) {
        let names = self.declare_type_params(&func.type_params);
        let saved_bounds = self.bounds_scope.len();
        self.enter_bounds(func);
        self.with_type_scope(&names, |cx| cx.check_function_body(func));
        self.bounds_scope.truncate(saved_bounds);
    }

    fn check_function_body(&mut self, func: &Function) {
        self.scopes.push(HashMap::new());
        let mut resolved = Vec::with_capacity(func.params.len());
        for param in &func.params {
            let nested = if param.ty.is_ref() {
                param.ty.referent().contains_ref()
            } else {
                param.ty.contains_ref()
            };
            if nested {
                self.ref_outside_param(param.span, &param.ty, "inside another type");
            }
            let ty = self.resolve_type(&param.ty, param.span);
            resolved.push(ty.clone());
            self.define(&param.name, ty, false, param.name_span);
        }
        // A function may return `&T` / `&mut T` (v0.6), but not a type that
        // contains a borrow inside it.
        let nested_ret = if func.ret.is_ref() {
            func.ret.referent().contains_ref()
        } else {
            func.ret.contains_ref()
        };
        if nested_ret {
            self.ref_outside_param(func.name_span, &func.ret, "inside a return type");
        }
        self.param_scope = Some(self.scopes.len() - 1);
        let ret = self.resolve_type(&func.ret, func.name_span);
        // What a host may call (v0.78).
        self.check_entry(func, &resolved, &ret);
        // The clauses see the parameters, never the body's locals (v0.74).
        self.check_contracts(func, &ret);
        let outer_ret = self.current_ret.replace(ret.clone());
        let outer_fn = self.current_fn.replace(func.name.clone());
        let returns = self.check_block(&func.body, Some(&ret), Vec::new());
        self.current_fn = outer_fn;
        // A function declared without `-> type` returns nothing (v0.72),
        // also at the end of its body.
        if !returns && !ret.is_nothing() {
            self.emit(
                ErrorId::MissingReturn,
                func.name_span,
                format!(
                    "function `{}` may finish without returning a value",
                    func.name
                ),
                Some(format!(
                    "Add `return <value>` on every path. The return type is `{}`.",
                    func.ret
                )),
                Some(func.ret.to_string()),
                None,
            );
        }
        self.param_scope = None;
        self.current_ret = outer_ret;
        self.scopes.pop();
    }

    fn ref_outside_param(&mut self, span: Span, ty: &Type, place: &str) {
        self.emit(
            ErrorId::RefOutsideParam,
            span,
            format!("reference type `{ty}` is not allowed {place}"),
            Some("Borrow types `&T` and `&mut T` may only be the whole type of a function parameter. Use the owned type, or `clone` the value.".into()),
            Some("parameter type".into()),
            Some(ty.to_string()),
        );
    }

    fn check_expr(&mut self, expr: &Expr, expected: Option<&Type>) -> Type {
        // Past the program's cap on type parts (v0.79), which was reported,
        // no more types are built: the rest of the check costs little.
        if self.type_parts > MAX_PROGRAM_TYPE_PARTS {
            self.mixed_hint = None;
            self.lend_arg = false;
            self.stmt_call = false;
            self.place_hint = None;
            self.currency_soft = false;
            return Type::Error;
        }
        let mixed = self.mixed_hint.take();
        let lend_arg = std::mem::take(&mut self.lend_arg);
        let stmt_call = std::mem::take(&mut self.stmt_call);
        // v0.75: where the value goes, and whether a difference in
        // currencies is the caller's to judge.
        let place = self.place_hint.take();
        let soft = std::mem::take(&mut self.currency_soft);
        let display = self.secret_display.take();
        // A check recorded when this expression was checked before (a
        // receiver, a closure checked again once its types are known) is
        // decided again now. One that a part of this expression with the
        // same span records while it is checked is kept apart below.
        self.currency_checks.remove(&expr.span());
        // A method receiver is checked once, before its call is rewritten;
        // checking the rewritten call reuses that type (see `methods.rs`).
        let actual = match self.pretyped.remove(&expr.span()) {
            Some(ty) => {
                self.result_hint = None;
                ty
            }
            None => {
                self.soft_branches = soft && expected.is_some();
                if matches!(expr, Expr::If { .. } | Expr::Match { .. }) {
                    self.branch_place = place.clone();
                }
                self.synth(expr, expected)
            }
        };
        let actual = self.held_type(expr, actual);
        // A call of a function that returns nothing has no value (v0.72):
        // it is a statement, and anywhere else `SFR-E0101`.
        if actual.is_nothing() {
            if !stmt_call {
                self.no_value(expr);
                self.record_type(expr, &Type::Error);
                return Type::Error;
            }
            self.record_type(expr, &actual);
            return actual;
        }
        let ty = if let Some(exp) = expected {
            if actual != Type::Error && *exp != Type::Error && actual != *exp {
                // A place of type `T` is lent where a parameter wants `&T`
                // (v0.72), as if `&` had been written.
                if lend_arg && self.lends_place(expr, exp, &actual) {
                    self.record_type(expr, &actual);
                    return exp.clone();
                }
                // A value converts to a `dyn` where one is expected (v0.56).
                // The expression keeps its own type, so it is moved or
                // copied as that type; the place it goes has the `dyn`.
                if self.converts(&actual, exp) {
                    self.record_type(expr, &actual);
                    return exp.clone();
                }
                // v0.75: the two differ in currencies at most.
                if actual.has_currency() || exp.has_currency() {
                    if soft && actual.without_currency() == exp.without_currency() {
                        self.record_type(expr, &actual);
                        return actual;
                    }
                    // A place lent where `&T` is wanted is judged as the
                    // loan it becomes.
                    let lent = lend_arg
                        && matches!(exp, Type::Ref(_))
                        && !actual.is_ref()
                        && self.is_lendable(expr);
                    let from = if lent {
                        Type::Ref(Box::new(actual.clone()))
                    } else {
                        actual.clone()
                    };
                    // A part of this expression with its span has a check
                    // of its own: the two cannot both be kept under one
                    // span, so the program is refused, not run unchecked.
                    let inner = self.currency_checks.get(&expr.span()).cloned();
                    let mut failed = false;
                    if self.currency_flow(expr, &from, exp, place, &mut failed) {
                        let both = inner.is_some()
                            && self.currency_checks.get(&expr.span()) != inner.as_ref();
                        if both && !failed {
                            self.currency_checks.remove(&expr.span());
                            self.type_mismatch(expr.span(), exp, &actual);
                            failed = true;
                        }
                        if failed {
                            self.record_type(expr, &Type::Error);
                            return Type::Error;
                        }
                        if lent {
                            self.lends.insert(expr.span());
                        }
                        self.record_type(expr, &actual);
                        return exp.clone();
                    }
                }
                // v0.76: a secret where a plain value is wanted, or the
                // other way round.
                self.secret_display = display;
                let secret = self.secret_mismatch(expr, exp, &actual);
                self.secret_display = None;
                if secret {
                    self.record_type(expr, &Type::Error);
                    return Type::Error;
                }
                let mixed_fix =
                    mixed
                        .filter(|(first, _)| first == exp)
                        .and_then(|(first, name)| {
                            self.mixed_array_fix(&first, &actual, name.as_deref())
                        });
                if let Some(fix) = mixed_fix {
                    self.emit(
                        ErrorId::TypeMismatch,
                        expr.span(),
                        format!("type mismatch: expected `{exp}`, found `{actual}`"),
                        Some(fix),
                        Some(exp.to_string()),
                        Some(actual.to_string()),
                    );
                } else if exp.is_ref()
                    && (actual == *exp.referent() || self.converts(&actual, exp.referent()))
                {
                    self.borrow_hint(expr, exp, &actual);
                } else if !self.dyn_mismatch(expr.span(), exp, &actual) {
                    self.type_mismatch(expr.span(), exp, &actual);
                }
                Type::Error
            } else {
                actual
            }
        } else {
            actual
        };
        self.record_type(expr, &ty);
        ty
    }

    /// The type of `expr`, or `Error` when it has more than
    /// [`MAX_TYPE_PARTS`] parts, when a type its checking would have built
    /// had more (a substitution, a tuple), or when the program's types
    /// together pass [`MAX_PROGRAM_TYPE_PARTS`] (v0.79): all `SFR-E0046`.
    fn held_type(&mut self, expr: &Expr, ty: Type) -> Type {
        if self.type_parts > MAX_PROGRAM_TYPE_PARTS {
            generics::TOO_LARGE.with(|flag| flag.set(false));
            return Type::Error;
        }
        let refused = generics::TOO_LARGE.with(|flag| flag.replace(false));
        let parts = ty.parts_up_to(MAX_TYPE_PARTS);
        if refused || parts > MAX_TYPE_PARTS {
            self.type_too_large(expr.span());
            // What was built to find out counts against the program's cap
            // too, so a program of such lines stops building early.
            self.type_parts += MAX_TYPE_PARTS;
            if self.type_parts > MAX_PROGRAM_TYPE_PARTS {
                self.program_types_too_large(expr.span());
            }
            return Type::Error;
        }
        self.type_parts += parts;
        if self.type_parts > MAX_PROGRAM_TYPE_PARTS {
            self.program_types_too_large(expr.span());
            return Type::Error;
        }
        ty
    }

    /// `SFR-E0046` for a program whose types pass
    /// [`MAX_PROGRAM_TYPE_PARTS`] together (v0.79), once.
    fn program_types_too_large(&mut self, span: Span) {
        {
            self.emit(
                ErrorId::TooDeep,
                span,
                format!(
                    "the types of this program's expressions have more than {MAX_PROGRAM_TYPE_PARTS} parts together"
                ),
                Some("Give large tuple types a struct name, `struct Part { left: Piece, right: Piece }`: a struct's name is one part, however much it holds. The program and its imports may hold 1000000 parts of types together.".to_string()),
                None,
                None,
            );
        }
    }

    /// `SFR-E0046` for a `match` whose check for missing cases ran out of
    /// its budget (limits), when it did: true when reported.
    fn match_too_large(&mut self, span: Span) -> bool {
        if !self.pattern_work_out.replace(false) {
            return false;
        }
        self.emit(
            ErrorId::TooDeep,
            span,
            format!(
                "this `match` is too large to check that it covers every value: it would take more than {} steps",
                patterns::MAX_PATTERN_WORK
            ),
            Some("Match on fewer values at once: match on the first element of the tuple, or on one field, and match the rest inside each arm; or end the match with an `else { ... }` arm, which covers whatever the arms before it do not.".to_string()),
            None,
            None,
        );
        true
    }

    /// `SFR-E0046` for a type of more than [`MAX_TYPE_PARTS`] parts at
    /// `span` (v0.79).
    fn type_too_large(&mut self, span: Span) {
        self.emit(
            ErrorId::TooDeep,
            span,
            format!("the type of this expression has more than {MAX_TYPE_PARTS} parts"),
            Some(format!(
                "Declare a struct for the value and use its name as the type, for example `struct Part {{ left: Piece, right: Piece }}`: a struct's name is one part, however much it holds. A type may have at most {MAX_TYPE_PARTS} parts."
            )),
            None,
            None,
        );
    }

    /// Record the type of `expr` for [`TypeCheck::expr_types`] and
    /// [`TypeCheck::types_by_span`].
    fn record_type(&mut self, expr: &Expr, ty: &Type) {
        if !crate::prelude::in_prelude(expr.span().start.line) {
            self.expr_types.push(ty.clone());
        }
        self.types_by_span.insert(expr.span(), ty.clone());
    }

    fn synth(&mut self, expr: &Expr, expected: Option<&Type>) -> Type {
        let allow_borrow = std::mem::take(&mut self.allow_borrow);
        let tail_ok = std::mem::take(&mut self.tail_ok);
        let hint = std::mem::take(&mut self.result_hint);
        let let_name = self.let_name.take();
        let soft_branches = std::mem::take(&mut self.soft_branches);
        let branch_place = self.branch_place.take();
        match expr {
            Expr::Error { .. } => Type::Error,
            Expr::Int { .. } => Type::Int,
            Expr::Float { .. } => Type::Float,
            Expr::Decimal { .. } => Type::Decimal,
            Expr::Bool { .. } => Type::Bool,
            Expr::Str { parts, .. } => {
                for part in parts {
                    if let StrPart::Expr(inner) = part {
                        let ty = self.check_expr(inner, None);
                        // v0.76: interpolation shows no secret.
                        self.secret_shown(inner, &ty, "interpolation");
                    }
                }
                Type::String
            }
            Expr::Name { name, span } => {
                if let Some(binding) = self.lookup(name) {
                    self.read_local(binding.span);
                    // A borrow reads as the value it points at.
                    return binding.ty.referent().clone();
                }
                // A constant (v0.36): a fresh copy of its value.
                if let Some(ty) = self.consts.get(name).cloned() {
                    self.rewrites.insert(
                        *span,
                        Expr::ConstRef {
                            slot: const_slot(name),
                            span: *span,
                        },
                    );
                    return ty;
                }
                // A declared function is a value of a `fn` type (v0.25).
                if self.functions.contains_key(name) {
                    return self.fn_value(name, *span, expected);
                }
                if self.structs.contains_key(name) || self.enums.contains_key(name) {
                    let (kind, fix) = if self.structs.contains_key(name) {
                        (
                            "struct",
                            format!(
                                "Build one with named fields, for example `{name}(field: value)`."
                            ),
                        )
                    } else {
                        (
                            "enum",
                            format!("Name a variant, for example `{name}.Variant`."),
                        )
                    };
                    let article = if kind == "enum" { "an" } else { "a" };
                    self.emit(
                        ErrorId::UndefinedName,
                        *span,
                        format!("`{name}` is {article} {kind}, not a value"),
                        Some(fix),
                        None,
                        Some(kind.into()),
                    );
                    return Type::Error;
                }
                if let Some(which) = Builtin::from_name(name) {
                    self.builtin_as_value(which, *span, expected);
                    return Type::Error;
                }
                self.undefined(name, *span);
                Type::Error
            }
            // A closure with a type left out takes it from the expected
            // type (v0.45); one with every type written ignores it, and
            // `check_expr` compares the whole type.
            Expr::Lambda {
                params,
                ret,
                body,
                span,
                ..
            } => {
                let mut want = if closures::infers(expr) {
                    self.lambda_want(expected, *span)
                } else {
                    closures::LambdaWant::Nothing
                };
                // v0.75: a closure that is joined with others (a later
                // element of an array literal) takes its parameters from
                // them, and its result from its own body: a currency the
                // others name is theirs, not a place this one's result
                // must fit.
                if let (true, closures::LambdaWant::Fn(fw)) = (soft_branches, &mut want) {
                    if ret.is_none() && fw.ret.as_ref().is_some_and(Type::has_currency) {
                        fw.hint = fw.ret.take();
                    }
                }
                self.synth_lambda(params, ret, body, *span, want)
            }
            Expr::Apply { callee, args, span } => self.synth_apply(callee, args, *span),
            // A `range` value (v0.58). A `for` loop checks the range it is
            // written with itself.
            Expr::Range { start, end, .. } => {
                let _ = self.check_expr(start, Some(&Type::Int));
                let _ = self.check_expr(end, Some(&Type::Int));
                Type::Range
            }
            Expr::FuncRef { name, span } => self.fn_value(name, *span, expected),
            // Only the rewrite of a constant's use creates it.
            Expr::ConstRef { .. } => Type::Error,
            Expr::Unary { op, expr, .. } => match op {
                // `-x` negates an `int`, a `float` (v0.26), a `decimal` (v0.30),
                // or `money` (v0.46).
                UnaryOp::Neg => match self.check_expr(expr, None) {
                    Type::Int => Type::Int,
                    Type::Float => Type::Float,
                    Type::Decimal => Type::Decimal,
                    Type::Money(code) => Type::Money(code),
                    Type::Error => Type::Error,
                    // v0.76.
                    other if self.secret_read(expr, &other, "`-`") => Type::Error,
                    other => {
                        self.type_mismatch_text(
                            expr.span(),
                            "int or float".into(),
                            other.to_string(),
                        );
                        Type::Error
                    }
                },
                UnaryOp::Not => {
                    let ty = self.check_expr(expr, Some(&Type::Bool));
                    if ty == Type::Error {
                        Type::Error
                    } else {
                        Type::Bool
                    }
                }
            },
            Expr::Binary {
                op, left, right, ..
            } => {
                let whole_init = let_name.is_some();
                self.synth_binary(expr, *op, left, right, whole_init)
            }
            // `T.from_json(text)` (v0.77): the built-in, with the type
            // named in the call.
            Expr::Call { callee, args, span }
                if matches!(callee.as_ref(), Expr::Field { field, .. } if field == "from_json")
                    && self.is_from_json(expr) =>
            {
                self.named_from_json(callee, args, *span, expected)
                    .unwrap_or(Type::Error)
            }
            Expr::Call { callee, args, span } => {
                let ret = match self.method_call(callee, args, *span) {
                    None => {
                        self.hint_is_soft = soft_branches;
                        self.synth_call(callee, args, *span, expected)
                    }
                    Some(Err(ty)) => ty,
                    Some(Ok(mut plain)) => {
                        let ret = match &plain {
                            Expr::Call { callee, args, .. } => {
                                self.hint_is_soft = soft_branches;
                                self.synth_call(callee, args, *span, expected)
                            }
                            Expr::Apply { callee, args, .. } => {
                                self.synth_apply(callee, args, *span)
                            }
                            _ => Type::Error,
                        };
                        desugar::hollow(&mut plain, callee);
                        self.rewrites.insert(*span, plain);
                        ret
                    }
                };
                self.hint_is_soft = false;
                // A returned borrow reads as its referent unless it is passed
                // straight on to a borrow parameter or returned again.
                let kept =
                    expected.is_some_and(Type::is_ref) || (allow_borrow && expected.is_none());
                if ret.is_ref() && !kept {
                    ret.referent().clone()
                } else {
                    ret
                }
            }
            Expr::Index { recv, index, .. } => {
                let recv_ty = self.check_expr(recv, None);
                match recv_ty {
                    Type::Array(inner) => {
                        let _ = self.check_expr(index, Some(&Type::Int));
                        *inner
                    }
                    Type::Error => {
                        let _ = self.check_expr(index, Some(&Type::Int));
                        Type::Error
                    }
                    // v0.76: a secret has no elements to read.
                    // A string is not indexed even when plain: its
                    // characters are, `chars(reveal(x))[0]`.
                    Type::Secret(inner) if *inner == Type::String => {
                        let text = crate::pretty::expr_text(recv);
                        self.secret_read_as(
                            recv,
                            &Type::Secret(inner),
                            "indexing",
                            format!("chars(reveal({text}))"),
                        );
                        let _ = self.check_expr(index, Some(&Type::Int));
                        Type::Error
                    }
                    other if self.secret_read(recv, &other, "indexing") => {
                        let _ = self.check_expr(index, Some(&Type::Int));
                        Type::Error
                    }
                    other => {
                        self.emit(
                            ErrorId::NotIndexable,
                            recv.span(),
                            format!("cannot index a value of type `{other}`"),
                            Some("Index an array, for example `[1, 2, 3][0]`.".into()),
                            Some("array".into()),
                            Some(other.to_string()),
                        );
                        let _ = self.check_expr(index, Some(&Type::Int));
                        Type::Error
                    }
                }
            }
            // `Trait.name` without a call (v0.56): not a value.
            Expr::Field {
                recv, field, span, ..
            } if self.trait_path(recv).is_some() => {
                let trait_name = self.trait_path(recv).unwrap_or_default();
                self.trait_method_value(&trait_name, field, *span, expected);
                Type::Error
            }
            // `T.from_json` without a call (v0.77): the built-in is not a
            // value, as under its own name.
            Expr::Field {
                recv, field, span, ..
            } if field == "from_json" && self.json_type_value(recv, *span) => Type::Error,
            // `Type.name` without a call (v0.50): a method or associated
            // function as a value. The receiver is a type, as below.
            Expr::Field {
                recv,
                field,
                field_span,
                span,
            } if self.method_path(recv, field).is_some() => {
                let type_name = self.method_path(recv, field).unwrap_or_default();
                self.synth_method_value(&type_name, field, *field_span, *span, expected)
            }
            // `Enum.Variant`: the receiver is a type, not a value, so it is
            // not checked and gets no recorded type.
            Expr::Field {
                recv,
                field,
                field_span,
                span,
            } if self.enum_path(recv).is_some() => {
                let enum_name = self.enum_path(recv).unwrap_or_default();
                self.synth_unit_variant(
                    &enum_name,
                    recv.span(),
                    field,
                    *field_span,
                    *span,
                    expected,
                )
            }
            Expr::Field {
                recv,
                field,
                field_span,
                span,
            } => {
                let recv_ty = self.check_expr(recv, None);
                if let Expr::Name { name, .. } = recv.as_ref() {
                    if self.enums.contains_key(name) && recv_ty != Type::Error {
                        self.emit(
                            ErrorId::NoSuchField,
                            *field_span,
                            format!("`{name}` here is a local of type `{recv_ty}`, which hides the enum `{name}`"),
                            Some(format!("Rename the local to reach `{name}.{field}`.")),
                            None,
                            Some(recv_ty.to_string()),
                        );
                        return Type::Error;
                    }
                }
                // `p.norm` without a call: a bound method (v0.65).
                if recv_ty != Type::Error {
                    if let Some(ty) =
                        self.bind_method(recv, &recv_ty, field, *field_span, *span, expected)
                    {
                        return ty;
                    }
                }
                // What cannot be bound is `SFR-E0073` (v0.50).
                if self.bound_method_value(recv, &recv_ty, field, *field_span) {
                    return Type::Error;
                }
                // `d.year`: a date has no fields; its parts are read by
                // calls (v0.73).
                if *recv_ty.referent() == Type::Date && dates::takes_a_date_first(field) {
                    self.date_builtin_as_member(recv, field, *field_span);
                    return Type::Error;
                }
                // v0.76: a secret has no fields to read.
                if matches!(recv_ty.referent(), Type::Secret(_))
                    && self.secret_read(recv, recv_ty.referent(), &format!("`.{field}`"))
                {
                    return Type::Error;
                }
                self.field_type(recv_ty.referent(), field, *field_span)
            }
            Expr::Struct {
                enum_name,
                name,
                name_span,
                fields,
                base,
                span,
            } => {
                self.hint_is_soft = soft_branches;
                let ty = self.synth_struct_literal(
                    enum_name.as_ref(),
                    name,
                    *name_span,
                    fields,
                    base.as_deref(),
                    *span,
                    expected.or(hint.as_ref()),
                );
                self.hint_is_soft = false;
                ty
            }
            Expr::Array { elems, span } => {
                self.hint_is_soft = soft_branches;
                let ty = self.synth_array(elems, *span, expected, let_name);
                self.hint_is_soft = false;
                ty
            }
            // `(a, b)` (v0.32): each element against the expected one, if any.
            Expr::Tuple { elems, .. } => {
                let wanted: Option<Vec<Type>> = match expected {
                    Some(Type::Tuple(tys)) if tys.len() == elems.len() => Some(tys.clone()),
                    _ => None,
                };
                let mut tys = Vec::with_capacity(elems.len());
                // The tuple's parts so far (v0.79): past the cap, the
                // rest are checked but no longer kept.
                let mut parts = 1;
                for (i, elem) in elems.iter().enumerate() {
                    let want = wanted.as_ref().map(|w| &w[i]);
                    // v0.75: a tuple that is joined with another keeps
                    // the type of each of its own elements.
                    self.currency_soft = soft_branches && want.is_some();
                    let ty = self.check_expr(elem, want);
                    if parts <= MAX_TYPE_PARTS {
                        parts += ty.parts_up_to(MAX_TYPE_PARTS);
                        tys.push(ty);
                    }
                }
                if parts > MAX_TYPE_PARTS {
                    generics::TOO_LARGE.with(|flag| flag.set(true));
                    Type::Error
                } else if tys.contains(&Type::Error) {
                    Type::Error
                } else {
                    Type::Tuple(tys)
                }
            }
            Expr::If {
                cond,
                then_branch,
                else_branch,
                span,
            } => self.synth_if_expr(
                cond,
                then_branch,
                else_branch,
                *span,
                expected,
                hint,
                tail_ok,
                soft_branches,
                branch_place,
            ),
            Expr::Match {
                subject,
                arms,
                else_arm,
                span,
            } => self.synth_match_expr(
                subject,
                arms,
                else_arm,
                *span,
                expected,
                hint,
                tail_ok,
                soft_branches,
                branch_place,
            ),
            Expr::Try { expr, span } => self.synth_try(expr, *span, expected),
            Expr::MapLit { entries, span } => {
                self.hint_is_soft = soft_branches;
                let ty = self.synth_map_literal(entries, *span, expected);
                self.hint_is_soft = false;
                ty
            }
            Expr::SetLit { elems, span } => self.synth_set_literal(elems, *span, expected),
            Expr::TempRef { expr, .. } => match self.check_expr(expr, None) {
                Type::Error => Type::Error,
                ty => Type::Ref(Box::new(ty)),
            },
            Expr::Clone { expr, .. } => self.check_expr(expr, expected.map(Type::referent)),
            Expr::Borrow {
                mutable,
                expr: inner,
                span,
            } => self.synth_borrow(*mutable, inner, *span, allow_borrow),
        }
    }

    fn synth_array(
        &mut self,
        elems: &[Expr],
        span: Span,
        expected: Option<&Type>,
        binding: Option<String>,
    ) -> Type {
        // v0.75: an array that is itself joined with another (an element
        // of an array of arrays, an argument a type parameter is learned
        // from) joins its elements with the type it is given, which is
        // not a declaration.
        let soft = std::mem::take(&mut self.hint_is_soft);
        if elems.is_empty() {
            return match expected {
                Some(Type::Array(inner)) => Type::Array(inner.clone()),
                Some(Type::Error) => Type::Error,
                Some(other) => {
                    self.type_mismatch_text(span, other.to_string(), "empty array".to_string());
                    Type::Error
                }
                None => {
                    self.emit(
                        ErrorId::EmptyArray,
                        span,
                        "empty array has no element type",
                        Some(
                            "Add a type on the binding, for example `xs: [int] := []`, or include at least one element.".into(),
                        ),
                        Some("[element]".into()),
                        None,
                    );
                    Type::Error
                }
            };
        }
        let expected_elem = match expected {
            Some(Type::Array(inner)) => Some(inner.as_ref().clone()),
            _ => None,
        };
        let from_first = expected_elem.is_none();
        let joined = from_first || soft;
        let mut elem_ty = expected_elem;
        for elem in elems {
            // Elements after the first are checked against its type; when
            // they differ, the fix may suggest a `dyn` (v0.56).
            if from_first {
                self.mixed_hint = elem_ty.clone().map(|ty| (ty, binding.clone()));
            }
            // v0.75: an element after the first is joined with those
            // before it, so amounts in two currencies make a `[money]`.
            if let (true, Some(so_far)) = (joined, &elem_ty) {
                elem_ty = Some(self.check_joined(elem, &so_far.clone()));
                continue;
            }
            let ty = self.check_expr(elem, elem_ty.as_ref());
            if elem_ty.is_none() && ty != Type::Error {
                elem_ty = Some(ty);
            }
        }
        match elem_ty {
            Some(ty) => Type::Array(Box::new(ty)),
            None => Type::Error,
        }
    }

    /// `whole_init` is true when `expr` is the whole initializer of a
    /// `:=` (v0.71: for the fix of a refused decimal division).
    fn synth_binary(
        &mut self,
        expr: &Expr,
        op: BinOp,
        left: &Expr,
        right: &Expr,
        whole_init: bool,
    ) -> Type {
        // v0.73: the span of the whole expression, parentheses included.
        let span = expr.span();
        match op {
            // `string + string` concatenates (v0.15); the left operand decides.
            BinOp::Add => {
                let l = self.check_expr(left, None);
                let want = match l {
                    Type::String => Type::String,
                    Type::Float => Type::Float,
                    Type::Decimal => Type::Decimal,
                    Type::Money(code) => return self.money_operand(op, left, right, span, code),
                    Type::Date => return self.date_operand(op, left, right, span),
                    // An operand reported already says nothing about the
                    // other one: its type is not `int`, it is unknown.
                    Type::Error => {
                        let _ = self.check_expr(right, None);
                        return Type::Error;
                    }
                    Type::Int => Type::Int,
                    // v0.76: no arithmetic on a secret.
                    other @ Type::Secret(_) => {
                        let r = self.check_expr(right, None);
                        self.secret_operands(expr, op, left, right, &other, &r);
                        return Type::Error;
                    }
                    other => {
                        self.emit(
                            ErrorId::TypeMismatch,
                            left.span(),
                            format!("`+` adds two numbers of one type or joins two `string`s, found `{other}`"),
                            Some(
                                "Convert the value first, for example with `to_string(...)`."
                                    .into(),
                            ),
                            Some("int, float, or string".into()),
                            Some(other.to_string()),
                        );
                        let _ = self.check_expr(right, None);
                        return Type::Error;
                    }
                };
                // v0.76: `"text" + secret` would show it.
                if want == Type::String {
                    self.secret_display = Some("`+`");
                }
                let r = self.right_operand(op, left, &want, right, span);
                self.secret_display = None;
                if l == Type::Error || r == Type::Error {
                    Type::Error
                } else {
                    want
                }
            }
            // Two `int`s or two `float`s (v0.26); the left operand decides.
            BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                let l = self.check_expr(left, None);
                let want = match l {
                    Type::Float => Type::Float,
                    Type::Decimal => Type::Decimal,
                    Type::Money(code) => return self.money_operand(op, left, right, span, code),
                    Type::Date => return self.date_operand(op, left, right, span),
                    // An operand reported already says nothing about the
                    // other one: its type is not `int`, it is unknown.
                    Type::Error => {
                        let _ = self.check_expr(right, None);
                        return Type::Error;
                    }
                    Type::Int => Type::Int,
                    // v0.76: no arithmetic on a secret.
                    other @ Type::Secret(_) => {
                        let r = self.check_expr(right, None);
                        self.secret_operands(expr, op, left, right, &other, &r);
                        return Type::Error;
                    }
                    other => {
                        self.type_mismatch_text(
                            left.span(),
                            "int or float".into(),
                            other.to_string(),
                        );
                        let _ = self.check_expr(right, None);
                        return Type::Error;
                    }
                };
                // `3 * price` scales money (v0.46). `0.5d * price` would
                // round without saying how (v0.70).
                if op == BinOp::Mul && matches!(l, Type::Int | Type::Decimal) {
                    let r = self.check_expr(right, None);
                    if r.is_money() {
                        if l == Type::Decimal {
                            return self.unrounded_product(left, right, left, span);
                        }
                        // `3 * price` is in the currency of `price`.
                        return r;
                    }
                    let r = self.numeric_right(op, left, &want, right, r, span);
                    // v0.71: a product may hold a refused quotient.
                    if l == Type::Decimal && r == Type::Decimal {
                        self.decimal_product(expr, whole_init);
                    }
                    return if l == Type::Error || r == Type::Error {
                        Type::Error
                    } else {
                        want
                    };
                }
                let r = self.right_operand(op, left, &want, right, span);
                // v0.71: a decimal quotient must be exact, or say how it
                // rounds.
                if op == BinOp::Div && l == Type::Decimal && r == Type::Decimal {
                    self.decimal_quotient(expr, left, right, whole_init);
                }
                if l == Type::Error || r == Type::Error {
                    Type::Error
                } else {
                    want
                }
            }
            BinOp::And | BinOp::Or => {
                let l = self.check_expr(left, Some(&Type::Bool));
                let r = self.check_expr(right, Some(&Type::Bool));
                if l == Type::Error || r == Type::Error {
                    Type::Error
                } else {
                    Type::Bool
                }
            }
            BinOp::Eq | BinOp::NotEq => {
                let l = self.check_expr(left, None);
                // An empty `[]` or `{}` takes its type from the other side.
                let empty = matches!(right, Expr::Array { elems, .. } if elems.is_empty())
                    || matches!(right, Expr::MapLit { entries, .. } if entries.is_empty());
                let hint = (empty && l != Type::Error).then(|| l.clone());
                let r = self.check_expr(right, hint.as_ref());
                if l == Type::Error || r == Type::Error {
                    return Type::Error;
                }
                let symbol = format!("`{}`", op.symbol());
                if self.reject_fn_compare(left.span().merge(right.span()), &l, &symbol) {
                    return Type::Error;
                }
                // v0.76: two secrets of one type compare; a secret and a
                // plain value do not.
                if l != r && self.secret_compared(op, left, right, &l, &r) {
                    return Type::Error;
                }
                // v0.75: two values that differ in currencies at most are
                // compared while the program runs (`SFR-E0070`), unless
                // their types name two currencies.
                match self.comparable(&l, &r) {
                    Ok(true) => return Type::Bool,
                    Ok(false) => {}
                    Err(codes) => {
                        let (lt, sym) = (crate::pretty::operand_text(left), op.symbol());
                        self.currencies_mixed(sym, span, right, codes, |conv| {
                            format!("{lt} {sym} {conv}")
                        });
                        return Type::Error;
                    }
                }
                if l != r {
                    // v0.73: a date beside its text.
                    let fix = match (&l, &r) {
                        (Type::Date, Type::String) => format!(
                            "Compare the date's text: `to_string({}) {} {}`, or make a date from the text with `parse_date(s)` and compare two dates.",
                            crate::pretty::expr_text(left),
                            op.symbol(),
                            crate::pretty::operand_text(right)
                        ),
                        (Type::String, Type::Date) => format!(
                            "Compare the date's text: `{} {} to_string({})`, or make a date from the text with `parse_date(s)` and compare two dates.",
                            crate::pretty::operand_text(left),
                            op.symbol(),
                            crate::pretty::expr_text(right)
                        ),
                        _ => "Compare two values of the same type.".to_string(),
                    };
                    self.emit(
                        ErrorId::TypeMismatch,
                        left.span().merge(right.span()),
                        format!("cannot compare `{l}` with `{r}` using `{}`", op.symbol()),
                        Some(fix),
                        Some(l.to_string()),
                        Some(r.to_string()),
                    );
                    return Type::Error;
                }
                Type::Bool
            }
            BinOp::Lt | BinOp::LtEq | BinOp::Gt | BinOp::GtEq => {
                let l = self.check_expr(left, None);
                let r = self.check_expr(right, None);
                if l == Type::Error || r == Type::Error {
                    return Type::Error;
                }
                // v0.76: an order would tell about a secret's content.
                let what = format!("`{}`", op.symbol());
                if matches!(l, Type::Secret(_)) || matches!(r, Type::Secret(_)) {
                    self.secret_operands(expr, op, left, right, &l, &r);
                    return Type::Error;
                }
                if self.secret_read(left, &l, &what) || self.secret_read(right, &r, &what) {
                    return Type::Error;
                }
                // v0.75: money in one currency; the types may name it.
                if let (Type::Money(a), Type::Money(b)) = (&l, &r) {
                    if let Err(codes) = Self::one_currency(*a, *b) {
                        let (lt, sym) = (crate::pretty::operand_text(left), op.symbol());
                        self.currencies_mixed(sym, span, right, codes, |conv| {
                            format!("{lt} {sym} {conv}")
                        });
                        return Type::Error;
                    }
                    return Type::Bool;
                }
                let ok = l == r
                    && matches!(
                        l,
                        Type::Int | Type::Float | Type::Decimal | Type::Date | Type::String
                    );
                if !ok {
                    let fix = dates::date_comparison_fix(op, left, right, &l, &r).unwrap_or_else(|| {
                        "Compare two values of one of those types. Convert with `to_float(n)` or `to_int(x)` first.".into()
                    });
                    self.emit(
                        ErrorId::TypeMismatch,
                        left.span().merge(right.span()),
                        format!("ordered comparison expects two `int`, `float`, `decimal`, `money`, `date`, or `string` values, found `{l}` and `{r}`"),
                        Some(fix),
                        Some("int, float, or string".into()),
                        Some(format!("{l} and {r}")),
                    );
                    return Type::Error;
                }
                Type::Bool
            }
        }
    }

    /// The right operand of an arithmetic operator, which must have the
    /// left one's type `want`. One `int` and one `float` get their own
    /// message, which converts the `int` side, since that is almost always
    /// what was meant (v0.26).
    fn right_operand(
        &mut self,
        op: BinOp,
        left: &Expr,
        want: &Type,
        right: &Expr,
        span: Span,
    ) -> Type {
        if !matches!(want, Type::Int | Type::Float | Type::Decimal) {
            return self.check_expr(right, Some(want));
        }
        let r = self.check_expr(right, None);
        self.numeric_right(op, left, want, right, r, span)
    }

    /// [`Self::right_operand`] once the right operand's type `r` is known.
    fn numeric_right(
        &mut self,
        op: BinOp,
        left: &Expr,
        want: &Type,
        right: &Expr,
        r: Type,
        span: Span,
    ) -> Type {
        // v0.73: a number and a date name the date built-in to call.
        if r == Type::Date {
            let l = self.types_by_span.get(&left.span()).cloned();
            if l.as_ref().is_some_and(|l| *l != Type::Error) {
                self.date_on_right(op, left, right, want, span);
            }
            return Type::Error;
        }
        let convert = |ty: &Type| match ty {
            Type::Decimal => "to_decimal",
            _ => "to_float",
        };
        let fix = match (want, &r) {
            (Type::Int, Type::Float | Type::Decimal) => format!(
                "Convert the `int` side: `{}({}) {} {}`.",
                convert(&r),
                crate::pretty::expr_text(left),
                op.symbol(),
                crate::pretty::operand_text(right)
            ),
            (Type::Float | Type::Decimal, Type::Int) => format!(
                "Convert the `int` side: `{} {} {}({})`.",
                crate::pretty::operand_text(left),
                op.symbol(),
                convert(want),
                crate::pretty::expr_text(right)
            ),
            // v0.30: neither converts to the other on its own.
            (Type::Float, Type::Decimal) | (Type::Decimal, Type::Float) => "A `float` and a `decimal` do not mix. Write the float as a decimal literal, such as `1.5d`, or convert the decimal with `to_float(...)`.".to_string(),
            // v0.46: a number is not money until it has a currency.
            (_, Type::Money(_)) => money_fix(op, left, want, right),
            _ if r == *want || r == Type::Error => return r,
            _ => {
                self.type_mismatch(right.span(), want, &r);
                return Type::Error;
            }
        };
        self.emit(
            ErrorId::TypeMismatch,
            left.span().merge(right.span()),
            format!(
                "`{}` takes two `int`s, two `float`s, or two `decimal`s, found `{want}` and `{r}`",
                op.symbol()
            ),
            Some(fix),
            Some(want.to_string()),
            Some(r.to_string()),
        );
        Type::Error
    }

    fn define(&mut self, name: &str, ty: Type, mutable: bool, span: Span) {
        if name.is_empty() {
            return;
        }
        // No binding takes the name of a JSON built-in (v0.77): the call
        // `from_json(text)` is the built-in in every function. The name
        // is bound all the same, so the one error stands alone.
        let _ = self.reserved_json_name(
            name,
            span,
            "a local, a parameter, or a name a pattern or a loop binds",
        );
        if let Some(prev) = self.scopes.last().and_then(|s| s.get(name).map(|b| b.span)) {
            self.emit(
                ErrorId::DuplicateDef,
                span,
                format!(
                    "`{name}` is already defined in this scope (earlier definition at line {})",
                    crate::sources::local_line(prev.start.line)
                ),
                Some("Rename one of the bindings, or remove the duplicate.".into()),
                None,
                None,
            );
            return;
        }
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), Binding { ty, mutable, span });
        }
    }

    /// The binding `name` refers to. Inside a closure, a binding from
    /// outside it is recorded as a capture and reads as immutable (v0.25).
    /// The binding `name` reads, without noting a capture: for the fixes
    /// of `SFR-E0099` (v0.71), which only look.
    fn lookup_quiet(&self, name: &str) -> Option<&Binding> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name))
    }

    fn lookup(&self, name: &str) -> Option<Binding> {
        for (depth, scope) in self.scopes.iter().enumerate().rev() {
            if let Some(binding) = scope.get(name) {
                let mut binding = binding.clone();
                if self.note_capture(name, depth, &binding.ty) {
                    binding.mutable = false;
                }
                return Some(binding);
            }
        }
        None
    }

    /// A call of a function that nobody declares (v0.92): what to call in
    /// its place, where that is known.
    fn undefined_function(&mut self, name: &str, span: Span) {
        if contracts::hidden_name(name).is_some() {
            return self.undefined(name, span);
        }
        // The names are not compared for an error that is not told.
        if self.diagnostics.len() >= MAX_DIAGNOSTICS {
            return;
        }
        let fix = match name {
            "println" | "printf" | "puts" => "Write `echo(value)`, which ends the line, or `print(text)`, which does not.".to_string(),
            "format" | "sprintf" | "fmt" => "Write the values into the text, `\"{name}: {amount}\"`; `pad_start`, `to_fixed`, and `group_digits` give them a form.".to_string(),
            "str" | "String" | "repr" => "Write `to_string(value)`, or the value into a text, `\"{value}\"`.".to_string(),
            "append" | "add" | "push_back" => "Write `push(&mut items, value)`, or `items.push(value)`.".to_string(),
            "find_by" | "find_first" | "first" | "find_index" | "index_of" => "Write `position(&items, fn(item) { ... })`, the place of the first item for which the closure is true, as an `Option[int]`; in a text, `find(text, part)`.".to_string(),
            "today" | "now" | "current_date" | "time" => "A program has no clock, so that a run can be repeated: take the day as a parameter, `on: date`, or ask a database for it, `select current_date`.".to_string(),
            "sleep" | "random" | "rand" | "uuid" => format!("A program has no `{name}`, so that a run can be repeated: take the value as a parameter."),
            _ => {
                let theirs = self.functions.keys().cloned();
                let near = theirs
                    .chain(Builtin::all().map(|which| which.name().to_string()))
                    // Not a method, nor what has no name in a program.
                    .filter(|known| known.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
                    .filter_map(|known| {
                        // Of two that are as near, the program's own.
                        let own = self.functions.contains_key(&known)
                            && !self.prelude_fns.contains(&known);
                        Some(((near(name, &known)?, !own), known))
                    })
                    .min();
                match near {
                    Some((_, near)) => format!("Did you mean `{near}`? If not, declare a function `{name}`, or import the file that does."),
                    None => format!("Declare a function `{name}`, or import the file that does. docs/grammar.md lists the built-in functions."),
                }
            }
        };
        self.emit(
            ErrorId::UndefinedName,
            span,
            format!("undefined name `{name}`: no function of that name is declared or built in"),
            Some(fix),
            None,
            None,
        );
    }

    fn undefined(&mut self, name: &str, span: Span) {
        if self.result_outside_ensures(name, span) {
            return;
        }
        // A name of the program that imports this module (v0.74).
        if let Some(bare) = contracts::hidden_name(name) {
            self.emit(
                ErrorId::UndefinedName,
                span,
                format!("undefined name `{bare}` in this file"),
                Some(contracts::hidden_fix(bare)),
                None,
                None,
            );
            return;
        }
        self.emit(
            ErrorId::UndefinedName,
            span,
            format!("undefined name `{name}`"),
            Some(format!(
                "Bind `{name}` before using it, for example `{name} := ...`."
            )),
            None,
            None,
        );
    }

    fn type_mismatch(&mut self, span: Span, expected: &Type, actual: &Type) {
        if *expected == Type::Error || *actual == Type::Error {
            return;
        }
        self.type_mismatch_text(span, expected.to_string(), actual.to_string());
    }

    fn type_mismatch_text(&mut self, span: Span, expected: String, actual: String) {
        // v0.75: `money[EUR]` beside a number reads as `money` does.
        let plain = |ty: &str| {
            if ty.starts_with("money[") {
                "money"
            } else {
                ty
            }
            .to_string()
        };
        let (expected_kind, actual_kind) = (plain(&expected), plain(&actual));
        // `int` and `float` never convert on their own (v0.26): say how.
        let fix = match (expected_kind.as_str(), actual_kind.as_str()) {
            ("float", "int") => {
                "Convert it with `to_float(...)`, or write a float literal such as `1.0`."
                    .to_string()
            }
            ("int", "float") => {
                "Convert it with `to_int(...)`, which drops the fraction, or `to_int(round(...))`."
                    .to_string()
            }
            ("decimal", "int") => "Convert it with `to_decimal(...)`, or write a decimal literal such as `1d`.".to_string(),
            ("decimal", "float") => "Write a decimal literal such as `1.5d`. A `float` does not convert to a `decimal`, since it is not exact.".to_string(),
            ("money", "decimal" | "int" | "float") => "Build money from a decimal amount and a currency code, for example `money(19.99d, \"USD\")`.".to_string(),
            ("decimal", "money") => "Take the amount of money with `amount(m)`.".to_string(),
            // v0.73.
            ("date", "string") => "Make a date from text with `parse_date(s)`, which returns a `Result[date, string]` for text that is not a date, or write the date as `date(2026, 12, 15)`.".to_string(),
            ("string", "date") => "Write the date as text with `to_string(d)`, which gives `2026-12-15`.".to_string(),
            ("date", "int") => "Make a date with `date(year, month, day)`, for example `date(2026, 12, 15)`.".to_string(),
            ("int", "date") => "Read a part of the date with `year(d)`, `month(d)`, or `day(d)`; count days with `days_between(a, b)`.".to_string(),
            _ => format!("Change the value so it has type `{expected}`."),
        };
        self.emit(
            ErrorId::TypeMismatch,
            span,
            format!("type mismatch: expected `{expected}`, found `{actual}`"),
            Some(fix),
            Some(expected),
            Some(actual),
        );
    }

    /// Whether `expr`, of type `actual`, is a place that is lent where the
    /// shared borrow `expected` is wanted (v0.72), and if so records the
    /// loan. A place is what `&` may be written on: a local, a parameter,
    /// or a constant, with any fields and indexes after it. `&mut` is
    /// never implicit, a temporary is not a place, and a range's fields
    /// are not places (`SFR-E0032` for `&r.start`).
    fn lends_place(&mut self, expr: &Expr, expected: &Type, actual: &Type) -> bool {
        let Type::Ref(inner) = expected else {
            return false;
        };
        if actual != inner.as_ref() && !self.converts(actual, inner) {
            return false;
        }
        if !self.is_lendable(expr) {
            return false;
        }
        self.lends.insert(expr.span());
        true
    }

    /// A place a shared borrow may be taken of without writing `&`
    /// (v0.72): the rules of [`Self::synth_borrow`] for `&place`.
    fn is_lendable(&self, expr: &Expr) -> bool {
        let Some((root, _, _)) = place_parts(expr) else {
            return false;
        };
        if self.lookup(root).is_none() && !self.consts.contains_key(root) {
            return false;
        }
        if let Expr::Field { recv, .. } = expr {
            let of_range = self
                .types_by_span
                .get(&recv.span())
                .is_some_and(|ty| *ty.referent() == Type::Range);
            if of_range {
                return false;
            }
        }
        true
    }

    /// Whether `expr` is a place that starts from a borrow (v0.72): a `&T`
    /// or `&mut T` parameter, a borrow local, or the variable of a
    /// borrowing loop, with any fields and indexes after it. Nothing can
    /// be moved out of such a place, so a `for` loop over it borrows.
    fn rooted_in_borrow(&self, expr: &Expr) -> bool {
        place_parts(expr)
            .and_then(|(root, _, _)| self.lookup(root))
            .is_some_and(|binding| binding.ty.is_ref())
    }

    /// `SFR-E0101` (v0.72): the value of a call of a function that
    /// returns nothing is used.
    fn no_value(&mut self, expr: &Expr) {
        let (name, key) = match self.plain(expr) {
            Expr::Call { callee, .. } => match callee.as_ref() {
                Expr::Name { name, .. } => (name.clone(), Some(name.clone())),
                _ => (crate::pretty::expr_text(callee), None),
            },
            _ => ("this function".to_string(), None),
        };
        let shown = if key.is_some() {
            format!("`{name}`")
        } else {
            name
        };
        self.emit(
            ErrorId::NoValue,
            expr.span(),
            format!("{shown} returns nothing, so this call has no value"),
            Some(self.returns_nothing_fix(key.as_deref())),
            Some("a value".into()),
            Some("nothing".into()),
        );
    }

    /// The fix of `SFR-E0101`: the declaration to change, when it is known.
    fn returns_nothing_fix(&self, key: Option<&str>) -> String {
        let declared = match key.and_then(|key| self.headers.get(key)) {
            Some(header) => format!(
                "`{header} -> int {{ ... }}` with the type it should return in place of `int`"
            ),
            None => "`-> type` after its parameters".to_string(),
        };
        format!("A function declared without `-> type` returns nothing, so its call is a statement on a line of its own. To use a result, declare one, {declared}, and `return` a value on every path.")
    }

    fn emit(
        &mut self,
        id: ErrorId,
        span: Span,
        message: impl Into<String>,
        suggestion: Option<String>,
        expected: Option<String>,
        actual: Option<String>,
    ) {
        if self.diagnostics.len() >= MAX_DIAGNOSTICS {
            return;
        }
        // v0.76: whatever rule finds a type it cannot use, a value that
        // holds a secret is reported as one, so its id and fix say what to
        // write instead. The checks with the expression at hand
        // (`secrets.rs`) give the exact replacement; this is the net for
        // any other.
        let (id, message, suggestion) = match (&actual, &expected) {
            (Some(found), wanted)
                if matches!(
                    id,
                    ErrorId::TypeMismatch
                        | ErrorId::NotIndexable
                        | ErrorId::NoSuchField
                        | ErrorId::MatchPattern
                        | ErrorId::ConditionNotBool
                        | ErrorId::RepeatNotInt
                ) && secrets::is_a_secret(found)
                    && !wanted.as_deref().is_some_and(secrets::names_secret) =>
            {
                let message: String = message.into();
                let fix = secrets::fix_at(&self.source, span, found, &message);
                (
                    ErrorId::SecretShown,
                    format!("a secret value cannot be used here: {message}"),
                    Some(fix),
                )
            }
            _ => (id, message.into(), suggestion),
        };
        self.diagnostics.push(
            Diagnostic::new(&self.file, &self.source, id, span, message, suggestion)
                .with_types(expected, actual),
        );
    }
}

/// A function as its declaration starts, without the result:
/// `post(acct: int, delta: money)`, or `note[T: Show](x: &T)` (v0.72).
pub(crate) fn header(func: &Function) -> String {
    let params: Vec<String> = func
        .params
        .iter()
        .map(|p| format!("{}: {}", p.name, p.ty))
        .collect();
    format!(
        "{}{}({})",
        declared_name(&func.name),
        crate::pretty::bounded_type_params(&func.type_params, &func.bounds),
        params.join(", ")
    )
}
