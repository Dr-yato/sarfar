//! Formatting of `if` and `match` used as values (v0.22), and of closures
//! (v0.25), whose bodies follow the same rules.
//!
//! Short branches stay on one line: `if c { a } else { b }`. When any branch
//! has statements before its value, every branch gets its own lines. The text
//! is built once per branch, so nesting costs linear work per level.

use super::{fmt_expr, Printer};
use crate::ast::*;

/// One branch, printed once.
enum Branch {
    /// A single expression that fits on one line.
    Inline(String),
    /// Statements, one per line at one indent level, each ending in `\n`.
    Lines(String),
}

fn branch(block: &Block) -> Branch {
    if let [Stmt::Expr { expr, .. }] = block.stmts.as_slice() {
        let text = fmt_expr(expr, 0);
        if !text.contains('\n') {
            return Branch::Inline(text);
        }
        let mut lines = String::new();
        for line in text.lines() {
            if !line.is_empty() {
                lines.push_str("    ");
                lines.push_str(line);
            }
            lines.push('\n');
        }
        return Branch::Lines(lines);
    }
    Branch::Lines(branch_body(block))
}

/// The statements of a branch as lines at one indent level. Blank lines and
/// comments between them are dropped; comments are hoisted above the whole
/// expression by the statement that holds it.
fn branch_body(block: &Block) -> String {
    let mut printer = Printer {
        lines: Vec::new(),
        on_line: Default::default(),
        comments: Vec::new(),
        used: Vec::new(),
        out: String::new(),
        indent: 0,
        cap: usize::MAX,
    };
    printer.print_body(block);
    printer.out
}

/// `else if`: a block holding only an `if`, spanning exactly that `if`.
fn else_if_of(block: &Block) -> Option<&Expr> {
    match block.stmts.as_slice() {
        [Stmt::Expr {
            expr: inner @ Expr::If { .. },
            ..
        }] if block.span == inner.span() => Some(inner),
        _ => None,
    }
}

/// `if` as a value, with its `else if` links and final `else`.
pub(super) fn fmt_if_value(
    cond: &Expr,
    then_branch: &Block,
    else_branch: &Option<Block>,
) -> String {
    let mut links: Vec<(String, Branch)> = vec![(fmt_expr(cond, 0), branch(then_branch))];
    let mut last_else: Option<Branch> = None;
    let mut next = else_branch.as_ref();
    while let Some(block) = next {
        match else_if_of(block) {
            Some(Expr::If {
                cond,
                then_branch,
                else_branch,
                ..
            }) => {
                links.push((fmt_expr(cond, 0), branch(then_branch)));
                next = else_branch.as_ref();
            }
            _ => {
                last_else = Some(branch(block));
                next = None;
            }
        }
    }
    let one_line = links
        .iter()
        .map(|(cond, branch)| (!cond.contains('\n'), branch))
        .chain(last_else.iter().map(|branch| (true, branch)))
        .all(|(short_cond, branch)| short_cond && matches!(branch, Branch::Inline(_)));
    let mut out = String::new();
    for (i, (cond, branch)) in links.iter().enumerate() {
        out.push_str(if i == 0 { "if " } else { " else if " });
        out.push_str(cond);
        push_block(&mut out, branch, one_line);
    }
    if let Some(branch) = &last_else {
        out.push_str(" else");
        push_block(&mut out, branch, one_line);
    }
    out
}

fn push_block(out: &mut String, branch: &Branch, one_line: bool) {
    match branch {
        Branch::Inline(text) if one_line => {
            out.push_str(" { ");
            out.push_str(text);
            out.push_str(" }");
        }
        Branch::Inline(text) => {
            out.push_str(" {\n    ");
            out.push_str(text);
            out.push_str("\n}");
        }
        Branch::Lines(lines) => {
            out.push_str(" {\n");
            out.push_str(lines);
            out.push('}');
        }
    }
}

/// A closure (v0.25): `fn(n: int) -> int { n * 2 }` when its body is one
/// short value, otherwise one statement per line, like a branch.
/// A closure, with `-> type` only when it was written (v0.45).
pub(super) fn fmt_lambda(params: &str, ret: Option<&Type>, body: &Block) -> String {
    let body = branch(body);
    let one_line = matches!(body, Branch::Inline(_));
    let mut out = match ret {
        Some(ret) => format!("fn({params}) -> {ret}"),
        None => format!("fn({params})"),
    };
    push_block(&mut out, &body, one_line);
    out
}

/// `match` as a value: one arm per line, short arms on one line.
pub(super) fn fmt_match_value(
    subject: &Expr,
    arms: &[MatchArm],
    else_arm: &Option<Block>,
) -> String {
    let mut out = format!("match {} {{\n", fmt_expr(subject, 0));
    for arm in arms {
        push_arm(&mut out, &arm_header(arm), &branch(&arm.body));
    }
    if let Some(block) = else_arm {
        push_arm(&mut out, "else", &branch(block));
    }
    out.push('}');
    out
}

/// `field`, `field: name`, or `field: pattern` (v0.31), comma-separated.
fn fmt_bindings(bindings: &[PatBinding]) -> String {
    bindings
        .iter()
        .map(|b| match &b.pattern {
            Pattern::Name { name, .. } if *name == b.field => b.field.clone(),
            Pattern::Wildcard(_) if b.stands_alone() => "_".to_string(),
            pattern => format!("{}: {}", b.field, fmt_pattern(pattern, false)),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// A pattern as written. At the top of an arm, `Variant()` is `Variant`;
/// inside a field or a tuple pattern it keeps its parentheses, since a bare
/// name there binds.
pub(super) fn fmt_pattern(pattern: &Pattern, top: bool) -> String {
    match pattern {
        Pattern::Name { name, .. } => name.clone(),
        Pattern::Literal(literal) => fmt_expr(literal, 0),
        Pattern::Range {
            start,
            end,
            inclusive,
            ..
        } => {
            let bound = |b: &Option<Expr>| b.as_ref().map_or(String::new(), |e| fmt_expr(e, 0));
            let dots = if *inclusive { "..=" } else { ".." };
            format!("{}{dots}{}", bound(start), bound(end))
        }
        Pattern::Fields { name, fields, .. } if fields.is_empty() && top => name.clone(),
        Pattern::Fields { name, fields, .. } => format!("{name}({})", fmt_bindings(fields)),
        // `(a, 0, _)` (v0.37).
        Pattern::Tuple { elems, .. } => {
            let shown: Vec<String> = elems.iter().map(|e| fmt_pattern(e, false)).collect();
            format!("({})", shown.join(", "))
        }
        Pattern::Wildcard(_) => "_".to_string(),
        Pattern::Or { alts, .. } => alts
            .iter()
            .map(|alt| fmt_pattern(alt, top))
            .collect::<Vec<_>>()
            .join(" | "),
        Pattern::At { name, pattern, .. } => format!("{name} @ {}", fmt_pattern(pattern, top)),
    }
}

/// The pattern, then any guard (v0.27).
pub(super) fn arm_header(arm: &MatchArm) -> String {
    let mut header = fmt_pattern(&arm.pattern, true);
    if let Some(guard) = &arm.guard {
        header.push_str(" if ");
        header.push_str(&fmt_expr(guard, 0));
    }
    header
}

fn push_arm(out: &mut String, header: &str, branch: &Branch) {
    match branch {
        Branch::Inline(text) => out.push_str(&format!("    {header} {{ {text} }}\n")),
        Branch::Lines(lines) => {
            out.push_str(&format!("    {header} {{\n"));
            for line in lines.lines() {
                if line.is_empty() {
                    out.push('\n');
                } else {
                    out.push_str("    ");
                    out.push_str(line);
                    out.push('\n');
                }
            }
            out.push_str("    }\n");
        }
    }
}
