//! Last use of a borrow local (v0.9): the statement after which its loan
//! ends.

use std::collections::HashSet;

use crate::ast::*;

/// Index of the last statement in `stmts`, from `start` on, that mentions
/// `name` or a borrow local made from it (`r2 := &mut name`, `x := f(&name)`).
/// Mentions anywhere inside a statement count, so a use inside a loop keeps the
/// loan for the whole loop. Shadowing is not tracked; that only makes a loan
/// last longer, never shorter.
pub(super) fn last_use(
    stmts: &[Stmt],
    start: usize,
    name: &str,
    borrow_fns: &HashSet<String>,
) -> usize {
    let mut names: HashSet<String> = HashSet::from([name.to_string()]);
    let mut last = start;
    for (j, stmt) in stmts.iter().enumerate().skip(start + 1) {
        if stmt_uses(stmt, &mut names, borrow_fns) {
            last = j;
        }
    }
    last
}

/// True when `stmt` mentions any of `names`. Adds borrow locals made from one
/// of `names` to the set as it goes, in source order.
fn stmt_uses(stmt: &Stmt, names: &mut HashSet<String>, borrow_fns: &HashSet<String>) -> bool {
    match stmt {
        Stmt::Let { name, init, .. } => {
            let used = expr_uses(init, names, borrow_fns);
            if borrow_roots(init, borrow_fns)
                .iter()
                .any(|root| names.contains(root))
            {
                names.insert(name.clone());
            }
            used
        }
        Stmt::LetTuple { init, .. } => expr_uses(init, names, borrow_fns),
        Stmt::Assign { name, value, .. } => {
            names.contains(name) | expr_uses(value, names, borrow_fns)
        }
        Stmt::PlaceAssign {
            name, path, value, ..
        } => {
            let mut used = names.contains(name);
            for step in path {
                if let Step::Index(index) = step {
                    used |= expr_uses(index, names, borrow_fns);
                }
            }
            used | expr_uses(value, names, borrow_fns)
        }
        Stmt::Echo { value, .. } | Stmt::Return { value, .. } | Stmt::Expr { expr: value, .. } => {
            expr_uses(value, names, borrow_fns)
        }
        Stmt::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            let mut used = expr_uses(cond, names, borrow_fns);
            used |= block_uses(&then_branch.stmts, names, borrow_fns);
            match else_branch {
                Some(ElseBranch::Block(block)) => {
                    used |= block_uses(&block.stmts, names, borrow_fns)
                }
                Some(ElseBranch::If(inner)) => used |= stmt_uses(inner, names, borrow_fns),
                None => {}
            }
            used
        }
        Stmt::Repeat { count, body, .. } => {
            expr_uses(count, names, borrow_fns) | block_uses(&body.stmts, names, borrow_fns)
        }
        Stmt::For { iter, body, .. } => {
            expr_uses(iter, names, borrow_fns) | block_uses(&body.stmts, names, borrow_fns)
        }
        Stmt::Block { body, .. } => block_uses(&body.stmts, names, borrow_fns),
        Stmt::While { cond, body, .. } => {
            expr_uses(cond, names, borrow_fns) | block_uses(&body.stmts, names, borrow_fns)
        }
        Stmt::Break { .. } | Stmt::Continue { .. } => false,
        Stmt::Match {
            subject,
            arms,
            else_arm,
            ..
        } => {
            let mut used = expr_uses(subject, names, borrow_fns);
            for arm in arms {
                if let Some(guard) = &arm.guard {
                    used |= expr_uses(guard, names, borrow_fns);
                }
                used |= block_uses(&arm.body.stmts, names, borrow_fns);
            }
            if let Some(block) = else_arm {
                used |= block_uses(&block.stmts, names, borrow_fns);
            }
            used
        }
    }
}

fn block_uses(stmts: &[Stmt], names: &mut HashSet<String>, borrow_fns: &HashSet<String>) -> bool {
    let mut used = false;
    for stmt in stmts {
        used |= stmt_uses(stmt, names, borrow_fns);
    }
    used
}

fn expr_uses(expr: &Expr, names: &mut HashSet<String>, borrow_fns: &HashSet<String>) -> bool {
    match expr {
        Expr::Name { name, .. } => names.contains(name),
        Expr::Int { .. }
        | Expr::Float { .. }
        | Expr::Decimal { .. }
        | Expr::Bool { .. }
        | Expr::Error { .. }
        | Expr::FuncRef { .. }
        | Expr::ConstRef { .. } => false,
        // A closure uses what it captures, when it is made (v0.25).
        Expr::Lambda { captures, .. } => captures.iter().any(|c| names.contains(&c.name)),
        Expr::Apply { callee, args, .. } => {
            let mut used = expr_uses(callee, names, borrow_fns);
            for arg in args {
                used |= expr_uses(arg, names, borrow_fns);
            }
            used
        }
        Expr::Str { parts, .. } => {
            let mut used = false;
            for part in parts {
                if let StrPart::Expr(inner) = part {
                    used |= expr_uses(inner, names, borrow_fns);
                }
            }
            used
        }
        Expr::Unary { expr, .. }
        | Expr::Clone { expr, .. }
        | Expr::Borrow { expr, .. }
        | Expr::Try { expr, .. }
        | Expr::TempRef { expr, .. } => expr_uses(expr, names, borrow_fns),
        Expr::Binary { left, right, .. }
        | Expr::Range {
            start: left,
            end: right,
            ..
        } => expr_uses(left, names, borrow_fns) | expr_uses(right, names, borrow_fns),
        Expr::Call { callee, args, .. } => {
            let mut used = expr_uses(callee, names, borrow_fns);
            for arg in args {
                used |= expr_uses(arg, names, borrow_fns);
            }
            used
        }
        Expr::Index { recv, index, .. } => {
            expr_uses(recv, names, borrow_fns) | expr_uses(index, names, borrow_fns)
        }
        Expr::Field { recv, .. } => expr_uses(recv, names, borrow_fns),
        Expr::Array { elems, .. } | Expr::Tuple { elems, .. } | Expr::SetLit { elems, .. } => {
            let mut used = false;
            for elem in elems {
                used |= expr_uses(elem, names, borrow_fns);
            }
            used
        }
        Expr::Struct { fields, base, .. } => {
            let mut used = base
                .as_ref()
                .is_some_and(|b| expr_uses(b, names, borrow_fns));
            for field in fields {
                used |= expr_uses(&field.value, names, borrow_fns);
            }
            used
        }
        Expr::MapLit { entries, .. } => {
            let mut used = false;
            for (key, value) in entries {
                used |= expr_uses(key, names, borrow_fns);
                used |= expr_uses(value, names, borrow_fns);
            }
            used
        }
        // A branch is a block: a use anywhere inside it counts.
        Expr::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            let mut used = expr_uses(cond, names, borrow_fns);
            used |= block_uses(&then_branch.stmts, names, borrow_fns);
            if let Some(block) = else_branch {
                used |= block_uses(&block.stmts, names, borrow_fns);
            }
            used
        }
        Expr::Match {
            subject,
            arms,
            else_arm,
            ..
        } => {
            let mut used = expr_uses(subject, names, borrow_fns);
            for arm in arms {
                if let Some(guard) = &arm.guard {
                    used |= expr_uses(guard, names, borrow_fns);
                }
                used |= block_uses(&arm.body.stmts, names, borrow_fns);
            }
            if let Some(block) = else_arm {
                used |= block_uses(&block.stmts, names, borrow_fns);
            }
            used
        }
    }
}

/// Bindings a borrow initializer lends: the root of `&place`, or the roots of
/// every loan passed into a borrow-returning call.
fn borrow_roots(expr: &Expr, borrow_fns: &HashSet<String>) -> Vec<String> {
    match expr {
        Expr::Borrow { expr, .. } => place_parts(expr)
            .map(|(name, _, _)| vec![name.to_string()])
            .unwrap_or_default(),
        Expr::Call { callee, args, .. } => match callee.as_ref() {
            Expr::Name { name, .. } if borrow_fns.contains(name) => args
                .iter()
                .flat_map(|arg| borrow_roots(arg, borrow_fns))
                .collect(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}
