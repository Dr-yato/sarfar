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
            lines.push_str("    ");
            lines.push_str(line);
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
        comments: Vec::new(),
        used: Vec::new(),
        out: String::new(),
        indent: 0,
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
pub(super) fn fmt_lambda(params: &str, ret: &Type, body: &Block) -> String {
    let body = branch(body);
    let one_line = matches!(body, Branch::Inline(_));
    let mut out = format!("fn({params}) -> {ret}");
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
        .map(|b| match &b.sub {
            None if b.name == b.field => b.field.clone(),
            None => format!("{}: {}", b.field, b.name),
            Some(pattern) => format!("{}: {}", b.field, pattern_text(pattern)),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// A nested pattern as the formatter prints it: `0`, `None`,
/// `Some(value: n)`, and since v0.37 `(a, _)` and `_`.
pub(crate) fn pattern_text(pattern: &Pattern) -> String {
    match pattern {
        Pattern::Literal(literal) => fmt_expr(literal, 0),
        Pattern::Fields { name, fields, .. } if fields.is_empty() => name.clone(),
        Pattern::Fields { name, fields, .. } => format!("{name}({})", fmt_bindings(fields)),
        Pattern::Tuple { elems, .. } => tuple_text(elems),
        Pattern::Wildcard(_) => "_".to_string(),
    }
}

/// `(a, 0, _)`: the elements of a tuple pattern (v0.37).
fn tuple_text(elems: &[PatBinding]) -> String {
    let shown: Vec<String> = elems
        .iter()
        .map(|elem| match &elem.sub {
            None => elem.name.clone(),
            Some(pattern) => pattern_text(pattern),
        })
        .collect();
    format!("({})", shown.join(", "))
}

/// `Variant(fields)`, a literal, a tuple (v0.37), or a name, then any
/// guard (v0.27).
pub(super) fn arm_header(arm: &MatchArm) -> String {
    let mut header = match &arm.literal {
        Some(literal) => fmt_expr(literal, 0),
        None if arm.tuple.is_some() => tuple_text(&arm.bindings),
        None => arm.variant.clone(),
    };
    if arm.tuple.is_none() && !arm.bindings.is_empty() {
        header.push_str(&format!("({})", fmt_bindings(&arm.bindings)));
    }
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
