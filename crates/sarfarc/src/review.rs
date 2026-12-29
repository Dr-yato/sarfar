//! What a reviewer reads before running agent-written code (v0.79): the
//! `review` object of `sarfar check --strict --output json` and of the
//! `sarfar_check` tool with `"strict": true`. One object lists the
//! capabilities the program declares, every contract and invariant with its
//! clauses, every place a `Rounding`, `Leftover`, `MonthEnd`, or `DayCount`
//! is chosen, every call of `amount` (where money is unwrapped into a
//! `decimal`), and the limits a strict run applies. `docs/audit.md`
//! documents the schema.
//!
//! Since the second-model review of v0.79 it also lists every doorway of
//! exact arithmetic: where a `money` or `decimal` value leaves it (into a
//! text, a float, or an int) and where money or a decimal is made from
//! something that is not a literal. What the program does on the other
//! side of a doorway is its own arithmetic, which no rule of SARFAR's
//! governs; the audit log shows its lossy steps, and this list shows the
//! doorways, so a reviewer can ask for a reason for each.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::ast::*;
use crate::capabilities::Capability;
use crate::docs::{Doc, Docs, TypeDocs};
use crate::entry::EntrySig;
use crate::json::Shape;
use crate::prelude::in_prelude;
use crate::reach::{Paths, Reach};
use crate::run_options::{RunOptions, DEFAULT_AUDIT_BYTES, DEFAULT_AUDIT_RECORDS};
use crate::sources::{file_index, local_line};
use crate::span::Span;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    /// Always true: a review is what a strict check gives.
    pub strict: bool,
    /// The `@allow` declarations of the file you run.
    pub capabilities: Vec<Capability>,
    /// Functions, methods, trait methods, and structs with clauses, in
    /// source order.
    pub contracts: Vec<ReviewContract>,
    /// The `@entry` functions of the file you run (v0.79): the program's
    /// doors, each with the types a caller's arguments are decoded into
    /// and the clauses a call must meet and the function keeps.
    pub entries: Vec<ReviewEntry>,
    /// Every convention chosen in the program's own files.
    pub choices: Vec<Choice>,
    /// Every call of `amount`, the method form included.
    pub unwraps: Vec<Unwrap>,
    /// Every place a value leaves exact money or decimal arithmetic, or
    /// money or a decimal is made from what is not a literal (v0.79).
    pub doorways: Vec<Doorway>,
    /// Every statement the program can send to a database (v0.86), its SQL
    /// whole: a text of the source, so there is no other. Absent when there
    /// is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub statements: Vec<ReviewStatement>,
    /// Every step that a person has to approve (v0.87), with the text they
    /// are asked, as the source has it. Absent when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub approvals: Vec<ReviewApproval>,
    /// The doc comments (v0.94) of the types that the entries take and give,
    /// their fields and variants: with each entry's own `author_note`, all
    /// the author's words that whoever calls an entry is told. Absent when
    /// there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<ReviewNote>,
    pub limits: ReviewLimits,
}

/// A doc comment that callers are told (v0.94).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewNote {
    /// What it is about: `Payment`, `Payment.iban`, `Status.Open`.
    pub name: String,
    pub file: String,
    pub line: u32,
    pub text: String,
}

/// A call that sends a statement to a database (v0.86).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewStatement {
    /// The name the program calls the database.
    pub database: String,
    pub builtin: String,
    pub sql: String,
    pub file: String,
    pub line: u32,
    pub column: u32,
    /// The declaration it is written in (see [`Unwrap::function`]).
    pub function: String,
}

/// A call of `require_approval` (v0.87).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewApproval {
    /// The literal, with its `{...}`.
    pub text: String,
    /// The names of all values a request lists.
    pub values: Vec<String>,
    pub file: String,
    pub line: u32,
    pub column: u32,
    /// The declaration it is written in (see [`Unwrap::function`]).
    pub function: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Doorway {
    /// `leaves`: a value becomes another representation: a `money` or
    /// `decimal`, or a value whose type holds one anywhere (a list, a
    /// tuple, a struct's field, an `Option`), becomes a text, a float, or
    /// an int (`amount`, `to_string`, an interpolation, `group_digits`,
    /// `to_fixed`, `to_float`, `to_int`); or a `float` becomes a text that
    /// the program can go on with (an interpolation or `to_string`, not
    /// one written straight out by `echo` or `print`). `enters`: money or
    /// a decimal is made from a value that is not a literal (`money` of a
    /// computed amount, `parse_money`, `parse_decimal`, `to_decimal`).
    /// `drops` (v0.79, second review): `%` of two decimals anywhere, and
    /// `%` or `/` of two ints in a declaration that also computes with
    /// money: arithmetic that throws part of a number away without naming
    /// a rounding.
    pub direction: String,
    /// The built-in, `interpolation`, `%`, or `/`.
    pub builtin: String,
    /// What passes (v0.79, second review): `money or decimal` (or a value
    /// that holds one), `float`, `int`, or `any`: a value of a type
    /// parameter or a `dyn` type, which may be either.
    pub value: String,
    pub file: String,
    pub line: u32,
    pub column: u32,
    /// The declaration it is written in (see [`Unwrap::function`]).
    pub function: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewContract {
    /// `function`, `method`, `trait method`, or `struct`.
    pub kind: String,
    /// As a call names it: `vat`, `Account.withdraw`, `Ledger`.
    pub name: String,
    pub file: String,
    pub line: u32,
    pub clauses: Vec<ReviewClause>,
}

/// An `@entry` function in the review (v0.79).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewEntry {
    pub name: String,
    pub file: String,
    pub line: u32,
    /// Each parameter with its type as written.
    pub parameters: Vec<ReviewParameter>,
    /// The result's type as written; `null` for a function without one.
    pub result: Option<String>,
    /// Its `requires` and `ensures` clauses.
    pub clauses: Vec<ReviewClause>,
    /// What a call of it can set off outside the program (v0.94), with the
    /// way to each call that does it.
    #[serde(default)]
    pub reach: Reach,
    /// Its doc comment (v0.94), which whoever may call it is told as the
    /// author's words. Absent without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewParameter {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewClause {
    /// `requires`, `ensures`, or `invariant`.
    pub kind: String,
    /// The clause as the formatter writes it.
    pub text: String,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    /// `Rounding`, `Leftover`, `MonthEnd`, or `DayCount`.
    #[serde(rename = "enum")]
    pub enum_name: String,
    pub variant: String,
    pub file: String,
    pub line: u32,
    pub column: u32,
    /// The declaration it is written in (see [`Unwrap::function`]).
    pub function: String,
    /// False for a call that rounds by the fixed rule of a form that
    /// names none (v0.79): `round_to(d, places)` and `to_fixed(d,
    /// places)` round `HalfUp`, `to_int(d)` rounds `Down`. The place is
    /// the call's.
    pub named: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unwrap {
    /// `amount`.
    pub builtin: String,
    pub file: String,
    pub line: u32,
    pub column: u32,
    /// The declaration the call is written in: a function's name,
    /// `Type.method`, `main`, `test "name"`, `const NAME`, or a struct's
    /// name for a field default.
    pub function: String,
}

/// The limits a strict run with the same options applies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewLimits {
    pub max_steps: u64,
    pub max_memory: u64,
    pub max_output: u64,
    /// The bytes of source a strict run takes (v0.79, second review).
    pub max_source: u64,
    pub audit_max_records: u64,
    pub audit_max_bytes: u64,
    /// The hard limits of the worker process such a run is given, which
    /// the caller that starts workers fills in (`sarfar check --strict`
    /// and `sarfar mcp`); `None` from the library alone, which starts no
    /// process.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hard: Option<HardReviewLimits>,
}

/// The hard limits of a worker process (`docs/security.md`, "Two layers
/// of limits"): bytes of memory, seconds of CPU time and of elapsed
/// time, and bytes of output the starting process passes on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardReviewLimits {
    pub hard_memory: u64,
    pub hard_seconds: u64,
    pub hard_wall_seconds: u64,
    pub hard_output: u64,
}

/// What an entry is besides its declaration (v0.94).
pub(crate) struct Told<'a> {
    pub(crate) paths: Option<&'a Paths>,
    pub(crate) docs: &'a Docs,
    pub(crate) types: &'a TypeDocs,
    /// The entries as the type checker found them, with their types.
    pub(crate) entries: &'a [EntrySig],
}

impl Told<'_> {
    /// What a call of `entry` can set off, with the way to it.
    fn reach(&self, entry: &Function, files: &[String]) -> Reach {
        let sig = self.entries.iter().find(|e| e.name_span == entry.name_span);
        match (self.paths, sig) {
            (Some(paths), Some(sig)) => paths.reach(sig, files).told(),
            _ => Reach::default(),
        }
    }

    /// The names of the types, fields, and variants that the entries take
    /// and give, each once.
    fn names(&self) -> Vec<String> {
        let mut names = Vec::new();
        let own = |e: &&EntrySig| crate::sources::in_main_file(e.name_span.start.line);
        for entry in self.entries.iter().filter(own) {
            let codecs = entry.params.iter().map(|p| &p.codec);
            for codec in codecs.chain(entry.result.as_ref().map(|(_, codec)| codec)) {
                for shape in &codec.shapes {
                    match shape {
                        Shape::Struct(record) => {
                            names.push(record.name.clone());
                            let fields = record.fields.iter();
                            names.extend(fields.map(|f| format!("{}.{}", record.name, f.name)));
                        }
                        Shape::Enum { variants, .. } => {
                            names.extend(variants.first().and_then(|v| v.owner()));
                            names.extend(variants.iter().map(|v| v.name.clone()));
                        }
                        _ => {}
                    }
                }
            }
        }
        let mut seen = HashSet::new();
        names.retain(|name| seen.insert(name.clone()));
        names
    }
}

/// The review of a program that checked. `loaded` is the program as
/// loaded, before the prelude, and `typed` the type checker's rewrite,
/// where every built-in call is a plain call by name; `files` names the
/// program's files in load order.
pub(crate) fn review(
    loaded: &Program,
    typed: &Program,
    types: &HashMap<Span, Type>,
    files: &[String],
    capabilities: Vec<Capability>,
    told: &Told<'_>,
    options: &RunOptions,
) -> Review {
    let place = |span: Span| -> (String, u32) {
        let file = file_index(span.start.line)
            .and_then(|i| files.get(i))
            .cloned()
            .unwrap_or_default();
        (file, local_line(span.start.line))
    };
    let mut contracts = Vec::new();
    let mut add = |kind: &str, name: String, span: Span, clauses: &[Contract]| {
        if clauses.is_empty() || in_prelude(span.start.line) {
            return;
        }
        let (file, line) = place(span);
        contracts.push((
            span,
            ReviewContract {
                kind: kind.to_string(),
                name,
                file,
                line,
                clauses: clauses
                    .iter()
                    .map(|c| ReviewClause {
                        kind: c.kind.word().to_string(),
                        text: c.text(),
                        line: local_line(c.span.start.line),
                    })
                    .collect(),
            },
        ));
    };
    for item in &loaded.items {
        match item {
            Item::Function(f) => add("function", f.name.clone(), f.span, &f.contracts),
            Item::Struct(s) => add("struct", s.name.clone(), s.span, &s.invariants),
            Item::Impl(block) => {
                for m in &block.methods {
                    add(
                        "method",
                        format!("{}.{}", block.type_name, m.name),
                        m.span,
                        &m.contracts,
                    );
                }
            }
            Item::Trait(t) => {
                for m in &t.methods {
                    add(
                        "trait method",
                        format!("{}.{}", t.name, m.name),
                        m.span,
                        &m.contracts,
                    );
                }
            }
            _ => {}
        }
    }
    contracts.sort_by_key(|(span, _)| (span.start.line, span.start.column));
    // The entries of the file you run, the only ones a call reaches.
    let entries: Vec<ReviewEntry> = loaded
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Function(f)
                if f.entry.is_some() && crate::sources::in_main_file(f.span.start.line) =>
            {
                let (file, line) = place(f.span);
                Some(ReviewEntry {
                    name: f.name.clone(),
                    file,
                    line,
                    parameters: f
                        .params
                        .iter()
                        .map(|p| ReviewParameter {
                            name: p.name.clone(),
                            ty: p.ty.to_string(),
                        })
                        .collect(),
                    result: (!f.ret.is_nothing()).then(|| f.ret.to_string()),
                    clauses: f
                        .contracts
                        .iter()
                        .map(|c| ReviewClause {
                            kind: c.kind.word().to_string(),
                            text: c.text(),
                            line: local_line(c.span.start.line),
                        })
                        .collect(),
                    reach: told.reach(f, files),
                    author_note: told.docs.of(f.name_span).map(Doc::told),
                })
            }
            _ => None,
        })
        .collect();
    let mut notes: Vec<(Span, ReviewNote)> = told
        .names()
        .into_iter()
        .filter_map(|name| {
            let doc = told.types.get(&name)?;
            let (file, line) = place(doc.span);
            let text = doc.told();
            Some((
                doc.span,
                ReviewNote {
                    name,
                    file,
                    line,
                    text,
                },
            ))
        })
        .collect();
    notes.sort_by_key(|(span, _)| (span.start.line, span.start.column));

    let mut walker = Walker::new(typed, types);
    walker.program(typed);
    let mut seen = HashSet::new();
    let mut found = walker.found;
    found.retain(|f| !in_prelude(f.span.start.line) && seen.insert((f.span, f.what.clone())));
    found.sort_by_key(|f| (f.span.start.line, f.span.start.column));
    let mut choices = Vec::new();
    let mut unwraps = Vec::new();
    let mut doorways = Vec::new();
    let mut statements = Vec::new();
    let mut approvals = Vec::new();
    for f in found {
        let (file, line) = place(f.span);
        let column = f.span.start.column;
        match f.what {
            Found::Choice(enum_name, variant, named) => choices.push(Choice {
                enum_name,
                variant,
                file,
                line,
                column,
                function: f.within,
                named,
            }),
            Found::Door(direction, builtin, value) => doorways.push(Doorway {
                direction: direction.to_string(),
                builtin: builtin.to_string(),
                value: value.to_string(),
                file,
                line,
                column,
                function: f.within,
            }),
            Found::Statement(database, builtin, sql) => statements.push(ReviewStatement {
                database,
                builtin: builtin.to_string(),
                sql,
                file,
                line,
                column,
                function: f.within,
            }),
            Found::Approval(text, values) => approvals.push(ReviewApproval {
                text,
                values,
                file,
                line,
                column,
                function: f.within,
            }),
            Found::Unwrap => unwraps.push(Unwrap {
                builtin: "amount".to_string(),
                file,
                line,
                column,
                function: f.within,
            }),
        }
    }
    let limits = options.with_strict_defaults();
    Review {
        strict: true,
        capabilities,
        contracts: contracts.into_iter().map(|(_, c)| c).collect(),
        entries,
        choices,
        unwraps,
        doorways,
        statements,
        approvals,
        notes: notes.into_iter().map(|(_, note)| note).collect(),
        limits: ReviewLimits {
            max_steps: limits.max_steps.unwrap_or_default(),
            max_memory: limits.max_memory.unwrap_or_default(),
            max_output: limits.max_output.unwrap_or_default(),
            max_source: limits.max_source.unwrap_or_default(),
            audit_max_records: limits
                .audit
                .as_ref()
                .map_or(DEFAULT_AUDIT_RECORDS, |a| a.max_records),
            audit_max_bytes: limits
                .audit
                .as_ref()
                .map_or(DEFAULT_AUDIT_BYTES, |a| a.max_bytes),
            hard: None,
        },
    }
}

/// Whether `variant` is a variant of the prelude's enum `name`.
fn convention(name: &str, variant: &str) -> bool {
    match name {
        "Rounding" => crate::decimal::Rounding::from_name(variant).is_some(),
        "Leftover" => crate::money::Leftover::from_name(variant).is_some(),
        "MonthEnd" => crate::date::MonthEnd::from_name(variant).is_some(),
        "DayCount" => crate::date::DayCount::from_name(variant).is_some(),
        _ => false,
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Found {
    /// The enum, the variant, and whether the program named it.
    Choice(String, String, bool),
    Unwrap,
    /// `leaves`, `enters`, or `drops`, the built-in, and what passes.
    Door(&'static str, &'static str, &'static str),
    /// A statement for a database: its name, the built-in, and the SQL.
    Statement(String, &'static str, String),
    /// A step a person has to approve: the text, and its values' names.
    Approval(String, Vec<String>),
}

/// What a value of a type may carry through a doorway (v0.79, second
/// review).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Carries {
    Nothing,
    Float,
    Exact,
    /// A type parameter or a `dyn` type: anything.
    Any,
}

impl Carries {
    fn name(self) -> &'static str {
        match self {
            Carries::Exact => "money or decimal",
            Carries::Float => "float",
            Carries::Any => "any",
            Carries::Nothing => "",
        }
    }

    /// The more telling of two.
    fn max(self, other: Carries) -> Carries {
        let rank = |c: Carries| match c {
            Carries::Nothing => 0,
            Carries::Float => 1,
            Carries::Any => 2,
            Carries::Exact => 3,
        };
        if rank(other) > rank(self) {
            other
        } else {
            self
        }
    }
}

struct Hit {
    span: Span,
    what: Found,
    within: String,
}

/// Every call of `typed` that sends a statement to a database, with the
/// span of the call, in the order of the source: those of a function nothing
/// calls too.
pub(crate) fn sql_calls(
    typed: &Program,
    types: &HashMap<Span, Type>,
    json: &crate::json::Codecs,
) -> Vec<crate::db::check::Call> {
    let mut walker = Walker::new(typed, types);
    walker.program(typed);
    let mut seen = HashSet::new();
    let mut calls = walker.sql;
    calls.retain(|(at, _)| !in_prelude(at.start.line) && seen.insert(*at));
    calls.sort_by_key(|(at, _)| (at.start.line, at.start.column));
    calls
        .into_iter()
        .map(|(at, mut call)| {
            call.codec = json.get(&at).cloned();
            call
        })
        .collect()
}

struct Walker<'a> {
    types: &'a HashMap<Span, Type>,
    user_fns: HashSet<String>,
    within: String,
    found: Vec<Hit>,
    /// Each struct and enum: its type parameters and the types of all its
    /// fields, to see what a value of it holds.
    decls: HashMap<String, (Vec<String>, Vec<Type>)>,
    /// Whether the declaration being walked computes with money, and the
    /// `%` and `/` of ints found in it so far (v0.79, second review).
    money_here: bool,
    int_drops: Vec<Hit>,
    /// The calls that send a statement, each with its span and no codec yet.
    sql: Vec<(Span, crate::db::check::Call)>,
    /// Set while the text of an interpolation goes straight to `echo` or
    /// `print`: output, not a value the program goes on with.
    output: bool,
}

/// Whether `expr` is a written decimal: `12.50d` or `-12.50d`.
fn decimal_literal(expr: &Expr) -> bool {
    match expr {
        Expr::Decimal { .. } => true,
        Expr::Unary { expr, .. } => matches!(expr.as_ref(), Expr::Decimal { .. }),
        _ => false,
    }
}

/// Each struct and enum of `program`: its type parameters and the types
/// of all its fields (an enum's, of all its variants).
fn declarations(program: &Program) -> HashMap<String, (Vec<String>, Vec<Type>)> {
    let mut decls = HashMap::new();
    for item in &program.items {
        match item {
            Item::Struct(decl) => {
                let params = decl.type_params.iter().map(|(p, _)| p.clone()).collect();
                let fields = decl.fields.iter().map(|f| f.ty.clone()).collect();
                decls.insert(decl.name.clone(), (params, fields));
            }
            Item::Enum(decl) => {
                let params = decl.type_params.iter().map(|(p, _)| p.clone()).collect();
                let fields = decl
                    .variants
                    .iter()
                    .flat_map(|v| v.fields.iter().map(|f| f.ty.clone()))
                    .collect();
                decls.insert(decl.name.clone(), (params, fields));
            }
            _ => {}
        }
    }
    decls
}

impl<'a> Walker<'a> {
    fn new(typed: &Program, types: &'a HashMap<Span, Type>) -> Walker<'a> {
        Walker {
            types,
            user_fns: user_functions(typed),
            within: String::new(),
            found: Vec::new(),
            decls: declarations(typed),
            money_here: false,
            int_drops: Vec::new(),
            sql: Vec::new(),
            output: false,
        }
    }
}

impl Walker<'_> {
    /// The type of `expr`, through any loan.
    fn type_of(&self, expr: &Expr) -> Option<&Type> {
        let mut ty = self.types.get(&expr.span());
        while let Some(Type::Ref(inner) | Type::RefMut(inner)) = ty {
            ty = Some(inner.as_ref());
        }
        ty
    }

    /// Whether `expr` is a `money` or a `decimal`, or a loan of one.
    fn exact(&self, expr: &Expr) -> bool {
        matches!(self.type_of(expr), Some(Type::Money(_) | Type::Decimal))
    }

    /// What a value of `expr`'s type may carry, looking inside lists,
    /// maps, tuples, and the fields of structs and enums (v0.79, second
    /// review): a struct with a `money` field carries money.
    fn carries(&self, expr: &Expr) -> Carries {
        let Some(ty) = self.type_of(expr) else {
            return Carries::Nothing;
        };
        let mut seen = HashSet::new();
        self.carried(ty, &HashMap::new(), &mut seen)
    }

    fn carried(
        &self,
        ty: &Type,
        args: &HashMap<String, Type>,
        seen: &mut HashSet<String>,
    ) -> Carries {
        match ty {
            Type::Money(_) | Type::Decimal => Carries::Exact,
            Type::Float => Carries::Float,
            Type::Param(name) => match args.get(name) {
                Some(arg) => self.carried(arg, &HashMap::new(), seen),
                None => Carries::Any,
            },
            Type::Dyn(_) => Carries::Any,
            Type::Array(inner) | Type::Set(inner) | Type::Ref(inner) | Type::RefMut(inner) => {
                self.carried(inner, args, seen)
            }
            Type::Map(key, value) => self
                .carried(key, args, seen)
                .max(self.carried(value, args, seen)),
            Type::Tuple(elems) => elems
                .iter()
                .fold(Carries::Nothing, |c, e| c.max(self.carried(e, args, seen))),
            // A field's type as written, before the checker resolves it
            // (limits: `struct Inv { net: money }` was read as holding
            // nothing, so `to_string(Inv(net: m))` was no doorway).
            Type::Named(name, _) if name == "money" => Carries::Exact,
            Type::Named(name, given) if name == "Map" || name == "Set" || name == "secret" => given
                .iter()
                .fold(Carries::Nothing, |c, g| c.max(self.carried(g, args, seen))),
            // A declaration's field written with a type parameter's name.
            Type::Named(name, given) if given.is_empty() && args.contains_key(name) => {
                self.carried(&args[name], &HashMap::new(), seen)
            }
            Type::Named(name, given) | Type::Struct(name, given) | Type::Enum(name, given) => {
                let given: Vec<Type> = given.iter().map(|g| written_args(g, args)).collect();
                let key = format!("{name}{given:?}");
                if !seen.insert(key) {
                    return Carries::Nothing;
                }
                let Some((params, fields)) = self.decls.get(name) else {
                    return given
                        .iter()
                        .fold(Carries::Nothing, |c, g| c.max(self.carried(g, args, seen)));
                };
                let inner: HashMap<String, Type> =
                    params.iter().cloned().zip(given.iter().cloned()).collect();
                fields.iter().fold(Carries::Nothing, |c, f| {
                    c.max(self.carried(f, &inner, seen))
                })
            }
            _ => Carries::Nothing,
        }
    }

    /// The doorways and unnamed roundings of a call of `builtin`.
    fn call(&mut self, builtin: Builtin, span: Span, args: &[Expr]) {
        let first_exact = args.first().is_some_and(|a| self.exact(a));
        let first = args.first().map_or(Carries::Nothing, |a| self.carries(a));
        let leaves = match builtin {
            Builtin::Amount => Some(("amount", Carries::Exact)),
            Builtin::ToString | Builtin::GroupDigits if first != Carries::Nothing => {
                Some((builtin.name(), first))
            }
            Builtin::ToFixed if first_exact => Some(("to_fixed", Carries::Exact)),
            // A float rounded to a text (limits): listed as any float made
            // into a text.
            Builtin::ToFixed if first == Carries::Float => Some(("to_fixed", Carries::Float)),
            Builtin::ToFloat if first_exact => Some(("to_float", Carries::Exact)),
            Builtin::ToInt if first_exact => Some(("to_int", Carries::Exact)),
            _ => None,
        };
        if let Some((name, value)) = leaves {
            self.hit(span, Found::Door("leaves", name, value.name()));
        }
        let enters = match builtin {
            Builtin::Money if !args.first().is_some_and(decimal_literal) => Some("money"),
            Builtin::ParseMoney => Some("parse_money"),
            Builtin::ParseDecimal => Some("parse_decimal"),
            Builtin::ToDecimal => Some("to_decimal"),
            _ => None,
        };
        if let Some(name) = enters {
            self.hit(span, Found::Door("enters", name, "money or decimal"));
        }
        // An `int` an amount is multiplied or divided by, or weighted
        // with: a number the program computed on its own terms enters
        // money arithmetic (limits).
        if matches!(
            builtin,
            Builtin::Mul | Builtin::Div | Builtin::Prorate | Builtin::Allocate
        ) && args
            .iter()
            .skip(1)
            .any(|a| matches!(self.type_of(a), Some(Type::Int)) || ints_inside(self.type_of(a)))
        {
            self.hit(span, Found::Door("enters", builtin.name(), "int"));
        }
        // Typed JSON: a conversion between text and values, exact both
        // ways (`json.md`: digits are read and written as they are, and
        // an amount finer than its currency is refused, never rounded).
        // Listed so that a reviewer sees every place data comes in or
        // goes out as text.
        match builtin {
            Builtin::FromJson => self.hit(span, Found::Door("enters", "from_json", "json, exact")),
            Builtin::ToJson | Builtin::ToJsonNumbers => {
                self.hit(span, Found::Door("leaves", builtin.name(), "json, exact"))
            }
            _ => {}
        }
        // Rows and values go between the program and a database, exactly
        // both ways (`databases.md`). Listed for the same reason, and the
        // SQL whole: what the database does with a value is written there.
        if builtin.is_sql() {
            let literal = |arg: &Expr| match arg {
                Expr::Str { parts, .. } => literal_text(parts),
                _ => None,
            };
            if let [database, sql, ..] = args {
                self.hit(
                    span,
                    Found::Statement(
                        literal(database).unwrap_or_default(),
                        builtin.name(),
                        literal(sql).unwrap_or_default(),
                    ),
                );
            }
            if args.len() > 2 {
                self.hit(
                    span,
                    Found::Door("leaves", builtin.name(), "database, exact"),
                );
            }
            if builtin != Builtin::DbExecute {
                self.hit(
                    span,
                    Found::Door("enters", builtin.name(), "database, exact"),
                );
            }
        }
        if builtin == Builtin::RequireApproval {
            let values = approval_values(args).unwrap_or_default();
            let text = args.first().map(crate::pretty::expr_text);
            self.hit(
                span,
                Found::Approval(
                    text.unwrap_or_default(),
                    values.into_iter().map(|(name, _)| name).collect(),
                ),
            );
        }
        let unnamed = match builtin {
            Builtin::RoundTo if args.len() == 2 => Some("HalfUp"),
            Builtin::ToFixed if args.len() == 2 && first_exact => Some("HalfUp"),
            Builtin::ToInt if args.len() == 1 && first_exact => Some("Down"),
            _ => None,
        };
        if let Some(variant) = unnamed {
            self.hit(
                span,
                Found::Choice("Rounding".to_string(), variant.to_string(), false),
            );
        }
    }

    /// A call of a built-in that sends a statement, whose name and SQL the
    /// type checker made sure are literals.
    fn sends(&mut self, which: Builtin, span: Span, args: &[Expr]) {
        let literal = |arg: &Expr| match arg {
            Expr::Str { parts, .. } => literal_text(parts),
            _ => None,
        };
        let [database, sql, values @ ..] = args else {
            return;
        };
        if let (Some(database), Some(text)) = (literal(database), literal(sql)) {
            let call = crate::db::check::Call {
                which,
                database,
                sql: text,
                at: sql.span(),
                values: values
                    .iter()
                    .map(|value| {
                        let ty = self
                            .type_of(value)
                            .map_or(Type::Error, |ty| ty.referent().clone());
                        (value.span(), ty)
                    })
                    .collect(),
                codec: None,
                within: self.within.clone(),
            };
            self.sql.push((span, call));
        }
    }

    fn program(&mut self, program: &Program) {
        for item in &program.items {
            match item {
                Item::Function(func) => {
                    self.begin(func.name.clone());
                    for c in &func.contracts {
                        self.expr(&c.cond);
                    }
                    self.block(&func.body);
                }
                Item::Main(main) => {
                    self.begin("main".to_string());
                    self.block(&main.body);
                }
                Item::Test(test) => {
                    self.begin(format!("test \"{}\"", test.name));
                    self.block(&test.body);
                }
                Item::Const(decl) => {
                    self.begin(format!("const {}", decl.name));
                    self.expr(&decl.init);
                }
                Item::Struct(decl) => {
                    self.begin(decl.name.clone());
                    for field in &decl.fields {
                        if let Some(default) = &field.default {
                            self.expr(default);
                        }
                    }
                    for c in &decl.invariants {
                        self.expr(&c.cond);
                    }
                }
                Item::Impl(block) => {
                    for method in &block.methods {
                        self.begin(format!("{}.{}", block.type_name, method.name));
                        for c in &method.contracts {
                            self.expr(&c.cond);
                        }
                        self.block(&method.body);
                    }
                }
                Item::Trait(decl) => {
                    for method in &decl.methods {
                        self.begin(format!("{}.{}", decl.name, method.name));
                        for c in &method.contracts {
                            self.expr(&c.cond);
                        }
                        if let Some(body) = &method.body {
                            self.block(body);
                        }
                    }
                }
                Item::Enum(_) | Item::Import(_) | Item::Allow(_) => {}
            }
        }
        self.end();
    }

    /// Start the declaration `within`, ending the one before.
    fn begin(&mut self, within: String) {
        self.end();
        self.within = within;
    }

    /// The `%` and `/` of ints of a declaration count when it computes
    /// with money (v0.79, second review).
    fn end(&mut self) {
        let drops = std::mem::take(&mut self.int_drops);
        if std::mem::take(&mut self.money_here) {
            self.found.extend(drops);
        }
    }

    fn hit(&mut self, span: Span, what: Found) {
        self.found.push(Hit {
            span,
            what,
            within: self.within.clone(),
        });
    }

    fn block(&mut self, block: &Block) {
        for stmt in &block.stmts {
            self.stmt(stmt);
        }
    }

    fn stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Echo { value: e, .. } => {
                self.output = matches!(e, Expr::Str { .. });
                self.expr(e);
                self.output = false;
            }
            Stmt::Let { init: e, .. }
            | Stmt::LetTuple { init: e, .. }
            | Stmt::Assign { value: e, .. }
            | Stmt::Return { value: e, .. }
            | Stmt::Expr { expr: e, .. } => self.expr(e),
            Stmt::PlaceAssign { path, value, .. } => {
                for step in path {
                    if let Step::Index(index) = step {
                        self.expr(index);
                    }
                }
                self.expr(value);
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.expr(cond);
                self.block(then_branch);
                match else_branch {
                    Some(ElseBranch::Block(block)) => self.block(block),
                    Some(ElseBranch::If(inner)) => self.stmt(inner),
                    None => {}
                }
            }
            Stmt::Repeat { count: e, body, .. }
            | Stmt::For { iter: e, body, .. }
            | Stmt::While { cond: e, body, .. } => {
                self.expr(e);
                self.block(body);
            }
            Stmt::Block { body, .. } => self.block(body),
            Stmt::Match {
                subject,
                arms,
                else_arm,
                ..
            } => self.arms(subject, arms, else_arm.as_ref()),
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
        }
    }

    fn arms(&mut self, subject: &Expr, arms: &[MatchArm], else_arm: Option<&Block>) {
        self.expr(subject);
        for arm in arms {
            if let Some(guard) = &arm.guard {
                self.expr(guard);
            }
            self.block(&arm.body);
        }
        if let Some(block) = else_arm {
            self.block(block);
        }
    }

    fn expr(&mut self, expr: &Expr) {
        if matches!(self.types.get(&expr.span()), Some(Type::Money(_))) {
            self.money_here = true;
        }
        match expr {
            Expr::Call { callee, args, span } => {
                let target = builtin_target(callee, &self.user_fns);
                if target == Some(Builtin::Amount) {
                    self.hit(callee.span(), Found::Unwrap);
                }
                if let Some(builtin) = target {
                    self.call(builtin, callee.span(), args);
                    if builtin.is_sql() {
                        self.sends(builtin, *span, args);
                    }
                }
                self.expr(callee);
                for (i, arg) in args.iter().enumerate() {
                    // `print("{x}")` writes the text out, as `echo` does.
                    self.output =
                        i == 0 && target == Some(Builtin::Print) && matches!(arg, Expr::Str { .. });
                    self.expr(arg);
                }
                self.output = false;
            }
            Expr::Apply { callee, args, .. } => {
                self.expr(callee);
                for arg in args {
                    self.expr(arg);
                }
            }
            Expr::Str { parts, .. } => {
                let output = std::mem::take(&mut self.output);
                for part in parts {
                    if let StrPart::Expr(e) = part {
                        // A value holding money or a decimal is listed
                        // wherever its text goes; a float only when the
                        // text is not written straight out.
                        let value = self.carries(e);
                        let listed = match value {
                            Carries::Nothing => false,
                            Carries::Float => !output,
                            Carries::Exact | Carries::Any => true,
                        };
                        if listed {
                            self.hit(
                                e.span(),
                                Found::Door("leaves", "interpolation", value.name()),
                            );
                        }
                        self.expr(e);
                    }
                }
            }
            Expr::Field {
                recv, field, span, ..
            } => {
                if let Expr::Name { name, .. } = recv.as_ref() {
                    if convention(name, field) {
                        self.hit(*span, Found::Choice(name.clone(), field.clone(), true));
                    }
                }
                self.expr(recv);
            }
            Expr::Unary { expr: e, .. }
            | Expr::Try { expr: e, .. }
            | Expr::TempRef { expr: e, .. }
            | Expr::Clone { expr: e, .. }
            | Expr::Borrow { expr: e, .. } => self.expr(e),
            // `money * int` and `int * money` (limits): an int the program
            // computed enters money arithmetic.
            Expr::Binary {
                op: BinOp::Mul,
                left,
                right,
                span,
            } if {
                let (l, r) = (self.type_of(left), self.type_of(right));
                matches!(
                    (l, r),
                    (Some(Type::Money(_)), Some(Type::Int))
                        | (Some(Type::Int), Some(Type::Money(_)))
                )
            } =>
            {
                self.hit(*span, Found::Door("enters", "*", "int"));
                self.expr(left);
                self.expr(right);
            }
            Expr::Binary {
                op: op @ (BinOp::Rem | BinOp::Div),
                left,
                right,
                span,
                ..
            } => {
                let both = |t: &Type| {
                    matches!(self.type_of(left), Some(l) if l == t)
                        && matches!(self.type_of(right), Some(r) if r == t)
                };
                if *op == BinOp::Rem && both(&Type::Decimal) {
                    self.hit(*span, Found::Door("drops", "%", "decimal"));
                } else if both(&Type::Int) {
                    let what = Found::Door("drops", op.symbol(), "int");
                    self.int_drops.push(Hit {
                        span: *span,
                        what,
                        within: self.within.clone(),
                    });
                }
                self.expr(left);
                self.expr(right);
            }
            Expr::Binary { left, right, .. }
            | Expr::Index {
                recv: left,
                index: right,
                ..
            }
            | Expr::Range {
                start: left,
                end: right,
                ..
            } => {
                self.expr(left);
                self.expr(right);
            }
            Expr::Array { elems, .. } | Expr::Tuple { elems, .. } | Expr::SetLit { elems, .. } => {
                for e in elems {
                    self.expr(e);
                }
            }
            Expr::Struct {
                enum_name,
                name,
                fields,
                base,
                span,
                ..
            } => {
                if let Some((owner, _)) = enum_name {
                    if fields.is_empty() && convention(owner, name) {
                        self.hit(*span, Found::Choice(owner.clone(), name.clone(), true));
                    }
                }
                for init in fields {
                    self.expr(&init.value);
                }
                if let Some(base) = base {
                    self.expr(base);
                }
            }
            Expr::MapLit { entries, .. } => {
                for (key, value) in entries {
                    self.expr(key);
                    self.expr(value);
                }
            }
            Expr::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.expr(cond);
                self.block(then_branch);
                if let Some(block) = else_branch {
                    self.block(block);
                }
            }
            Expr::Match {
                subject,
                arms,
                else_arm,
                ..
            } => self.arms(subject, arms, else_arm.as_ref()),
            Expr::Lambda { body, .. } => self.block(body),
            Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Name { .. }
            | Expr::FuncRef { .. }
            | Expr::ConstRef { .. }
            | Expr::Error { .. } => {}
        }
    }
}

impl Review {
    /// The human view of the same struct, one line per entry, as
    /// `file:line:column: what`.
    pub fn render_human(&self) -> String {
        // A rule quotes the texts of the program, and no character of one may
        // tell the terminal to hide or to paint over a line of the review.
        crate::docs::visible(&self.lines())
    }

    fn lines(&self) -> String {
        let mut out = String::from("review (--strict):\n");
        for e in &self.entries {
            let params: Vec<String> = e
                .parameters
                .iter()
                .map(|p| format!("{}: {}", p.name, p.ty))
                .collect();
            let result = e
                .result
                .as_ref()
                .map(|r| format!(" -> {r}"))
                .unwrap_or_default();
            out.push_str(&format!(
                "{}:{}: entry `{}({}){}`: a caller's JSON arguments enter here\n",
                e.file,
                e.line,
                e.name,
                params.join(", "),
                result
            ));
            for clause in &e.clauses {
                out.push_str(&format!(
                    "    {}:{}: {}\n",
                    e.file, clause.line, clause.text
                ));
            }
            out.push_str(&format!("    what a call can do: {}\n", e.reach.text));
            if let Some(note) = &e.author_note {
                out.push_str("    whoever may call it is told, as its author's words:\n");
                out.push_str(&marked(note));
            }
        }
        for n in &self.notes {
            out.push_str(&format!(
                "{}:{}: callers are told of `{}`, as its author's words:\n{}",
                n.file,
                n.line,
                n.name,
                marked(&n.text)
            ));
        }
        for c in &self.contracts {
            out.push_str(&format!("{}:{}: {} `{}`\n", c.file, c.line, c.kind, c.name));
            for clause in &c.clauses {
                out.push_str(&format!(
                    "    {}:{}: {}\n",
                    c.file, clause.line, clause.text
                ));
            }
        }
        for c in &self.choices {
            out.push_str(&format!(
                "{}:{}:{}: chooses {}.{} in {}{}\n",
                c.file,
                c.line,
                c.column,
                c.enum_name,
                c.variant,
                c.function,
                if c.named {
                    ""
                } else {
                    " without naming it (the fixed rule of a call that names none)"
                }
            ));
        }
        for u in &self.unwraps {
            out.push_str(&format!(
                "{}:{}:{}: unwraps money with `{}` in {}\n",
                u.file, u.line, u.column, u.builtin, u.function
            ));
        }
        for s in &self.statements {
            let sql = one_line(&s.sql);
            out.push_str(&format!(
                "{}:{}:{}: sends to the database `{}` with `{}` in {}: {}\n",
                s.file,
                s.line,
                s.column,
                s.database,
                s.builtin,
                s.function,
                crate::db::shown(&sql, usize::MAX - 1)
            ));
        }
        for a in &self.approvals {
            out.push_str(&format!(
                "{}:{}:{}: stops for a person's approval in {}: {}, with {}\n",
                a.file,
                a.line,
                a.column,
                a.function,
                crate::approvals::escaped(&a.text),
                match a.values.as_slice() {
                    [] => "no values".to_string(),
                    names => names.join(", "),
                },
            ));
        }
        for d in &self.doorways {
            let what = match (d.direction.as_str(), d.value.as_str()) {
                (_, "json, exact") => {
                    "data is converted between JSON text and typed values, exactly".to_string()
                }
                ("leaves", "database, exact") => {
                    "values of the program go to a database".to_string()
                }
                (_, "database, exact") => {
                    "rows of a database are read into typed values, exactly".to_string()
                }
                ("leaves", "float") => {
                    "a float becomes a text the program goes on with".to_string()
                }
                ("leaves", "any") => {
                    "a value of a type parameter, which may hold money, becomes a text".to_string()
                }
                ("leaves", _) => "a money or decimal value leaves exact arithmetic".to_string(),
                ("enters", "int") => {
                    "an int the program computed enters money arithmetic".to_string()
                }
                ("enters", _) => {
                    "money or a decimal is made from a value that is not a literal".to_string()
                }
                (_, value) => {
                    format!("two {value}s lose part of a number without naming a rounding")
                }
            };
            out.push_str(&format!(
                "{}:{}:{}: {what} through `{}` in {}\n",
                d.file, d.line, d.column, d.builtin, d.function
            ));
        }
        if !self.doorways.is_empty() {
            out.push_str(&format!(
                "{} doorway{} of exact arithmetic: what happens on the other side is the program's own arithmetic; ask for a reason for each\n",
                self.doorways.len(),
                if self.doorways.len() == 1 { "" } else { "s" }
            ));
        }
        out.push_str(&format!(
            "limits: --max-steps {} --max-memory {} --max-output {} --max-source {} --audit-max-records {} --audit-max-bytes {}\n",
            self.limits.max_steps,
            self.limits.max_memory,
            self.limits.max_output,
            self.limits.max_source,
            self.limits.audit_max_records,
            self.limits.audit_max_bytes
        ));
        if let Some(hard) = &self.limits.hard {
            out.push_str(&format!(
                "hard limits: --hard-memory {} --hard-seconds {} --hard-wall-seconds {} --hard-output {}\n",
                hard.hard_memory, hard.hard_seconds, hard.hard_wall_seconds, hard.hard_output
            ));
        }
        out
    }
}

/// The author's text, each line behind a mark, so that none of it can be
/// read as a line of the review.
fn marked(text: &str) -> String {
    text.split('\n')
        .map(|line| format!("        | {line}").trim_end().to_string() + "\n")
        .collect()
}

/// Whether `ty` is a list of `int`s (the weights of `allocate`).
fn ints_inside(ty: Option<&Type>) -> bool {
    matches!(ty, Some(Type::Array(inner)) if matches!(inner.as_ref(), Type::Int))
}

/// `ty` with the type parameters in `args` put in, whether the checker
/// made them parameters or they are a declaration's field as written, a
/// name (limits, third review: `struct H[T] { g: G[T] }` lost `T` on the
/// way to `G`'s fields, so `"{H(g: G(v: d), n: 1)}"` was no doorway).
fn written_args(ty: &Type, args: &HashMap<String, Type>) -> Type {
    if args.is_empty() {
        return ty.clone();
    }
    match ty {
        Type::Named(name, given) if given.is_empty() && args.contains_key(name) => {
            args[name].clone()
        }
        Type::Named(name, given) => Type::Named(
            name.clone(),
            given.iter().map(|g| written_args(g, args)).collect(),
        ),
        Type::Struct(name, given) => Type::Struct(
            name.clone(),
            given.iter().map(|g| written_args(g, args)).collect(),
        ),
        Type::Enum(name, given) => Type::Enum(
            name.clone(),
            given.iter().map(|g| written_args(g, args)).collect(),
        ),
        Type::Array(inner) => Type::Array(Box::new(written_args(inner, args))),
        Type::Set(inner) => Type::Set(Box::new(written_args(inner, args))),
        Type::Map(key, value) => Type::Map(
            Box::new(written_args(key, args)),
            Box::new(written_args(value, args)),
        ),
        Type::Tuple(elems) => Type::Tuple(elems.iter().map(|e| written_args(e, args)).collect()),
        other => crate::types::substitute_params(other, args),
    }
}
/// The SQL of a statement in one line, whatever white space it has. Where a
/// line's end decides what is a comment, `--`, it is shown as `\n`.
fn one_line(sql: &str) -> String {
    let between = if sql.contains("--") { " \\n " } else { " " };
    crate::lines::lines(sql)
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(between)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_comment_of_a_statement_ends_where_it_ends() {
        let one = super::one_line;
        assert_eq!(
            one("\n select a,\n\n        b\r\nfrom t "),
            "select a, b from t"
        );
        assert_eq!(
            one("delete from t -- all\n  where a = $1"),
            "delete from t -- all \\n where a = $1"
        );
    }
}
