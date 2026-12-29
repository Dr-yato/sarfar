//! Contracts (v0.74): what the passes share about `requires`, `ensures`,
//! and `invariant` clauses, and the check that a clause does no input or
//! output.
//!
//! A clause is checked every time, on every run: nothing turns contracts
//! off. So a clause must not change what the program computes. The type
//! checker refuses an assignment in one, the move checker a move or a
//! `&mut` loan, and this module a call that reads or writes the world
//! outside the program: `echo`, `print`, `read_line`, `read_file`,
//! `write_file`, `env`, and `args`, called in the clause or in any
//! declared function the clause reaches (`SFR-E0106`).

use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::diagnostics::{Diagnostic, ErrorId, MAX_DIAGNOSTICS};
use crate::span::Span;

/// The hidden slot that keeps parameter `name` as it was when the function
/// was entered, for its `ensures` clauses. `$` cannot start a SARFAR name.
pub(crate) fn old_slot(name: &str) -> String {
    format!("$old.{name}")
}

/// The hidden slot that holds the struct an invariant is checked on.
pub(crate) const SELF_SLOT: &str = "$self";

/// Every name `expr` uses as a value, in the order first met: locals,
/// parameters, and the roots of places. Names a closure, a `match` arm, or
/// a block inside the expression binds itself are listed too, so the
/// result may hold more names than the expression reads from outside,
/// never fewer.
pub(crate) fn names_in(expr: &Expr) -> Vec<String> {
    let mut walker = Walker::default();
    walker.expr(expr);
    walker.names
}

/// [`names_in`] of a `match` arm: its guard and its body (v0.81).
pub(crate) fn names_in_arm(arm: &MatchArm) -> HashSet<String> {
    let mut walker = Walker::default();
    if let Some(guard) = &arm.guard {
        walker.expr(guard);
    }
    walker.block(&arm.body);
    walker.met
}

/// What a body is like, for the cost of checking it (v0.81).
#[derive(Default)]
pub(crate) struct Outline {
    /// Its statements and expressions.
    pub(crate) nodes: u64,
    /// Every name in it: of a value, a function, a field, or a method.
    pub(crate) mentions: HashSet<String>,
}

/// The [`Outline`] of a body and the clauses before it.
pub(crate) fn outline(contracts: &[Contract], body: &Block) -> Outline {
    let mut walker = Walker::default();
    for clause in contracts {
        walker.expr(&clause.cond);
    }
    walker.block(body);
    let mut mentions = walker.met;
    mentions.extend(walker.calls.into_iter().map(|call| call.name));
    mentions.extend(walker.fields);
    Outline {
        nodes: walker.nodes,
        mentions,
    }
}

/// A call met by [`Walker`]: the callee's name and where it is written.
struct CallSite {
    name: String,
    span: Span,
}

/// A call of a function value met by [`Walker`]: the callee as written,
/// and its name when it is a bare name.
struct Applied {
    text: String,
    name: Option<String>,
}

#[derive(Default)]
struct Walker {
    names: Vec<String>,
    /// The same names, to find one.
    met: HashSet<String>,
    /// The fields and methods named after a dot.
    fields: Vec<String>,
    /// Statements and expressions met.
    nodes: u64,
    /// Calls by name, function values named (`map(&xs, f)`), and the
    /// statements `echo` counts as.
    calls: Vec<CallSite>,
    /// Calls of function values, except of a closure written in place.
    applied: Vec<Applied>,
    /// Every name the code binds itself: locals, loop variables, pattern
    /// bindings, and closure parameters.
    binders: Vec<String>,
    /// The slots of the constants read.
    consts: Vec<String>,
    /// The structs built by a literal.
    built: Vec<String>,
}

impl Walker {
    fn name(&mut self, name: &str) {
        if !self.met.contains(name) {
            self.met.insert(name.to_string());
            self.names.push(name.to_string());
        }
    }

    fn bind(&mut self, pattern: &Pattern) {
        for (name, _) in pattern.binds() {
            self.binders.push(name.to_string());
        }
    }

    fn block(&mut self, block: &Block) {
        for stmt in &block.stmts {
            self.stmt(stmt);
        }
    }

    fn stmt(&mut self, stmt: &Stmt) {
        self.nodes += 1;
        match stmt {
            Stmt::Let { name, init, .. } => {
                self.binders.push(name.clone());
                self.expr(init);
            }
            Stmt::LetTuple { pattern, init, .. } => {
                self.bind(pattern);
                self.expr(init);
            }
            Stmt::Assign { name, value, .. } => {
                self.name(name);
                self.expr(value);
            }
            Stmt::PlaceAssign {
                name, path, value, ..
            } => {
                self.name(name);
                for step in path {
                    if let Step::Index(index) = step {
                        self.expr(index);
                    }
                }
                self.expr(value);
            }
            Stmt::Echo { value, span } => {
                self.calls.push(CallSite {
                    name: "echo".to_string(),
                    span: *span,
                });
                self.expr(value);
            }
            Stmt::Return { value, .. } => self.expr(value),
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.expr(cond);
                self.block(then_branch);
                match else_branch {
                    None => {}
                    Some(ElseBranch::Block(block)) => self.block(block),
                    Some(ElseBranch::If(inner)) => self.stmt(inner),
                }
            }
            Stmt::Repeat { count, body, .. } => {
                self.expr(count);
                self.block(body);
            }
            Stmt::For {
                name,
                index,
                pattern,
                iter,
                body,
                ..
            } => {
                self.binders.push(name.clone());
                if let Some((index, _)) = index {
                    self.binders.push(index.clone());
                }
                if let Some(pattern) = pattern {
                    self.bind(pattern);
                }
                self.expr(iter);
                self.block(body);
            }
            Stmt::Expr { expr, .. } => self.expr(expr),
            Stmt::Block { body, .. } => self.block(body),
            Stmt::While { cond, body, .. } => {
                self.expr(cond);
                self.block(body);
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
            Stmt::Match {
                subject,
                arms,
                else_arm,
                ..
            } => self.arms(subject, arms, else_arm.as_ref()),
        }
    }

    fn arms(&mut self, subject: &Expr, arms: &[MatchArm], else_arm: Option<&Block>) {
        self.expr(subject);
        for arm in arms {
            self.bind(&arm.pattern);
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
        self.nodes += 1;
        if let Expr::Field { field, .. } = expr {
            self.fields.push(field.clone());
        }
        match expr {
            Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Error { .. } => {}
            Expr::ConstRef { slot, .. } => self.consts.push(slot.clone()),
            Expr::FuncRef { name, span } => self.calls.push(CallSite {
                name: name.clone(),
                span: *span,
            }),
            Expr::Str { parts, .. } => {
                for part in parts {
                    if let StrPart::Expr(inner) = part {
                        self.expr(inner);
                    }
                }
            }
            Expr::Name { name, .. } => self.name(name),
            Expr::Unary { expr, .. }
            | Expr::Try { expr, .. }
            | Expr::TempRef { expr, .. }
            | Expr::Clone { expr, .. }
            | Expr::Borrow { expr, .. }
            | Expr::Field { recv: expr, .. } => self.expr(expr),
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
            Expr::Call { callee, args, span } => {
                match callee.as_ref() {
                    Expr::Name { name, .. } => self.calls.push(CallSite {
                        name: name.clone(),
                        span: *span,
                    }),
                    other => self.expr(other),
                }
                for arg in args {
                    self.expr(arg);
                }
            }
            Expr::Apply { callee, args, .. } => {
                // A closure called where it is written is code of its own.
                if !matches!(callee.as_ref(), Expr::Lambda { .. }) {
                    self.applied.push(Applied {
                        text: crate::pretty::expr_text(callee),
                        name: match callee.as_ref() {
                            Expr::Name { name, .. } => Some(name.clone()),
                            _ => None,
                        },
                    });
                }
                self.expr(callee);
                for arg in args {
                    self.expr(arg);
                }
            }
            Expr::Array { elems, .. } | Expr::Tuple { elems, .. } | Expr::SetLit { elems, .. } => {
                for elem in elems {
                    self.expr(elem);
                }
            }
            Expr::MapLit { entries, .. } => {
                for (key, value) in entries {
                    self.expr(key);
                    self.expr(value);
                }
            }
            Expr::Struct {
                enum_name,
                name,
                fields,
                base,
                ..
            } => {
                if enum_name.is_none() {
                    self.built.push(name.clone());
                }
                for field in fields {
                    self.expr(&field.value);
                }
                if let Some(base) = base {
                    self.expr(base);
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
            Expr::Lambda {
                params,
                body,
                captures,
                ..
            } => {
                for capture in captures {
                    self.name(&capture.name);
                }
                for param in params {
                    self.binders.push(param.name.clone());
                }
                self.block(body);
            }
        }
    }
}

/// The built-ins that read or write the world outside the program.
pub(crate) fn does_io(which: Builtin) -> bool {
    matches!(
        which,
        Builtin::Print
            | Builtin::ReadLine
            | Builtin::ReadFile
            | Builtin::WriteFile
            | Builtin::Env
            | Builtin::EnvSecret
            | Builtin::Args
            | Builtin::ReadInput
            | Builtin::EntryInput
            | Builtin::EntryOutput
            | Builtin::DbQuery
            | Builtin::DbQueryOne
            | Builtin::DbQueryOptional
            | Builtin::DbExecute
            | Builtin::DbBegin
            | Builtin::DbCommit
            | Builtin::DbRollback
            | Builtin::RequireApproval
            | Builtin::ExpectApproved
            | Builtin::ExpectDenied
    )
}

/// What code a clause must not reach does.
#[derive(Clone)]
enum Effect {
    /// Calls this built-in, which reads or writes outside the program.
    Io(&'static str),
    /// Calls this function value, which is not one of its own parameters:
    /// what runs is whatever the data holds.
    Value(String),
}

/// The functions a call of `name` may run: the function itself, or, for a
/// trait's method (a function without a body in the type checker's
/// program, `<dyn>.name` in the lowered one), every function that
/// implements a method of that name.
fn targets<'a>(name: &'a str, functions: &HashMap<&'a str, &'a Function>) -> Vec<&'a str> {
    let dynamic = name.strip_prefix(DYN_CALL);
    let bodyless = functions.get(name).is_some_and(|f| f.body.stmts.is_empty());
    if dynamic.is_none() && !bodyless {
        return vec![name];
    }
    let method = dynamic.unwrap_or_else(|| name.rsplit('.').next().unwrap_or(name));
    let mut out: Vec<&str> = functions
        .keys()
        .copied()
        .filter(|other| {
            *other != name
                && other
                    .rsplit_once('.')
                    .is_some_and(|(_, last)| last == method)
        })
        .collect();
    out.sort_unstable();
    out
}

fn functions_of(program: &Program) -> HashMap<&str, &Function> {
    program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Function(func) => Some((func.name.as_str(), func)),
            _ => None,
        })
        .collect()
}

/// `SFR-E0106` for every clause of `program` that could have an effect when
/// it is checked: one that does input or output, itself or through a
/// declared function it calls or names, and one that reaches a function
/// which calls a function value other than its own parameter.
///
/// `program` is the type checker's rewritten program, where a method call
/// is the plain call `Type.name(...)`, and a call through a bound or on a
/// `dyn` value is `Trait.name(...)`, which stands for every `impl` of the
/// method.
///
/// The second rule is what makes the first one complete. A clause cannot
/// name a function value from outside it (the move checker refuses that),
/// so the function values it passes are closures written in the clause and
/// declared functions, both read here. A function that calls only its own
/// function parameters (`map`, `all`, `fold`) therefore runs only code this
/// check has read. One that calls a function value it finds in data, a
/// closure kept in a field or an element, would run code the rule's author
/// never saw.
pub fn check_effects(file: &str, source: &str, program: &Program) -> Vec<Diagnostic> {
    let clauses: Vec<&Contract> = program
        .items
        .iter()
        .flat_map(|item| match item {
            Item::Function(func) => func.contracts.as_slice(),
            Item::Struct(decl) => decl.invariants.as_slice(),
            _ => &[],
        })
        .collect();
    if clauses.is_empty() {
        return Vec::new();
    }
    let user_fns = user_functions(program);
    let io_name = |name: &str| -> Option<&'static str> {
        if name == "echo" {
            return Some("echo");
        }
        if user_fns.contains(name) {
            return None;
        }
        Builtin::from_name(name)
            .filter(|b| does_io(*b))
            .map(Builtin::name)
    };
    let functions = functions_of(program);
    // What each declared function calls, and the first effect it has
    // itself, if any.
    let mut calls: HashMap<&str, Vec<String>> = HashMap::new();
    let mut reaches: HashMap<String, (Effect, Option<String>)> = HashMap::new();
    let mut names: Vec<&str> = functions.keys().copied().collect();
    names.sort_unstable();
    for name in &names {
        let func = functions[name];
        let mut walker = Walker::default();
        walker.block(&func.body);
        let own = walker
            .calls
            .iter()
            .find_map(|c| io_name(&c.name))
            .map(Effect::Io)
            .or_else(|| {
                // A call of a function value is fine when the value is a
                // parameter of this function that its body never rebinds.
                walker
                    .applied
                    .iter()
                    .find(|applied| {
                        !applied.name.as_ref().is_some_and(|callee| {
                            func.params.iter().any(|p| p.name == *callee)
                                && !walker.binders.contains(callee)
                        })
                    })
                    .map(|applied| Effect::Value(applied.text.clone()))
            });
        if let Some(effect) = own {
            reaches.insert(name.to_string(), (effect, None));
        }
        let mut callees = Vec::new();
        for call in &walker.calls {
            for target in targets(&call.name, &functions) {
                callees.push(target.to_string());
            }
        }
        if func.body.stmts.is_empty() {
            callees.extend(targets(name, &functions).into_iter().map(str::to_string));
        }
        calls.insert(name, callees);
    }
    // Then the functions that reach one of those, nearest first, so the
    // way reported is a shortest one and the same on every run.
    loop {
        let mut found = Vec::new();
        for name in &names {
            if reaches.contains_key(*name) {
                continue;
            }
            if let Some((via, effect)) = calls[name].iter().find_map(|c| {
                reaches
                    .get(c)
                    .map(|(effect, _)| (c.clone(), effect.clone()))
            }) {
                found.push((name.to_string(), (effect, Some(via))));
            }
        }
        if found.is_empty() {
            break;
        }
        reaches.extend(found);
    }
    let mut diagnostics = Vec::new();
    let mut seen: HashSet<Span> = HashSet::new();
    for clause in clauses {
        let mut walker = Walker::default();
        walker.expr(&clause.cond);
        let word = clause.kind.word();
        for call in walker.calls {
            let reached = match io_name(&call.name) {
                Some(io) => Some((Effect::Io(io), None)),
                None => targets(&call.name, &functions)
                    .into_iter()
                    .find_map(|target| {
                        reaches.get(target).map(|(effect, via)| {
                            // A trait's method stands for the `impl` reached.
                            let via = if target == call.name {
                                via.clone()
                            } else {
                                Some(target.to_string())
                            };
                            (effect.clone(), via)
                        })
                    })
                    .map(|(effect, via)| (effect, Some(via))),
            };
            let Some((effect, via)) = reached else {
                continue;
            };
            // The chain from the function called to the effect.
            let mut chain = Vec::new();
            let mut next = via.clone().flatten();
            while let Some(name) = next {
                next = reaches.get(&name).and_then(|(_, via)| via.clone());
                chain.push(format!("`{name}`"));
                if chain.len() > 8 {
                    break;
                }
            }
            let through = if chain.is_empty() {
                String::new()
            } else {
                format!(" through {}", chain.join(", "))
            };
            let shown = &call.name;
            let (message, fix) = match (&effect, via.is_some()) {
                (Effect::Io(io), false) => (
                    format!("a contract cannot do input or output: `{word}` calls `{io}`"),
                    format!("Remove the call from the clause, or call a function that only computes. A clause is checked on every run and must not read or write anything outside the program. To see the values of a clause that fails, read the SFR-E0105 message: it prints every name the `{word}` uses."),
                ),
                (Effect::Io(io), true) => (
                    format!("a contract cannot do input or output: `{word}` calls `{shown}`, which reaches `{io}`{through}"),
                    format!("Remove the call from the clause, or call a function that only computes. A clause is checked on every run and must not read or write anything outside the program. To see the values of a clause that fails, read the SFR-E0105 message: it prints every name the `{word}` uses."),
                ),
                (Effect::Value(value), _) => (
                    format!("a contract cannot run a function value it cannot read: `{word}` calls `{shown}`, which calls `{value}`{through}"),
                    format!("A function that a clause reaches may call only function values that are its own parameters, as `map` and `all` do, so that everything a check runs is a closure written in the clause or a declared function. `{value}` is whatever the data holds. Compare plain values in the clause, or pass the function to `{shown}` as an argument and name a declared function in the clause."),
                ),
            };
            if !seen.insert(call.span) || diagnostics.len() >= MAX_DIAGNOSTICS {
                continue;
            }
            diagnostics.push(Diagnostic::new(
                file,
                source,
                ErrorId::ContractNotAllowed,
                call.span,
                message,
                Some(fix),
            ));
        }
    }
    diagnostics
}

/// What a constant's value needs besides the constants it names (v0.74):
/// building a struct that has an invariant runs the invariant, which may
/// read other constants, itself or through the declared functions it
/// calls, their own clauses included. Per constant, by declared name, the
/// slots of those constants, each with the struct whose invariant reads it.
///
/// Works on the type checker's program and on the lowered one.
pub(crate) fn constant_needs(program: &Program) -> HashMap<String, Vec<(String, String)>> {
    let guarded: HashMap<&str, &StructDecl> = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Struct(decl) if !decl.invariants.is_empty() => Some((decl.name.as_str(), decl)),
            _ => None,
        })
        .collect();
    let mut needs = HashMap::new();
    if guarded.is_empty() {
        return needs;
    }
    let functions = functions_of(program);
    for item in &program.items {
        let Item::Const(decl) = item else {
            continue;
        };
        let mut walker = Walker::default();
        walker.expr(&decl.init);
        let mut found: Vec<(String, String)> = Vec::new();
        for built in walker.built {
            let Some(start) = guarded.get(built.as_str()) else {
                continue;
            };
            // Everything the invariants of `start` can run.
            let mut done: HashSet<String> = HashSet::new();
            let mut todo: Vec<Reached> = vec![Reached::Struct(start)];
            while let Some(at) = todo.pop() {
                let mut walker = Walker::default();
                match at {
                    Reached::Struct(decl) => {
                        if !done.insert(format!("struct {}", decl.name)) {
                            continue;
                        }
                        for clause in &decl.invariants {
                            walker.expr(&clause.cond);
                        }
                    }
                    Reached::Function(func) => {
                        if !done.insert(format!("fn {}", func.name)) {
                            continue;
                        }
                        for clause in &func.contracts {
                            walker.expr(&clause.cond);
                        }
                        walker.block(&func.body);
                    }
                }
                for slot in walker.consts {
                    if !found.iter().any(|(known, _)| *known == slot) {
                        found.push((slot, declared_name(&start.name).to_string()));
                    }
                }
                for call in &walker.calls {
                    for target in targets(&call.name, &functions) {
                        if let Some(func) = functions.get(target) {
                            todo.push(Reached::Function(func));
                        }
                    }
                }
                for name in &walker.built {
                    if let Some(decl) = guarded.get(name.as_str()) {
                        todo.push(Reached::Struct(decl));
                    }
                }
            }
        }
        if !found.is_empty() {
            needs.insert(decl.name.clone(), found);
        }
    }
    needs
}

enum Reached<'a> {
    Struct(&'a StructDecl),
    Function(&'a Function),
}

/// `SFR-E0062` for a constant whose value cannot be computed because an
/// invariant checked while it is built reads the constant itself, or one
/// that in turn needs it (v0.74). Without a cycle the interpreter computes
/// the constants an invariant reads first, wherever they are declared.
pub fn check_constants(file: &str, source: &str, program: &Program) -> Vec<Diagnostic> {
    let needs = constant_needs(program);
    if needs.is_empty() {
        return Vec::new();
    }
    let decls: Vec<&ConstDecl> = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Const(decl) => Some(decl),
            _ => None,
        })
        .collect();
    // Every constant each constant needs, by slot: those its value names,
    // and those the invariants read.
    let mut edges: HashMap<String, Vec<String>> = HashMap::new();
    for decl in &decls {
        let mut walker = Walker::default();
        walker.expr(&decl.init);
        let mut out = walker.consts;
        if let Some(more) = needs.get(&decl.name) {
            out.extend(more.iter().map(|(slot, _)| slot.clone()));
        }
        edges.insert(const_slot(&decl.name), out);
    }
    let mut diagnostics = Vec::new();
    for decl in &decls {
        let Some(read) = needs.get(&decl.name) else {
            continue;
        };
        let own = const_slot(&decl.name);
        // The constant an invariant reads from which this one is reached.
        let back = read.iter().find(|(slot, _)| {
            let mut done: HashSet<&str> = HashSet::new();
            let mut todo: Vec<&str> = vec![slot.as_str()];
            while let Some(at) = todo.pop() {
                if at == own {
                    return true;
                }
                if done.insert(at) {
                    todo.extend(edges.get(at).into_iter().flatten().map(String::as_str));
                }
            }
            false
        });
        let Some((slot, of)) = back else {
            continue;
        };
        let name = &decl.name;
        let other = slot.strip_prefix(CONST_PREFIX).unwrap_or(slot);
        let message = if other == name {
            format!("constant `{name}` depends on itself: the invariant of `{of}`, checked while `{name}` is built, reads `{name}`")
        } else {
            format!("constant `{name}` depends on itself: the invariant of `{of}`, checked while `{name}` is built, reads `{other}`, which needs `{name}`")
        };
        diagnostics.push(Diagnostic::new(
            file,
            source,
            ErrorId::NotConstant,
            decl.name_span,
            message,
            Some(format!("An invariant runs when a value of `{of}` is built, also in a constant, so it cannot read that constant, itself or through a function it calls. Compare with a literal or with a constant that is not built from `{name}`.")),
        ));
    }
    diagnostics
}
