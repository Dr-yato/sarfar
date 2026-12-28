//! `sarfar db check FILE` (v0.91, `docs/databases.md`): every statement the
//! program can send, read and described by the database it is for, before
//! the program runs. `sarfarc::check_databases` does it; this is its command
//! line and its two outputs.
//!
//! It is a command of its own and no flag of `sarfar check`: `check` gives
//! the same answer everywhere and speaks to nobody, and this one opens a
//! connection that a person granted, and its answer is as old as the tables
//! it was compared with.

use sarfarc::db::check::{DatabaseReport, Statement, Status};
use sarfarc::db::Databases;
use sarfarc::{render_human, Diagnostic, RunOptions, Severity};

use super::hard::{self, Role};
use super::{
    database_flag, flag_value, once, parse_output, plural, read_source, ready_databases, supervise,
    unknown_option, write_streams, LimitFlags, Limits, Output, Shape, Supervised,
};

const USAGE: &str = "sarfar db check FILE --allow-db-read NAME=URL";

/// `sarfar db check`, with `args` after `db`.
pub fn command(args: &[String]) -> Result<i32, String> {
    match args.first().map(String::as_str) {
        Some("check") => {}
        // Not repeated: a slip can put the address of a database here.
        Some(_) => return Err(format!("unknown `sarfar db` command (expected `{USAGE}`)")),
        None => return Err(format!("missing `sarfar db` command (expected `{USAGE}`)")),
    }
    let mut file: Option<String> = None;
    let mut output = None;
    let mut structs = false;
    let mut databases = Databases::default();
    let mut limits = Limits::default();
    let mut index = 1;
    while index < args.len() {
        let arg = &args[index];
        if let Some(value) = flag_value("--output", arg, args, &mut index)? {
            once("--output", output.is_some())?;
            output = Some(parse_output(&value)?);
        } else if arg == "--structs" {
            structs = true;
        } else if database_flag(&mut databases, arg, args, &mut index)?
            || limits.flag(arg, args, &mut index, LimitFlags::Plain)?
        {
        } else if let Some(value) = flag_value("--max-source", arg, args, &mut index)? {
            once("--max-source", limits.max_source.is_some())?;
            let bytes = sarfarc::parse_bytes(&value).map_err(|e| format!("`--max-source`: {e}"))?;
            limits.max_source = Some(bytes);
        } else if arg.starts_with('-') {
            return Err(unknown_option(arg));
        } else if file.is_some() {
            return Err(format!(
                "unexpected argument after the file; a database is granted with a flag, `{USAGE}`"
            ));
        } else if arg.contains("postgres://") || arg.contains("postgresql://") {
            // Nor is this repeated, as the name of a file would be: with the
            // flag forgotten, it is the address, with what is in it.
            return Err(format!(
                "the address of a database is not a file; a database is granted with a flag, `{USAGE}`"
            ));
        } else {
            file = Some(arg.clone());
        }
        index += 1;
    }
    let output = output.unwrap_or(Output::Human);
    let file = file.ok_or_else(|| format!("missing file (`{USAGE}`)"))?;
    let stopped = |diagnostics: Vec<Diagnostic>| {
        Ok(emit(&DatabaseReport::failure(diagnostics), output, structs))
    };
    if let Err(diagnostic) = ready_databases(&mut databases)? {
        return stopped(vec![diagnostic]);
    }
    if let Role::Supervise(hard) = hard::role(&limits.hard(LimitFlags::Plain, None), false)? {
        return Ok(supervise(Supervised {
            command: "db",
            args: args.to_vec(),
            input: hard::Input::Inherit,
            hard,
            output,
            shape: Shape::Databases,
            file: &file,
            audit: None,
            audit_key: None,
        }));
    }
    let source = match read_source(&file) {
        Ok(source) => source,
        Err(report) => return stopped(report.diagnostics),
    };
    let options = RunOptions {
        databases,
        strict: limits.strict,
        max_source: limits.max_source,
        ..RunOptions::default()
    };
    let report = sarfarc::check_databases(&file, &source, &options);
    Ok(emit(&report, output, structs))
}

fn emit(report: &DatabaseReport, output: Output, structs: bool) -> i32 {
    match output {
        Output::Json => match serde_json::to_string_pretty(report) {
            Ok(json) => write_streams(&format!("{json}\n"), ""),
            Err(err) => {
                eprintln!("error: failed to encode JSON: {err}");
                return 2;
            }
        },
        Output::Human => {
            let mut out = String::new();
            if structs {
                for statement in &report.statements {
                    out.push_str(&row(statement));
                }
            }
            out.push_str(&summary(report));
            write_streams(&out, &render_human(&report.diagnostics));
        }
    }
    report.exit_code()
}

/// The struct for the rows of a statement, with its place.
fn row(statement: &Statement) -> String {
    let Some(row) = &statement.row else {
        return String::new();
    };
    let start = statement.span.start;
    format!(
        "// {}:{}:{}: `{}` in `{}`\n{row}\n\n",
        statement.file, start.line, start.column, statement.builtin, statement.function
    )
}

/// One line for each database.
fn summary(report: &DatabaseReport) -> String {
    if report.statements.is_empty() {
        return match report.ok {
            true => "the program sends no statement to a database\n".to_string(),
            false => String::new(),
        };
    }
    let mut out = String::new();
    let mut names: Vec<&str> = Vec::new();
    for statement in &report.statements {
        if !names.contains(&statement.database.as_str()) {
            names.push(&statement.database);
        }
    }
    for name in names {
        let count = |status| {
            let of = |s: &&Statement| s.database == name && s.status == status;
            report.statements.iter().filter(of).count()
        };
        let (fit, wrong, not) = (
            count(Status::Fits),
            count(Status::DoesNotFit),
            count(Status::NotChecked),
        );
        let mut parts = vec![format!("{fit} {}", if fit == 1 { "fits" } else { "fit" })];
        if wrong > 0 {
            let does = if wrong == 1 { "does" } else { "do" };
            parts.push(format!("{wrong} {does} not fit"));
        }
        if not > 0 {
            parts.push(format!("{not} not checked"));
        }
        out.push_str(&format!(
            "database {name}: {}, none executed: {}\n",
            plural(fit + wrong + not, "statement"),
            parts.join(", ")
        ));
    }
    let warnings = report.diagnostics.iter();
    let warnings = warnings.filter(|d| d.severity == Severity::Warning).count();
    if warnings > 0 {
        out.push_str(&format!("{}\n", plural(warnings, "warning")));
    }
    out
}
