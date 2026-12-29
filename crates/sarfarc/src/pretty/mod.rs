//! Canonical formatter for the SARFAR subset.
//!
//! Prints the AST with a fixed indent and spacing, keeps `//` comments, and
//! collapses runs of blank lines to a single blank line. Formatting twice is
//! the same as formatting once.
//!
//! A comment on the same line as code stays at the end of that printed line.
//! A comment on its own line stays on its own line. Comments that sit inside a
//! construct printed on one line (a wrapped call, a wrapped signature) move
//! to the lines just above that construct. A `///` that documents nothing is
//! written as `//` (v0.94), so a comment that moves is never a doc comment.
//! Blank lines inside those one-line constructs are removed; blank lines
//! between statements and items collapse to one.

use std::collections::HashMap;

use crate::ast::*;
use crate::lexer::Comment;
use crate::span::Span;

mod values;

use values::{fmt_if_value, fmt_lambda, fmt_match_value};

/// `a..b` (v0.58 as a value): looser than `+`, tighter than comparisons.
const RANGE_PREC: u8 = 5;
const UNARY_PREC: u8 = 8;
const POSTFIX_PREC: u8 = 9;

/// How much larger than its source a formatted file may be (limits): four
/// times, and 16 MiB besides. Indentation is what grows a file: blocks
/// nested 900 deep in 1 MiB wrote 1.9 GB.
pub fn max_formatted(source: &str) -> usize {
    source.len().saturating_mul(4).saturating_add(16 << 20)
}

pub fn format_program(program: &Program, source: &str, comments: &[Comment]) -> String {
    format_program_capped(program, source, comments).unwrap_or_default()
}

/// [`format_program`], or `None` when the result would be larger than
/// [`max_formatted`]: past it, no more indentation is written, so the
/// work stops growing, and the result is dropped.
pub fn format_program_capped(
    program: &Program,
    source: &str,
    comments: &[Comment],
) -> Option<String> {
    let mut on_line = HashMap::with_capacity(comments.len());
    for (index, comment) in comments.iter().enumerate() {
        on_line.entry(comment.span.start.line).or_insert(index);
    }
    let mut printer = Printer {
        lines: source_lines(source),
        on_line,
        comments: crate::docs::canonical(&program.items, source, comments),
        used: vec![false; comments.len()],
        out: String::new(),
        indent: 0,
        cap: max_formatted(source),
    };
    printer
        .comments
        .sort_by_key(|comment| (comment.span.start.line, comment.span.start.column));
    let mut prev_end = 0u32;
    for item in &program.items {
        let (start, end) = item_bounds(item);
        printer.emit_gap(prev_end, start);
        printer.print_item(item);
        prev_end = end;
    }
    let last = printer.lines.len() as u32;
    printer.emit_gap(prev_end, last + 1);
    if !printer.out.ends_with('\n') {
        printer.out.push('\n');
    }
    (printer.out.len() <= printer.cap).then_some(printer.out)
}

struct Printer {
    lines: Vec<String>,
    /// The comment of a line, by its index.
    on_line: HashMap<u32, usize>,
    comments: Vec<Comment>,
    used: Vec<bool>,
    out: String,
    indent: usize,
    /// [`max_formatted`] of the source: past it no indentation is written.
    cap: usize,
}

impl Printer {
    fn print_item(&mut self, item: &Item) {
        match item {
            Item::Main(main) => self.print_header_block("main", &main.body),
            // `const NAME: type := value` (v0.36).
            Item::Const(decl) => {
                let mut line = format!("{}const {}", pub_prefix(decl.public), decl.name);
                if let Some(ty) = &decl.ty {
                    line.push_str(&format!(": {ty}"));
                }
                line.push_str(&format!(" := {}", self.fmt(&decl.init)));
                self.simple(decl.span, &line);
            }
            Item::Test(test) => {
                let header = format!("test \"{}\"", escape_source(&test.name));
                self.print_header_block(&header, &test.body);
            }
            // `as name` (v0.53), `pub` and `(names)` (v0.60), on one line,
            // in the order written; comments inside a list that spanned
            // lines go above it.
            Item::Import(import) => self.simple(import.span, &import.text()),
            // `@allow(read: "dir")` on one line (v0.52).
            Item::Allow(decl) => self.simple(decl.span, &decl.text()),
            Item::Impl(block) => {
                self.write_indent();
                match &block.trait_name {
                    Some((trait_name, _)) => self
                        .out
                        .push_str(&format!("impl {trait_name} for {} {{", block.type_name)),
                    None => self.out.push_str(&format!("impl {} {{", block.type_name)),
                }
                self.append_trailing_line(block.span.start.line);
                self.out.push('\n');
                self.indent += 1;
                let mut prev = block.span.start.line;
                for method in &block.methods {
                    self.emit_gap(prev, method.span.start.line);
                    self.print_item(&Item::Function(method.clone()));
                    prev = last_line(method.span);
                }
                self.emit_gap(prev, last_line(block.span));
                self.indent -= 1;
                self.write_indent();
                self.out.push('}');
                self.append_trailing_line(last_line(block.span));
                self.out.push('\n');
            }
            Item::Trait(decl) => self.print_trait(decl),
            Item::Function(func) => {
                // A comment after `@entry`, or between it and the function,
                // goes above it.
                if let Some(mark) = func.entry {
                    self.lift_trailing(mark.start.line);
                    self.hoist_between(mark.start.line, func.span.start.line);
                }
                let header = format!(
                    "{}{}{}({}){}",
                    pub_prefix(func.public),
                    func.name,
                    bounded_type_params(&func.type_params, &func.bounds),
                    param_list(&func.params),
                    func.ret.arrow()
                );
                if func.contracts.is_empty() {
                    self.hoist_between(func.span.start.line, func.body.span.start.line);
                } else {
                    // A comment after a clause stays on the clause's line.
                    self.hoist_around_clauses(
                        func.span.start.line,
                        func.body.span.start.line,
                        &func.contracts,
                    );
                }
                if func.span.start.line != func.body.span.start.line {
                    self.lift_trailing(func.span.start.line);
                }
                // `@entry` on a line of its own (v0.78), below every comment
                // that moves above the function, so that formatting again
                // changes nothing.
                if func.entry.is_some() {
                    self.write_indent();
                    self.out.push_str("@entry\n");
                }
                self.print_contract_block(&header, &func.contracts, Some(&func.body));
            }
            Item::Struct(decl) => self.print_struct(decl),
            Item::Enum(decl) => self.print_enum(decl),
        }
    }

    /// One signature per line.
    fn print_trait(&mut self, decl: &TraitDecl) {
        self.write_indent();
        self.out.push_str(&format!(
            "{}trait {} {{",
            pub_prefix(decl.public),
            decl.name
        ));
        self.append_trailing_line(decl.span.start.line);
        self.out.push('\n');
        self.indent += 1;
        let mut prev = decl.span.start.line;
        for method in &decl.methods {
            self.emit_gap(prev, method.span.start.line);
            let header = format!(
                "{}({}){}",
                method.name,
                param_list(&method.params),
                method.ret.arrow()
            );
            if !method.contracts.is_empty() {
                let end = method
                    .body
                    .as_ref()
                    .map_or(last_line(method.span) + 1, |body| body.span.start.line);
                self.hoist_around_clauses(method.span.start.line, end, &method.contracts);
                self.lift_trailing(method.span.start.line);
            }
            if let (true, Some(body)) = (method.contracts.is_empty(), &method.body) {
                self.hoist_header(method.span.start.line, body.span.start.line);
            }
            match &method.body {
                // A default method (v0.29).
                Some(body) => self.print_contract_block(&header, &method.contracts, Some(body)),
                None if !method.contracts.is_empty() => {
                    self.print_contract_block(&header, &method.contracts, None)
                }
                None => {
                    self.hoist_header(method.span.start.line, last_line(method.span));
                    self.write_indent();
                    self.out.push_str(&header);
                    self.append_trailing_line(last_line(method.span));
                    self.out.push('\n');
                }
            }
            prev = last_line(method.span);
        }
        self.emit_gap(prev, last_line(decl.span));
        self.indent -= 1;
        self.write_indent();
        self.out.push('}');
        self.append_trailing_line(last_line(decl.span));
        self.out.push('\n');
    }

    /// One variant per line, comma-separated, no trailing comma.
    fn print_enum(&mut self, decl: &EnumDecl) {
        self.write_indent();
        self.out.push_str(&format!(
            "{}enum {}{} {{",
            pub_prefix(decl.public),
            decl.name,
            type_params(&decl.type_params)
        ));
        self.append_trailing_line(decl.span.start.line);
        self.out.push('\n');
        self.indent += 1;
        let mut prev = decl.span.start.line;
        for (i, variant) in decl.variants.iter().enumerate() {
            let line = variant.span.start.line;
            self.emit_gap(prev, line);
            // Its fields go on one line, and what was between them above it.
            self.hoist_between(line, last_line(variant.span) + 1);
            self.write_indent();
            self.out.push_str(&variant.name);
            if !variant.fields.is_empty() {
                let fields = variant
                    .fields
                    .iter()
                    .map(|f| format!("{}: {}", f.name, f.ty))
                    .collect::<Vec<_>>()
                    .join(", ");
                self.out.push_str(&format!("({fields})"));
            }
            if i + 1 < decl.variants.len() {
                self.out.push(',');
            }
            if line != decl.span.start.line {
                self.append_trailing_line(line);
            }
            self.out.push('\n');
            prev = last_line(variant.span);
        }
        let end = last_line(decl.span);
        if end > prev {
            self.emit_gap(prev, end);
        }
        self.indent -= 1;
        self.write_indent();
        self.out.push('}');
        if end != prev {
            self.append_trailing_line(end);
        }
        self.out.push('\n');
    }

    /// One clause of a contract (v0.74) on its own line, at the current
    /// indent.
    fn print_contract(&mut self, clause: &Contract) {
        let text = format!("{} {}", clause.kind.word(), self.fmt(&clause.cond));
        // Like a statement: a comment on its first line stays there, and
        // one further down a condition of several lines goes above it.
        self.simple(clause.span, &text);
    }

    /// A function's header, its `requires` and `ensures` clauses (v0.74)
    /// one per line and one level in, and its body, whose `{` then stands
    /// on a line of its own. Without clauses the header and `{` share a
    /// line, as before. A trait method without a default has no body.
    fn print_contract_block(&mut self, header: &str, contracts: &[Contract], body: Option<&Block>) {
        if contracts.is_empty() {
            if let Some(block) = body {
                self.print_header_block(header, block);
            }
            return;
        }
        self.write_indent();
        self.out.push_str(header);
        self.out.push('\n');
        self.indent += 1;
        for clause in contracts {
            self.print_contract(clause);
        }
        self.indent -= 1;
        let Some(block) = body else {
            return;
        };
        self.write_indent();
        self.out.push('{');
        self.append_trailing_line(block.span.start.line);
        self.out.push('\n');
        self.print_body(block);
        self.write_indent();
        self.out.push('}');
        self.append_trailing_line(last_line(block.span));
        self.out.push('\n');
    }

    /// `end` is the line of the closing `}`.
    fn print_match(
        &mut self,
        subject: &Expr,
        arms: &[MatchArm],
        else_arm: &Option<Block>,
        end: u32,
    ) {
        let (first, last) = (subject.span().start.line, last_line(subject.span()));
        self.hoist_header(first, last);
        self.write_indent();
        self.out
            .push_str(&format!("match {} {{", self.fmt(subject)));
        self.append_trailing_line(last);
        self.out.push('\n');
        self.indent += 1;
        let mut prev = last;
        for arm in arms {
            self.emit_gap(prev, arm.span.start.line);
            self.hoist_header(arm.span.start.line, arm.body.span.start.line);
            let header = values::arm_header(arm);
            self.print_header_block(&header, &arm.body);
            prev = last_line(arm.body.span);
        }
        if let Some(block) = else_arm {
            self.emit_gap(prev, block.span.start.line);
            self.print_header_block("else", block);
            prev = last_line(block.span);
        }
        self.emit_gap(prev, end);
        self.indent -= 1;
        self.write_indent();
        self.out.push('}');
        self.append_trailing_line(end);
        self.out.push('\n');
    }

    /// One field per line, comma-separated, no trailing comma.
    fn print_struct(&mut self, decl: &StructDecl) {
        self.write_indent();
        self.out.push_str(&format!(
            "{}struct {}{} {{",
            pub_prefix(decl.public),
            decl.name,
            type_params(&decl.type_params)
        ));
        self.append_trailing_line(decl.span.start.line);
        self.out.push('\n');
        self.indent += 1;
        let mut prev = decl.span.start.line;
        for (i, field) in decl.fields.iter().enumerate() {
            let line = field.span.start.line;
            self.emit_gap(prev, line);
            // A default value goes on one line, and what was in it above.
            self.hoist_between(line, last_line(field.span) + 1);
            self.write_indent();
            self.out.push_str(&format!("{}: {}", field.name, field.ty));
            // A default value (v0.41).
            if let Some(default) = &field.default {
                self.out.push_str(" := ");
                self.out.push_str(&fmt_expr(default, 0));
            }
            if i + 1 < decl.fields.len() {
                self.out.push(',');
            }
            if line != decl.span.start.line {
                self.append_trailing_line(line);
            }
            self.out.push('\n');
            prev = last_line(field.span);
        }
        // `invariant cond` (v0.74), one per line, after the fields.
        for clause in &decl.invariants {
            let line = clause.span.start.line;
            self.emit_gap(prev, line);
            self.print_contract(clause);
            prev = last_line(clause.span);
        }
        let end = last_line(decl.span);
        if end > prev {
            self.emit_gap(prev, end);
        }
        self.indent -= 1;
        self.write_indent();
        self.out.push('}');
        if end != prev {
            self.append_trailing_line(end);
        }
        self.out.push('\n');
    }

    fn print_header_block(&mut self, header: &str, block: &Block) {
        self.write_indent();
        self.out.push_str(header);
        self.out.push_str(" {");
        self.append_trailing_line(block.span.start.line);
        self.out.push('\n');
        self.print_body(block);
        self.write_indent();
        self.out.push('}');
        self.append_trailing_line(last_line(block.span));
        self.out.push('\n');
    }

    fn print_body(&mut self, block: &Block) {
        self.indent += 1;
        let mut prev = block.span.start.line;
        for stmt in &block.stmts {
            let start = stmt.span().start.line;
            self.emit_gap(prev, start);
            self.print_stmt(stmt);
            prev = last_line(stmt.span());
        }
        self.emit_gap(prev, last_line(block.span));
        self.indent -= 1;
    }

    fn print_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let {
                mutable,
                name,
                ty,
                init,
                span,
                ..
            } => {
                let mut line = String::new();
                if *mutable {
                    line.push_str("mut ");
                }
                line.push_str(name);
                if let Some(ty) = ty {
                    line.push_str(": ");
                    line.push_str(&ty.to_string());
                }
                line.push_str(" := ");
                line.push_str(&self.fmt(init));
                self.simple(*span, &line);
            }
            // `(a, b) := t` (v0.32), `(a, (b, _)) := t` (v0.37).
            Stmt::LetTuple {
                mutable,
                pattern,
                init,
                span,
            } => {
                let prefix = if *mutable { "mut " } else { "" };
                let line = format!("{prefix}{} := {}", pattern_text(pattern), self.fmt(init));
                self.simple(*span, &line);
            }
            Stmt::Assign {
                name, value, span, ..
            } => {
                self.simple(*span, &format!("{name} = {}", self.fmt(value)));
            }
            Stmt::PlaceAssign {
                name,
                path,
                value,
                span,
                ..
            } => {
                let path: String = path
                    .iter()
                    .map(|step| match step {
                        Step::Index(index) => format!("[{}]", self.fmt(index)),
                        Step::Field { name, .. } => format!(".{name}"),
                    })
                    .collect();
                self.simple(*span, &format!("{name}{path} = {}", self.fmt(value)));
            }
            Stmt::Echo { value, span } => {
                self.simple(*span, &format!("echo({})", self.fmt(value)));
            }
            Stmt::Return { value, span } if value.is_nothing() => self.simple(*span, "return"),
            Stmt::Return { value, span } => {
                self.simple(*span, &format!("return {}", self.fmt(value)));
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => self.print_if(cond, then_branch, else_branch, false),
            Stmt::Block { body, .. } => {
                self.write_indent();
                self.out.push('{');
                self.append_trailing_line(body.span.start.line);
                self.out.push('\n');
                self.print_body(body);
                self.write_indent();
                self.out.push('}');
                self.append_trailing_line(last_line(body.span));
                self.out.push('\n');
            }
            Stmt::While { cond, body, .. } => {
                self.hoist_header(cond.span().start.line, body.span.start.line);
                self.write_indent();
                self.out.push_str("while ");
                self.out.push_str(&self.fmt(cond));
                self.out.push_str(" {");
                self.append_trailing_line(body.span.start.line);
                self.out.push('\n');
                self.print_body(body);
                self.write_indent();
                self.out.push('}');
                self.append_trailing_line(last_line(body.span));
                self.out.push('\n');
            }
            Stmt::Match {
                subject,
                arms,
                else_arm,
                span,
            } => self.print_match(subject, arms, else_arm, last_line(*span)),
            Stmt::Break { span } => self.simple(*span, "break"),
            Stmt::Continue { span } => self.simple(*span, "continue"),
            Stmt::Repeat { count, body, .. } => {
                self.hoist_header(count.span().start.line, body.span.start.line);
                self.write_indent();
                self.out.push_str("repeat ");
                self.out.push_str(&self.fmt(count));
                self.out.push_str(" {");
                self.append_trailing_line(body.span.start.line);
                self.out.push('\n');
                self.print_body(body);
                self.write_indent();
                self.out.push('}');
                self.append_trailing_line(last_line(body.span));
                self.out.push('\n');
            }
            Stmt::For {
                name,
                index,
                pattern,
                iter,
                body,
                span,
                ..
            } => {
                // A pattern may take lines too.
                self.hoist_header(span.start.line, body.span.start.line);
                self.write_indent();
                // `for (a, b) in ...` (v0.37): the pattern, not its hidden name.
                let element = match pattern {
                    Some(pattern) => pattern_text(pattern),
                    None => name.clone(),
                };
                let names = match index {
                    Some((index, _)) => format!("{index}, {element}"),
                    None => element,
                };
                self.out
                    .push_str(&format!("for {names} in {}", self.fmt(iter)));
                self.out.push_str(" {");
                self.append_trailing_line(body.span.start.line);
                self.out.push('\n');
                self.print_body(body);
                self.write_indent();
                self.out.push('}');
                self.append_trailing_line(last_line(body.span));
                self.out.push('\n');
            }
            Stmt::Expr { expr, span } => self.simple(*span, &self.fmt(expr)),
        }
    }

    fn print_if(
        &mut self,
        cond: &Expr,
        then_branch: &Block,
        else_branch: &Option<ElseBranch>,
        chained: bool,
    ) {
        if !chained {
            self.hoist_header(cond.span().start.line, then_branch.span.start.line);
            // What is in a later condition has no line of its own above it.
            let mut next = else_branch;
            while let Some(ElseBranch::If(inner)) = next {
                let Stmt::If {
                    cond,
                    then_branch,
                    else_branch,
                    ..
                } = inner.as_ref()
                else {
                    break;
                };
                self.hoist_header(cond.span().start.line, then_branch.span.start.line);
                next = else_branch;
            }
            self.write_indent();
        }
        self.out.push_str("if ");
        self.out.push_str(&self.fmt(cond));
        self.out.push_str(" {");
        self.append_trailing_line(then_branch.span.start.line);
        self.out.push('\n');
        self.print_body(then_branch);
        self.write_indent();
        self.out.push('}');
        match else_branch {
            None => {
                self.append_trailing_line(last_line(then_branch.span));
                self.out.push('\n');
            }
            Some(ElseBranch::Block(block)) => {
                self.out.push_str(" else {");
                self.append_trailing_line(last_line(then_branch.span));
                if block.span.start.line != last_line(then_branch.span) {
                    self.append_trailing_line(block.span.start.line);
                }
                self.out.push('\n');
                self.print_body(block);
                self.write_indent();
                self.out.push('}');
                self.append_trailing_line(last_line(block.span));
                self.out.push('\n');
            }
            Some(ElseBranch::If(inner)) => {
                self.out.push_str(" else ");
                if let Stmt::If {
                    cond,
                    then_branch,
                    else_branch,
                    ..
                } = inner.as_ref()
                {
                    self.print_if(cond, then_branch, else_branch, true);
                }
            }
        }
    }

    fn simple(&mut self, span: Span, text: &str) {
        let start = span.start.line;
        let end = last_line(span);
        if end > start {
            self.hoist_between(start, end + 1);
        }
        self.write_indent();
        // A comment on the first source line stays on the first printed line,
        // even when the text (a multi-line `if` or `match`) has more.
        match text.split_once('\n') {
            Some((first, rest)) => {
                self.out.push_str(first);
                self.append_trailing_line(start);
                self.out.push('\n');
                self.out.push_str(rest);
            }
            None => {
                self.out.push_str(text);
                self.append_trailing_line(start);
            }
        }
        self.out.push('\n');
    }

    /// Own-line comments and continuation-line trailing comments on
    /// `after_line + 1 .. before_line` (exclusive of `before_line`).
    fn hoist_between(&mut self, after_line: u32, before_line: u32) {
        if before_line <= after_line.saturating_add(1) {
            return;
        }
        for line in (after_line + 1)..before_line {
            let trailing = self.trailing_index(line).is_some() && line != after_line;
            if self.own_comment(line) || trailing {
                self.emit_comment(line);
            }
        }
    }

    /// The comments in a header that takes the lines from `first` to `last`
    /// and is printed on one, but for one behind its `{`.
    fn hoist_header(&mut self, first: u32, last: u32) {
        if first < last {
            self.lift_trailing(first);
            self.hoist_between(first, last);
        }
    }

    /// [`Printer::hoist_between`] for a header with contract clauses
    /// (v0.74): every comment between the header and the body goes above
    /// the header, except one after the first line of a clause, which
    /// stays on that clause's line.
    fn hoist_around_clauses(&mut self, after_line: u32, before_line: u32, clauses: &[Contract]) {
        for line in (after_line + 1)..before_line {
            let on_clause = clauses.iter().any(|c| c.span.start.line == line);
            if self.own_comment(line) || (self.trailing_index(line).is_some() && !on_clause) {
                self.emit_comment(line);
            }
        }
    }

    fn emit_gap(&mut self, after_line: u32, before_line: u32) {
        // A printer for the inside of an expression has no source to read
        // blank lines from.
        if self.lines.is_empty() || before_line <= after_line.saturating_add(1) {
            return;
        }
        let mut blank_run = false;
        for line in (after_line + 1)..before_line {
            if self.own_comment(line) {
                if blank_run {
                    self.out.push('\n');
                    blank_run = false;
                }
                self.emit_comment(line);
            } else {
                blank_run = self.line_blank(line);
            }
        }
        if blank_run {
            self.out.push('\n');
        }
    }

    fn emit_comment(&mut self, line: u32) {
        let Some(index) = self.comment_on(line) else {
            return;
        };
        if self.used[index] {
            return;
        }
        self.used[index] = true;
        self.write_indent();
        self.out.push_str(&self.comments[index].text);
        self.out.push('\n');
    }

    fn lift_trailing(&mut self, line: u32) {
        if self.trailing_index(line).is_some() {
            self.emit_comment(line);
        }
    }

    fn append_trailing_line(&mut self, line: u32) {
        if self.own_comment(line) {
            return;
        }
        let Some(index) = self.trailing_index(line) else {
            return;
        };
        if self.used[index] {
            return;
        }
        self.used[index] = true;
        self.out.push(' ');
        self.out.push_str(&self.comments[index].text);
    }

    fn own_comment(&self, line: u32) -> bool {
        self.comment_on(line).is_some() && self.line_text(line).trim_start().starts_with("//")
    }

    fn trailing_index(&self, line: u32) -> Option<usize> {
        let index = self.comment_on(line)?;
        if self.used[index] || self.own_comment(line) {
            None
        } else {
            Some(index)
        }
    }

    fn comment_on(&self, line: u32) -> Option<usize> {
        self.on_line.get(&line).copied()
    }

    fn line_blank(&self, line: u32) -> bool {
        self.line_text(line).trim().is_empty()
    }

    fn line_text(&self, line: u32) -> &str {
        if line == 0 {
            return "";
        }
        self.lines
            .get((line - 1) as usize)
            .map(String::as_str)
            .unwrap_or("")
    }

    /// An expression as text. A multi-line one (an `if` or `match` with
    /// statements in its branches) continues at the current indent.
    fn fmt(&self, expr: &Expr) -> String {
        let pad = if self.out.len() > self.cap {
            String::new()
        } else {
            "    ".repeat(self.indent)
        };
        let text = fmt_expr(expr, 0);
        // An empty line, of a text over several lines (v0.92), stays one.
        let mut out = String::with_capacity(text.len());
        for (at, line) in text.split('\n').enumerate() {
            if at > 0 {
                out.push('\n');
                if !line.is_empty() {
                    out.push_str(&pad);
                }
            }
            out.push_str(line);
        }
        out
    }

    fn write_indent(&mut self) {
        if self.out.len() > self.cap {
            return;
        }
        for _ in 0..self.indent {
            self.out.push_str("    ");
        }
    }
}

fn item_bounds(item: &Item) -> (u32, u32) {
    match item {
        Item::Main(main) => (main.span.start.line, last_line(main.body.span)),
        Item::Const(decl) => (decl.span.start.line, last_line(decl.span)),
        Item::Test(test) => (test.span.start.line, last_line(test.body.span)),
        Item::Function(func) => (
            func.entry
                .map_or(func.span.start.line, |mark| mark.start.line),
            last_line(func.span),
        ),
        Item::Struct(decl) => (decl.span.start.line, last_line(decl.span)),
        Item::Enum(decl) => (decl.span.start.line, last_line(decl.span)),
        Item::Impl(block) => (block.span.start.line, last_line(block.span)),
        Item::Trait(decl) => (decl.span.start.line, last_line(decl.span)),
        Item::Import(import) => (import.span.start.line, last_line(import.span)),
        Item::Allow(decl) => (decl.span.start.line, last_line(decl.span)),
    }
}

/// `[A, B]`, or nothing for a non-generic item.
/// `pub ` before a public item (v0.53), or nothing.
fn pub_prefix(public: bool) -> &'static str {
    if public {
        "pub "
    } else {
        ""
    }
}

fn type_params(params: &[(String, Span)]) -> String {
    if params.is_empty() {
        return String::new();
    }
    let names: Vec<&str> = params.iter().map(|(name, _)| name.as_str()).collect();
    format!("[{}]", names.join(", "))
}

/// `[A: Trait + Other, B]`, or nothing for a function without type parameters.
pub(crate) fn bounded_type_params(params: &[(String, Span)], bounds: &[Bound]) -> String {
    if params.is_empty() {
        return String::new();
    }
    let shown: Vec<String> = params
        .iter()
        .map(|(name, _)| {
            let traits: Vec<&str> = bounds
                .iter()
                .filter(|b| b.param == *name)
                .map(|b| b.trait_name.as_str())
                .collect();
            if traits.is_empty() {
                name.clone()
            } else {
                format!("{name}: {}", traits.join(" + "))
            }
        })
        .collect();
    format!("[{}]", shown.join(", "))
}

fn param_list(params: &[Param]) -> String {
    params
        .iter()
        .map(|param| format!("{}: {}", param.name, param.ty))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A closure's parameters as written: a type only where one was (v0.45).
fn closure_param_list(params: &[ClosureParam]) -> String {
    params
        .iter()
        .map(|param| match &param.ty {
            Some(ty) => format!("{}: {ty}", param.name),
            None => param.name.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn last_line(span: Span) -> u32 {
    if span.end.column <= 1 && span.end.line > span.start.line {
        span.end.line - 1
    } else {
        span.end.line
    }
}

/// The source's lines, by the lexer's line breaks (v0.47: a lone `\r` too).
/// A final line break ends the last line; it does not start a blank one.
fn source_lines(source: &str) -> Vec<String> {
    crate::lines::lines(source).map(str::to_string).collect()
}

/// Source text of an expression, as the formatter prints it. Used in hints.
pub fn expr_text(expr: &Expr) -> String {
    fmt_expr(expr, 0)
}

/// A pattern as the formatter writes it, for diagnostics (v0.42), and the
/// tuple pattern of `for (a, b) in ...` and `(a, b) := ...` (v0.37).
pub fn pattern_text(pattern: &Pattern) -> String {
    values::fmt_pattern(pattern, false)
}

/// [`expr_text`] for one side of `==`: parenthesised when it is itself a
/// comparison or looser, so `left == right` reads unambiguously (v0.24).
pub fn operand_text(expr: &Expr) -> String {
    fmt_expr(expr, BinOp::Eq.precedence() + 1)
}

/// [`expr_text`] for a factor of `*` (v0.71), parenthesised when it binds
/// looser; `right` for the right-hand factor, which `/` must not follow
/// unparenthesised either.
pub fn factor_text(expr: &Expr, right: bool) -> String {
    fmt_expr(expr, BinOp::Mul.precedence() + u8::from(right))
}

fn fmt_expr(expr: &Expr, min: u8) -> String {
    let prec = expr_prec(expr);
    let body = match expr {
        Expr::Int { value, .. } => value.to_string(),
        // The shortest text that reads back as the same float (v0.26).
        Expr::Float { value, .. } => format!("{value:?}"),
        // As written, places included: `19.90d` (v0.30).
        Expr::Decimal { value, .. } => format!("{}d", value.to_text()),
        Expr::Bool { value: true, .. } => "true".to_string(),
        Expr::Bool { value: false, .. } => "false".to_string(),
        Expr::Name { name, .. } => name.clone(),
        Expr::Str {
            parts, lines: true, ..
        } => fmt_lines(parts).unwrap_or_else(|| fmt_string(parts)),
        Expr::Str { parts, .. } => fmt_string(parts),
        Expr::Unary { op, expr, .. } => {
            let symbol = match op {
                UnaryOp::Neg => "-",
                UnaryOp::Not => "!",
            };
            format!("{symbol}{}", fmt_expr(expr, UNARY_PREC + 1))
        }
        Expr::Binary {
            op, left, right, ..
        } => {
            let prec = op.precedence();
            format!(
                "{} {} {}",
                fmt_expr(left, prec),
                op.symbol(),
                fmt_expr(right, prec + 1)
            )
        }
        Expr::Call { callee, args, .. } | Expr::Apply { callee, args, .. } => {
            let rendered = args
                .iter()
                .map(|arg| fmt_expr(arg, 0))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{}({rendered})", fmt_expr(callee, POSTFIX_PREC))
        }
        Expr::Index { recv, index, .. } => {
            format!("{}[{}]", fmt_expr(recv, POSTFIX_PREC), fmt_expr(index, 0))
        }
        Expr::Field { recv, field, .. } => format!("{}.{field}", fmt_expr(recv, POSTFIX_PREC)),
        Expr::Struct {
            enum_name,
            name,
            fields,
            base,
            ..
        } => {
            let mut parts: Vec<String> = fields
                .iter()
                .map(|f| format!("{}: {}", f.name, fmt_expr(&f.value, 0)))
                .collect();
            // `..base` (v0.41), last.
            if let Some(base) = base {
                parts.push(format!("..{}", fmt_expr(base, 0)));
            }
            let rendered = parts.join(", ");
            match enum_name {
                Some((enum_name, _)) => format!("{enum_name}.{name}({rendered})"),
                None => format!("{name}({rendered})"),
            }
        }
        Expr::Try { expr, .. } => format!("{}?", fmt_expr(expr, POSTFIX_PREC)),
        Expr::SetLit { elems, .. } => {
            let rendered = elems
                .iter()
                .map(|e| fmt_expr(e, 0))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{{{rendered}}}")
        }
        Expr::MapLit { entries, .. } => {
            let rendered = entries
                .iter()
                .map(|(k, v)| format!("{}: {}", fmt_expr(k, 0), fmt_expr(v, 0)))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{{{rendered}}}")
        }
        // Never in source; shown like the borrow it stands for.
        Expr::TempRef { expr, .. } => format!("&{}", fmt_expr(expr, UNARY_PREC + 1)),
        Expr::Clone { expr, .. } => format!("clone({})", fmt_expr(expr, 0)),
        Expr::Borrow { mutable, expr, .. } => {
            let symbol = if *mutable { "&mut " } else { "&" };
            format!("{symbol}{}", fmt_expr(expr, UNARY_PREC + 1))
        }
        Expr::Array { elems, .. } => {
            let rendered = elems
                .iter()
                .map(|elem| fmt_expr(elem, 0))
                .collect::<Vec<_>>()
                .join(", ");
            format!("[{rendered}]")
        }
        Expr::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => fmt_if_value(cond, then_branch, else_branch),
        Expr::Match {
            subject,
            arms,
            else_arm,
            ..
        } => fmt_match_value(subject, arms, else_arm),
        Expr::Lambda {
            params, ret, body, ..
        } => fmt_lambda(&closure_param_list(params), ret.as_ref(), body),
        Expr::FuncRef { name, .. } => name.clone(),
        Expr::ConstRef { slot, .. } => slot.trim_start_matches(CONST_PREFIX).to_string(),
        Expr::Tuple { elems, .. } => {
            let shown: Vec<String> = elems.iter().map(|e| fmt_expr(e, 0)).collect();
            format!("({})", shown.join(", "))
        }
        // Ranges do not chain, so a range on either side is parenthesized.
        Expr::Range {
            start,
            end,
            inclusive,
            ..
        } => {
            let dots = if *inclusive { "..=" } else { ".." };
            format!(
                "{}{dots}{}",
                fmt_expr(start, RANGE_PREC + 1),
                fmt_expr(end, RANGE_PREC + 1)
            )
        }
        Expr::Error { .. } => "<error>".to_string(),
    };
    if prec < min {
        format!("({body})")
    } else {
        body
    }
}

fn expr_prec(expr: &Expr) -> u8 {
    match expr {
        Expr::Binary { op, .. } => op.precedence(),
        Expr::Range { .. } => RANGE_PREC,
        Expr::Unary { .. } | Expr::Borrow { .. } => UNARY_PREC,
        Expr::Call { .. }
        | Expr::Apply { .. }
        | Expr::Index { .. }
        | Expr::Field { .. }
        | Expr::Try { .. } => POSTFIX_PREC,
        // Parenthesized as an operand, so a line never starts with an `if`
        // that is really the left side of an operator. A closure called on
        // the spot is parenthesized the same way (v0.25).
        Expr::If { .. } | Expr::Match { .. } | Expr::Lambda { .. } => 0,
        _ => 10,
    }
}

fn fmt_string(parts: &[StrPart]) -> String {
    let mut out = String::from("\"");
    for part in parts {
        match part {
            StrPart::Text(text) => out.push_str(&escape_source(text)),
            StrPart::Expr(expr) => {
                out.push('{');
                out.push_str(&fmt_expr(expr, 0));
                out.push('}');
            }
        }
    }
    out.push('"');
    out
}

/// A text over several lines (v0.92): `"""`, its lines, and `"""`, each one
/// level in. What prints an expression with several lines indents them all
/// by the same, which the lexer takes off again. `None` for a text with a
/// line of spaces alone, which only escapes can write: as lines it would
/// lose them.
fn fmt_lines(parts: &[StrPart]) -> Option<String> {
    let mut text = String::new();
    for part in parts {
        match part {
            StrPart::Text(piece) => {
                for ch in piece.chars() {
                    match ch {
                        '\n' => text.push('\n'),
                        // Three of them would end the text.
                        '"' if text.ends_with("\"\"") => text.push_str("\\\""),
                        '"' => text.push('"'),
                        ch => text.push_str(&escape_source(ch.encode_utf8(&mut [0; 4]))),
                    }
                }
            }
            StrPart::Expr(expr) => {
                text.push('{');
                text.push_str(&fmt_expr(expr, 0));
                text.push('}');
            }
        }
    }
    let mut out = String::from("\"\"\"\n");
    if !text.is_empty() {
        for line in text.split('\n') {
            if !line.is_empty() {
                if line.trim_matches([' ', '\t']).is_empty() {
                    return None;
                }
                out.push_str("    ");
                out.push_str(line);
            }
            out.push('\n');
        }
    }
    out.push_str("    \"\"\"");
    Some(out)
}

pub(crate) fn escape_source(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            ch => out.push(ch),
        }
    }
    out
}
