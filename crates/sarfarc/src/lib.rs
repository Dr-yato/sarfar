//! SARFAR compiler library (`sarfarc`) v0.14.
//!
//! Pipeline implemented here:
//!
//! `source -> lexer -> parser -> AST -> static type check -> move and borrow check -> interpreter`
//!
//! The interpreter is a temporary prototype so programs can run. It is not a
//! native compiler, not an LLVM backend, and not a transpiler. IR, optimization,
//! and code generation are later phases. See `docs/roadmap.md`.
//!
//! Human diagnostics and `--output json` are two renderings of the same
//! [`Diagnostic`] values.

#![forbid(unsafe_code)]

pub mod ast;
pub mod check;
pub mod diagnostics;
pub mod interpreter;
pub mod lexer;
pub mod ownership;
pub mod parser;
pub mod pretty;
pub mod span;
pub mod types;

pub use diagnostics::{
    io_diagnostic, render_human, report_exit_code, Category, Diagnostic, Report, Severity,
};
pub use span::{Pos, Span};

use ast::Program;
use ast::Type;
use interpreter::execute;
use lexer::lex;
use ownership::check_moves;
use parser::parse;
use pretty::format_program;

pub use types::{typecheck, TypeCheck};

/// Crate version. The CLI prints this from `sarfar --version`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Lex, parse, typecheck, and move-check `source`. Does not execute it.
pub fn check_source(path: &str, source: &str) -> Report {
    match compile(path, source) {
        Ok(_) => Report::success(""),
        Err(diagnostics) => Report::failure("", diagnostics),
    }
}

/// Lex, parse, typecheck, move-check, and interpret `source`.
///
/// Output already produced by `echo` is kept in [`Report::stdout`] when a
/// runtime diagnostic stops the program. Static errors leave `stdout` empty
/// because the program is not started.
pub fn run_source(path: &str, source: &str) -> Report {
    let (program, types) = match compile(path, source) {
        Ok(compiled) => compiled,
        Err(diagnostics) => return Report::failure("", diagnostics),
    };
    let exec = execute(path, source, &program, &types);
    if exec.diagnostics.is_empty() {
        Report::success(exec.stdout)
    } else {
        Report::failure(exec.stdout, exec.diagnostics)
    }
}

/// Parse `source` and pretty-print it.
///
/// Comments are kept. Runs of blank lines collapse to one blank line. A lex or
/// parse error is returned as a report and nothing is printed. Type errors do
/// not block formatting.
pub fn format_source(path: &str, source: &str) -> Result<String, Report> {
    let lexed = lex(path, source);
    if !lexed.diagnostics.is_empty() {
        return Err(Report::failure("", lexed.diagnostics));
    }
    let parsed = parse(path, source, lexed.tokens);
    if !parsed.diagnostics.is_empty() {
        return Err(Report::failure("", parsed.diagnostics));
    }
    Ok(format_program(&parsed.program, source, &lexed.comments))
}

/// Lex, parse, and run the type pass.
///
/// Lex or parse errors are `Err` and carry no expression types. A program that
/// only fails type checking is `Ok` with diagnostics and one type per expression.
pub fn analyze_source(path: &str, source: &str) -> Result<Analysis, Vec<Diagnostic>> {
    let lexed = lex(path, source);
    if !lexed.diagnostics.is_empty() {
        return Err(lexed.diagnostics);
    }
    let parsed = parse(path, source, lexed.tokens);
    if !parsed.diagnostics.is_empty() {
        return Err(parsed.diagnostics);
    }
    let typed = typecheck(path, source, &parsed.program);
    Ok(Analysis {
        diagnostics: typed.diagnostics,
        expr_types: typed.expr_types,
    })
}

/// Result of [`analyze_source`] after a successful parse.
pub struct Analysis {
    pub diagnostics: Vec<Diagnostic>,
    pub expr_types: Vec<Type>,
}

fn compile(
    path: &str,
    source: &str,
) -> Result<(Program, std::collections::HashMap<Span, Type>), Vec<diagnostics::Diagnostic>> {
    let lexed = lex(path, source);
    if !lexed.diagnostics.is_empty() {
        return Err(lexed.diagnostics);
    }
    let parsed = parse(path, source, lexed.tokens);
    if !parsed.diagnostics.is_empty() {
        return Err(parsed.diagnostics);
    }
    let typed = types::typecheck(path, source, &parsed.program);
    if !typed.diagnostics.is_empty() {
        return Err(typed.diagnostics);
    }
    // Later passes run the program with method calls rewritten (v0.14).
    let moves = check_moves(path, source, &typed.program, &typed.types_by_span);
    if !moves.is_empty() {
        return Err(moves);
    }
    Ok((typed.program, typed.types_by_span))
}
