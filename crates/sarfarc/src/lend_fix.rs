//! The fixes of `SFR-E0028` and `SFR-E0030` (v0.81).
//!
//! Most of these errors in programs written by models are a list handed to
//! a helper that only reads it. The repair is then not a `clone` but the
//! helper's declaration: `weights: &[decimal]` in place of
//! `weights: [decimal]`, and since v0.72 the calls stay as they are. The
//! fix says so only after trying it: the program is type-checked and
//! move-checked again with the parameter declared as a borrow, and the
//! edit is named when the error is gone and no other one is new. So the
//! named edit compiles as far as the rest of the program does, at every
//! other call of the function too.
//!
//! What the function computes does not change with it. A parameter cannot
//! be assigned either way, nothing can change the value while it is lent,
//! and a body that moves the parameter or a part of it does not check.
//!
//! A trial checks only the bodies that the edit touches, and all trials of
//! a program together are held to the size of the program ([`Budget`]), so
//! errors never make a check take more than about twice as long.
//!
//! Everywhere else the fix is a `clone`, with the line it goes on. A line
//! is always one of the file the error is in.

use std::collections::HashSet;

use crate::ast::*;
use crate::contracts::{outline, Outline};
use crate::diagnostics::{Diagnostic, ErrorId};
use crate::ownership::{Blame, Taken, Taker};
use crate::prelude::in_prelude;
use crate::sources::{file_index, local_line};
use crate::span::Span;

/// How many edited programs are checked for one compilation, at most.
const MAX_TRIALS: usize = 6;

/// The work every program is allowed, whatever its size: small ones are
/// checked again in a few milliseconds. In nodes, and in squared nodes.
const FREE_NODES: u64 = 30_000;
const FREE_SQUARES: u64 = 30_000_000;

/// A diagnostic of the move checker, with the moves behind it.
pub(crate) type Found = (Diagnostic, Option<Blame>);

/// The parameter `index` of the function the move checker calls `callee`.
#[derive(Clone, PartialEq, Eq)]
struct Edit {
    callee: String,
    index: usize,
}

impl Edit {
    /// The function's name as a body spells it.
    fn name(&self) -> &str {
        declared_name(&self.callee)
    }
}

/// One diagnostic about a moved value, while the edits are tried.
struct Case {
    /// Its place among the diagnostics.
    at: usize,
    id: String,
    span: Span,
    /// The moves behind it, as the program is.
    first: Blame,
    /// And with the edits kept so far.
    blame: Blame,
    /// The edits it takes, of those that were kept.
    edits: Vec<Edit>,
    solved: bool,
}

/// A body of the program: where it is among the items, and what is in it.
struct Unit {
    item: usize,
    method: usize,
    /// What the move checker calls the function; empty for `main` and a
    /// test.
    key: String,
    outline: Outline,
}

/// What checking again may cost, in a measure that is the same on every
/// machine. Checking a body takes time between its size and the square of
/// it, so both are counted, and all the trials together stay under the
/// program's own count of each: whatever the shape of the program, they
/// cost about as much as its first check at most.
struct Budget {
    nodes: u64,
    squares: u64,
}

impl Budget {
    fn spend(&mut self, nodes: u64, squares: u64) -> bool {
        if nodes > self.nodes || squares > self.squares {
            return false;
        }
        self.nodes -= nodes;
        self.squares -= squares;
        true
    }
}

/// Write the fix of every `SFR-E0028` and `SFR-E0030` among `found`.
/// `check` runs both checkers on a program: `None` when it has type errors.
pub(crate) fn write_fixes(
    program: &Program,
    mut found: Vec<Found>,
    check: &dyn Fn(&Program) -> Option<Vec<Found>>,
) -> Vec<Diagnostic> {
    let mut cases: Vec<Case> = found
        .iter()
        .enumerate()
        .filter_map(|(at, (diagnostic, blame))| {
            let blame = blame.clone()?;
            Some(Case {
                at,
                id: diagnostic.id.clone(),
                span: diagnostic.span,
                first: blame.clone(),
                blame,
                edits: Vec::new(),
                solved: false,
            })
        })
        .collect();
    let mut kept: Vec<Edit> = Vec::new();
    let mut units = Vec::new();
    if cases
        .iter()
        .any(|case| edits_for(program, case, &kept).is_some())
    {
        units = bodies(program);
        try_edits(program, &units, &found, &mut cases, &mut kept, check);
    }
    for case in &cases {
        let lent = case
            .solved
            .then(|| declare_borrows(program, &units, &kept, case));
        let fix = lent.flatten().unwrap_or_else(|| copy_it(case));
        found[case.at].0.suggested_fix = Some(fix);
    }
    found
        .into_iter()
        .map(|(diagnostic, _)| diagnostic)
        .collect()
}

/// Try the edits of all cases together, then, if that does not check, of
/// one case after the other, within the budget.
fn try_edits(
    program: &Program,
    units: &[Unit],
    found: &[Found],
    cases: &mut [Case],
    kept: &mut Vec<Edit>,
    check: &dyn Fn(&Program) -> Option<Vec<Found>>,
) {
    // Declarations are read again by every trial.
    let declarations = program
        .items
        .iter()
        .map(|item| match item {
            Item::Struct(decl) => 1 + decl.fields.len() as u64,
            Item::Enum(decl) => decl
                .variants
                .iter()
                .map(|v| 1 + v.fields.len() as u64)
                .sum(),
            Item::Function(func) => 1 + func.params.len() as u64,
            Item::Impl(block) => block.methods.len() as u64,
            _ => 1,
        })
        .sum::<u64>();
    let squares = |nodes: u64| nodes.saturating_mul(nodes);
    let all = units.iter().map(|unit| unit.outline.nodes);
    let mut budget = Budget {
        nodes: (declarations + all.clone().sum::<u64>()).max(FREE_NODES),
        squares: all
            .map(squares)
            .fold(0, u64::saturating_add)
            .max(FREE_SQUARES),
    };
    let mut known: Vec<(String, Span)> =
        found.iter().map(|(d, _)| (d.id.clone(), d.span)).collect();
    let mut failed: Vec<Vec<Edit>> = Vec::new();
    for _ in 0..MAX_TRIALS {
        let open: Vec<Vec<Edit>> = cases
            .iter()
            .filter(|case| !case.solved)
            .filter_map(|case| edits_for(program, case, kept))
            .collect();
        let mut together: Vec<Edit> = Vec::new();
        for edit in open.iter().flatten() {
            if !together.contains(edit) {
                together.push(edit.clone());
            }
        }
        let tried = |edits: &Vec<Edit>| edits.is_empty() || failed.contains(edits);
        let Some(edits) = std::iter::once(together)
            .chain(open)
            .find(|edits| !tried(edits))
        else {
            break;
        };
        // Only the bodies the edits touch are checked: a function that
        // names none of the edited ones is checked as it was.
        let touched: Vec<&Unit> = units
            .iter()
            .filter(|unit| {
                edits.iter().any(|edit| {
                    edit.callee == unit.key || unit.outline.mentions.contains(edit.name())
                })
            })
            .collect();
        let nodes = touched.iter().map(|unit| unit.outline.nodes);
        let cost = declarations + nodes.clone().sum::<u64>();
        if !budget.spend(cost, nodes.map(squares).fold(0, u64::saturating_add)) {
            failed.push(edits);
            continue;
        }
        let mut all_edits = kept.clone();
        all_edits.extend(edits.iter().cloned());
        let after = check(&trial(program, &touched, &all_edits)).filter(|after| {
            after
                .iter()
                .all(|(d, _)| known.contains(&(d.id.clone(), d.span)))
                && cases.iter().any(|case| {
                    edits_for(program, case, kept)
                        .is_some_and(|own| own.iter().all(|e| edits.contains(e)))
                        && !case.solved
                        && !after.iter().any(|(d, _)| d.span == case.span)
                })
        });
        let Some(after) = after else {
            failed.push(edits);
            continue;
        };
        for case in cases.iter_mut().filter(|case| !case.solved) {
            let own: Vec<Edit> = edits
                .iter()
                .filter(|edit| case.blame.moves.iter().any(|m| takes(m, edit)))
                .cloned()
                .collect();
            // A case that no edit is about may be in a body left out.
            if own.is_empty() {
                continue;
            }
            case.edits.extend(own);
            match after
                .iter()
                .find(|(d, _)| d.id == case.id && d.span == case.span)
            {
                Some((_, Some(blame))) => case.blame = blame.clone(),
                Some((_, None)) => {}
                None => case.solved = true,
            }
        }
        known.extend(after.into_iter().map(|(d, _)| (d.id, d.span)));
        *kept = all_edits;
    }
}

/// Every body of the program, without the prelude's.
fn bodies(program: &Program) -> Vec<Unit> {
    let mut units = Vec::new();
    let mut add =
        |item: usize, method: usize, key: String, contracts: &[Contract], body: &Block| {
            if !in_prelude(body.span.start.line) {
                units.push(Unit {
                    item,
                    method,
                    key,
                    outline: outline(contracts, body),
                });
            }
        };
    for (at, item) in program.items.iter().enumerate() {
        match item {
            Item::Function(f) => add(at, 0, f.name.clone(), &f.contracts, &f.body),
            Item::Impl(block) => {
                for (i, m) in block.methods.iter().enumerate() {
                    let key = method_key(&block.type_name, &m.name);
                    add(at, i, key, &m.contracts, &m.body);
                }
            }
            Item::Main(main) => add(at, 0, String::new(), &[], &main.body),
            Item::Test(test) => add(at, 0, String::new(), &[], &test.body),
            _ => {}
        }
    }
    units
}

/// `program` with the parameters of `edits` declared as borrows, and with
/// only the bodies in `touched`: every other one is a `panic`, which has
/// whatever type its function returns.
fn trial(program: &Program, touched: &[&Unit], edits: &[Edit]) -> Program {
    let keep: HashSet<(usize, usize)> = touched.iter().map(|u| (u.item, u.method)).collect();
    let body = |item: usize, method: usize, block: &Block| {
        if keep.contains(&(item, method)) || in_prelude(block.span.start.line) {
            block.clone()
        } else {
            left_out(block)
        }
    };
    let func = |item: usize, method: usize, f: &Function, key: &str| {
        let mut params = f.params.clone();
        lend(&mut params, key, edits);
        Function {
            name: f.name.clone(),
            name_span: f.name_span,
            type_params: f.type_params.clone(),
            bounds: f.bounds.clone(),
            params,
            ret: f.ret.clone(),
            contracts: f.contracts.clone(),
            body: body(item, method, &f.body),
            span: f.span,
            public: f.public,
            entry: f.entry,
        }
    };
    let items = program
        .items
        .iter()
        .enumerate()
        .map(|(at, item)| match item {
            Item::Function(f) => Item::Function(func(at, 0, f, &f.name)),
            Item::Impl(block) => {
                let methods = block.methods.iter().enumerate().map(|(i, m)| {
                    // A trait's method has the signature the trait gives it.
                    let key = match block.trait_name {
                        None => method_key(&block.type_name, &m.name),
                        Some(_) => String::new(),
                    };
                    func(at, i, m, &key)
                });
                let methods = methods.collect();
                Item::Impl(ImplBlock {
                    type_name: block.type_name.clone(),
                    trait_name: block.trait_name.clone(),
                    methods,
                    ..*block
                })
            }
            Item::Main(main) => Item::Main(Main {
                span: main.span,
                body: body(at, 0, &main.body),
            }),
            Item::Test(test) => Item::Test(TestDecl {
                name: test.name.clone(),
                body: body(at, 0, &test.body),
                ..*test
            }),
            other => other.clone(),
        });
    Program {
        items: items.collect(),
    }
}

fn lend(params: &mut [Param], key: &str, edits: &[Edit]) {
    for edit in edits.iter().filter(|edit| edit.callee == key) {
        let param = &mut params[edit.index];
        param.ty = Type::Ref(Box::new(param.ty.clone()));
    }
}

fn left_out(block: &Block) -> Block {
    let start = block.span.start;
    let at = |n: u32| Span::new(start, crate::span::Pos::new(start.line, start.column + n));
    let call = Expr::Call {
        callee: Box::new(Expr::Name {
            name: "panic".to_string(),
            span: at(1),
        }),
        args: vec![Expr::Str {
            parts: Vec::new(),
            lines: false,
            span: at(2),
        }],
        span: at(3),
    };
    Block {
        stmts: vec![Stmt::Expr {
            span: at(3),
            expr: call,
        }],
        span: block.span,
    }
}

fn takes(taken: &Taken, edit: &Edit) -> bool {
    matches!(&taken.to, Taker::Param { callee, index } if *callee == edit.callee && *index == edit.index)
}

/// The parameters to declare as borrows so that nothing moves the value of
/// `case`: `None` unless every move is an argument of a function declared
/// in the same file, for a parameter taken by value.
fn edits_for(program: &Program, case: &Case, kept: &[Edit]) -> Option<Vec<Edit>> {
    let mut edits: Vec<Edit> = Vec::new();
    for taken in &case.blame.moves {
        let Taker::Param { callee, index } = &taken.to else {
            return None;
        };
        let func = function(program, callee)?;
        let param = func.params.get(*index)?;
        let here = file_index(case.span.start.line)?;
        if param.ty.is_ref() || file_index(func.name_span.start.line) != Some(here) {
            return None;
        }
        let edit = Edit {
            callee: callee.clone(),
            index: *index,
        };
        if kept.contains(&edit) {
            return None;
        }
        if !edits.contains(&edit) {
            edits.push(edit);
        }
    }
    (!edits.is_empty()).then_some(edits)
}

/// The function the move checker calls `key`: a top-level one, or a method
/// of an `impl` that is not a trait's, whose signature the trait fixes.
fn function<'p>(program: &'p Program, key: &str) -> Option<&'p Function> {
    program.items.iter().find_map(|item| match item {
        Item::Function(func) if func.name == key => Some(func),
        Item::Impl(block) if block.trait_name.is_none() => block
            .methods
            .iter()
            .find(|m| method_key(&block.type_name, &m.name) == key),
        _ => None,
    })
}

/// The fix that declares parameters as borrows, each function with all the
/// parameters that were changed in it, so that the fixes of several
/// diagnostics agree. A function whose body names another one that was
/// changed was only checked together with it, so that one is written too.
/// `None` when a declaration of another file would have to change.
fn declare_borrows(
    program: &Program,
    units: &[Unit],
    kept: &[Edit],
    case: &Case,
) -> Option<String> {
    let name = &case.blame.name;
    let mut own: Vec<&str> = Vec::new();
    for edit in &case.edits {
        if !own.contains(&edit.callee.as_str()) {
            own.push(&edit.callee);
        }
    }
    let mut all = own.clone();
    let mut next = 0;
    while next < all.len() {
        let body = units.iter().find(|unit| unit.key == all[next])?;
        for edit in kept {
            if !all.contains(&edit.callee.as_str()) && body.outline.mentions.contains(edit.name()) {
                all.push(&edit.callee);
            }
        }
        next += 1;
    }
    let here = file_index(case.span.start.line);
    let mut lines = Vec::new();
    for key in &all {
        let func = function(program, key)?;
        let line = func.name_span.start.line;
        if file_index(line) != here {
            return None;
        }
        let mut shown = func.clone();
        lend(&mut shown.params, key, kept);
        // A declaration over several lines is replaced as a whole.
        let ends = func.params.iter().map(|p| p.span.end.line).max();
        let whole = if ends.is_some_and(|end| end > line) {
            ", all of the declaration that starts there,"
        } else {
            ""
        };
        lines.push(format!(
            "on line {}{whole} write `{}{}{}`",
            local_line(line),
            if func.public { "pub " } else { "" },
            crate::types::header(&shown),
            func.ret.arrow(),
        ));
    }
    let names = |keys: &[&str]| {
        let names: Vec<String> = keys
            .iter()
            .map(|k| format!("`{}`", declared_name(k)))
            .collect();
        match &names[..] {
            [most @ .., last] if !most.is_empty() => format!("{} and {last}", most.join(", ")),
            other => other.concat(),
        }
    };
    let verb = if own.len() == 1 {
        "only reads"
    } else {
        "only read"
    };
    let with = lines.split_off(own.len());
    let also = if with.is_empty() {
        String::new()
    } else {
        format!(
            " That needs {} declared the same way: {}.",
            names(&all[own.len()..]),
            with.join(", and ")
        )
    };
    Some(format!(
        "{} {verb} `{name}`, so let it be borrowed: {}.{also} The calls stay as they are: each lends `{name}`.",
        names(&own),
        lines.join(", and ")
    ))
}

/// The fix that moves a copy, with the place it is written at.
fn copy_it(case: &Case) -> String {
    // A case that only edits elsewhere would solve is fixed as it is; one
    // that some edits brought further, where it is then moved.
    let blame = if case.solved {
        &case.first
    } else {
        &case.blame
    };
    let Blame { name, moves, copy } = blame;
    let in_loop = case.id == ErrorId::MoveInLoop.code();
    if moves.iter().any(|taken| taken.to == Taker::Closure) {
        let line = moves
            .iter()
            .find(|taken| taken.to == Taker::Closure)
            .map_or(0, |taken| local_line(taken.span.start.line));
        let place = if in_loop {
            "inside the loop, before the closure".to_string()
        } else {
            format!("before the closure on line {line}")
        };
        return format!(
            "The closure takes `{name}` with it. Give it a copy: write `{copy} := clone({name})` {place}, and use `{copy}` in the closure."
        );
    }
    if in_loop {
        return format!(
            "Write `clone({name})` here in place of `{name}`: each round then moves a copy, and `{name}` stays."
        );
    }
    let here = case.span.start.line;
    let mut lines: Vec<String> = Vec::new();
    for taken in moves {
        let line = if taken.span.start.line == here {
            "earlier on this line".to_string()
        } else {
            format!("on line {}", local_line(taken.span.start.line))
        };
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    if lines.is_empty() {
        return format!("Write `clone({name})` where `{name}` is moved, before this line.");
    }
    let lines = lines.join(" and ");
    format!(
        "`{name}` is moved {lines}. Write `clone({name})` there in place of `{name}`: a copy is moved, and `{name}` stays."
    )
}
