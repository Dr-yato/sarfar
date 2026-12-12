//! Which function parameters only call their function value (v0.62).
//!
//! A closure that changes a local around it holds a `&mut` loan of that
//! local, so it may only go to a parameter that cannot keep it past the
//! call. Such a parameter is *call-only*: its type is a function type,
//! written as one (a type parameter `T` could be anything), and every
//! mention of it in the body is either
//!
//! - the callee of a call, `f(x)`, whose arguments do not mention it, or
//! - an argument, by itself, of a call of a declared function whose
//!   parameter there is call-only too.
//!
//! Anything else may keep it: binding it (`g := f`), returning it, putting
//! it in a struct, an array, or a map, capturing it in a closure, passing
//! it to a function value or a method through a bound or a `dyn`, or
//! passing it as an argument of its own call, which would let the closure
//! run inside itself. A trait's method, which the move checker sees as a
//! function without a body, has no call-only parameters: the code that runs
//! is an implementation chosen later. Mentions are found by name, so a local that shadows
//! the parameter counts as a mention: that can only refuse a program.
//!
//! The set is the greatest fixed point: every parameter starts call-only
//! and loses it when a mention breaks the rule, until nothing changes.
//! That is what lets a function pass its parameter to itself.

use std::collections::HashMap;

use crate::ast::*;

/// For each declared function, by name, whether each parameter is
/// call-only. A name declared more than once (it cannot be, after the type
/// checker, but the check is cheap) keeps a parameter only if every
/// declaration does.
pub(super) fn call_only_params(program: &Program) -> HashMap<String, Vec<bool>> {
    let functions: Vec<&Function> = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Function(func) => Some(func),
            _ => None,
        })
        .collect();
    let mut table: HashMap<String, Vec<bool>> = HashMap::new();
    for func in &functions {
        // A trait's method is a function without a body here (`desugar.rs`):
        // a call through a bound or on a `dyn` runs an implementation this
        // pass cannot see, so none of its parameters is call-only.
        let signature_only = func.body.stmts.is_empty();
        let fresh: Vec<bool> = func
            .params
            .iter()
            .map(|p| !signature_only && matches!(p.ty, Type::Fn(..)))
            .collect();
        match table.get_mut(&func.name) {
            Some(known) if known.len() == fresh.len() => {
                for (k, f) in known.iter_mut().zip(fresh) {
                    *k = *k && f;
                }
            }
            Some(known) => known.iter_mut().for_each(|k| *k = false),
            None => {
                table.insert(func.name.clone(), fresh);
            }
        }
    }
    loop {
        let mut changed = false;
        for func in &functions {
            for (i, param) in func.params.iter().enumerate() {
                if !table.get(&func.name).is_some_and(|ps| ps[i]) {
                    continue;
                }
                if kept_in_block(&param.name, &func.body, &table) {
                    if let Some(ps) = table.get_mut(&func.name) {
                        ps[i] = false;
                    }
                    changed = true;
                }
            }
        }
        if !changed {
            return table;
        }
    }
}

/// True when a mention of `name` in `block` may keep it.
fn kept_in_block(name: &str, block: &Block, table: &HashMap<String, Vec<bool>>) -> bool {
    block
        .stmts
        .iter()
        .any(|stmt| kept_in_stmt(name, stmt, table))
}

fn kept_in_stmt(name: &str, stmt: &Stmt, table: &HashMap<String, Vec<bool>>) -> bool {
    let e = |expr: &Expr| kept(name, expr, table);
    let b = |block: &Block| kept_in_block(name, block, table);
    match stmt {
        Stmt::Let { init, .. } | Stmt::LetTuple { init, .. } => e(init),
        Stmt::Assign { value, .. } | Stmt::Echo { value, .. } | Stmt::Return { value, .. } => {
            e(value)
        }
        Stmt::PlaceAssign { path, value, .. } => {
            path.iter().any(|step| match step {
                Step::Index(index) => e(index),
                Step::Field { .. } => false,
            }) || e(value)
        }
        Stmt::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            e(cond)
                || b(then_branch)
                || match else_branch {
                    None => false,
                    Some(ElseBranch::Block(block)) => b(block),
                    Some(ElseBranch::If(inner)) => kept_in_stmt(name, inner, table),
                }
        }
        Stmt::Repeat { count, body, .. } => e(count) || b(body),
        Stmt::For { iter, body, .. } => e(iter) || b(body),
        Stmt::While { cond, body, .. } => e(cond) || b(body),
        Stmt::Expr { expr, .. } => e(expr),
        Stmt::Block { body, .. } => b(body),
        Stmt::Break { .. } | Stmt::Continue { .. } => false,
        Stmt::Match {
            subject,
            arms,
            else_arm,
            ..
        } => match_kept(name, subject, arms, else_arm, table),
    }
}

fn match_kept(
    name: &str,
    subject: &Expr,
    arms: &[MatchArm],
    else_arm: &Option<Block>,
    table: &HashMap<String, Vec<bool>>,
) -> bool {
    kept(name, subject, table)
        || arms.iter().any(|arm| {
            arm.guard.as_ref().is_some_and(|g| kept(name, g, table))
                || kept_in_block(name, &arm.body, table)
        })
        || else_arm
            .as_ref()
            .is_some_and(|block| kept_in_block(name, block, table))
}

fn is_name(expr: &Expr, name: &str) -> bool {
    matches!(expr, Expr::Name { name: n, .. } if n == name)
}

/// True when a mention of `name` in `expr` may keep it.
fn kept(name: &str, expr: &Expr, table: &HashMap<String, Vec<bool>>) -> bool {
    let e = |inner: &Expr| kept(name, inner, table);
    let all = |items: &[Expr]| items.iter().any(|inner| kept(name, inner, table));
    match expr {
        Expr::Name { name: n, .. } => n == name,
        // Calling it: only its arguments can keep it.
        Expr::Apply { callee, args, .. } if is_name(callee, name) => all(args),
        Expr::Apply { callee, args, .. } => e(callee) || all(args),
        // Passing it on, alone, to a call-only parameter of a declared function.
        Expr::Call { callee, args, .. } => {
            let params = match callee.as_ref() {
                Expr::Name { name: f, .. } => table.get(f),
                _ => None,
            };
            (!matches!(callee.as_ref(), Expr::Name { .. }) && e(callee))
                || args.iter().enumerate().any(|(i, arg)| {
                    let passed_on = is_name(arg, name)
                        && params.is_some_and(|ps| ps.get(i).copied().unwrap_or(false));
                    !passed_on && e(arg)
                })
        }
        // A closure that captures it keeps it.
        Expr::Lambda { captures, .. } => captures.iter().any(|c| c.name == name),
        Expr::Int { .. }
        | Expr::Float { .. }
        | Expr::Decimal { .. }
        | Expr::Bool { .. }
        | Expr::FuncRef { .. }
        | Expr::ConstRef { .. }
        | Expr::Error { .. } => false,
        Expr::Str { parts, .. } => parts.iter().any(|part| match part {
            StrPart::Expr(inner) => e(inner),
            StrPart::Text(_) => false,
        }),
        Expr::Unary { expr, .. }
        | Expr::Try { expr, .. }
        | Expr::TempRef { expr, .. }
        | Expr::Clone { expr, .. }
        | Expr::Borrow { expr, .. }
        | Expr::Field { recv: expr, .. } => e(expr),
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
        } => e(left) || e(right),
        Expr::Array { elems, .. } | Expr::Tuple { elems, .. } | Expr::SetLit { elems, .. } => {
            all(elems)
        }
        Expr::MapLit { entries, .. } => entries.iter().any(|(k, v)| e(k) || e(v)),
        Expr::Struct { fields, base, .. } => {
            fields.iter().any(|f| e(&f.value)) || base.as_deref().is_some_and(e)
        }
        Expr::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            e(cond)
                || kept_in_block(name, then_branch, table)
                || else_branch
                    .as_ref()
                    .is_some_and(|block| kept_in_block(name, block, table))
        }
        Expr::Match {
            subject,
            arms,
            else_arm,
            ..
        } => match_kept(name, subject, arms, else_arm, table),
    }
}
