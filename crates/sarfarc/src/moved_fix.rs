//! The fixes of `SFR-E0028` and `SFR-E0030` (v0.81): a `clone`, with the
//! line it goes on. A line is always one of the file the error is in.
//!
//! From v0.81 to v0.91 a list handed to a helper that only reads it had
//! another fix: to declare the helper's parameter a borrow. Such a program
//! is no longer refused (`lend.rs`), so what is left is a value that
//! something really takes.

use crate::diagnostics::{Diagnostic, ErrorId};
use crate::ownership::{Blame, Taker};
use crate::sources::local_line;

/// Write the fix of every `SFR-E0028` and `SFR-E0030` among `found`, which
/// come with the moves behind them.
pub(crate) fn write_fixes(found: Vec<(Diagnostic, Option<Blame>)>) -> Vec<Diagnostic> {
    found
        .into_iter()
        .map(|(mut diagnostic, blame)| {
            if let Some(blame) = blame {
                diagnostic.suggested_fix = Some(copy_it(&diagnostic, &blame));
            }
            diagnostic
        })
        .collect()
}

/// The fix that moves a copy, with the place it is written at.
fn copy_it(diagnostic: &Diagnostic, blame: &Blame) -> String {
    let Blame { name, moves, copy } = blame;
    let in_loop = diagnostic.id == ErrorId::MoveInLoop.code();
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
    let here = diagnostic.span.start.line;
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
