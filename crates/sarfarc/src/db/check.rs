//! The statements of a program, compared with the database they are for,
//! before the program runs (v0.91, `sarfar db check`, `docs/databases.md`).
//!
//! The SQL of every statement is a literal, so all of them are known once
//! the program is checked: those of a function that nothing calls too. Each
//! is given to the server to read and to describe (`Parse` and `Describe`),
//! in a transaction that is `READ ONLY` and rolled back. **None is
//! executed**: no message that could run one is ever sent. (Reading one
//! makes the values of its literals, and those of an array or a row of a
//! domain meet the domain's `check`: `docs/databases.md`.) What PostgreSQL
//! says is then held against the program by [`rows::Plan`], which reads the
//! rows of a run, so what is found here is what a run would have met.
//!
//! What a statement would change is not guessed from its text. PostgreSQL
//! locks the tables of a statement while it reads it, those to be changed in
//! another mode than those to be read, and keeps the locks until the
//! transaction ends; so `pg_locks` says it, through views, rules, and `with`.
//! Whether a column may hold `NULL` is asked of `pg_attribute`. These
//! questions are SARFAR's own, and the only statements that are executed.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::rows::{self, Kind, Misfit, Plan, Problem, Wanted};
use super::sql::quoted;
use super::wire::{
    cells, Column, Connection, Description, Failure, Next, Refusal, Session, MAX_MESSAGE,
};
use super::{shown, Database, Databases};
use crate::ast::{Builtin, Type};
use crate::capabilities::{Capability, Declared};
use crate::diagnostics::{Diagnostic, ErrorId, Severity, MAX_DIAGNOSTICS};
use crate::json::{Codec, Shape};
use crate::lines::LineIndex;
use crate::sources::{file_index, SourceMap};
use crate::span::{Pos, Span};

/// The most problems told of the columns of one statement.
const MAX_MISFITS: usize = 20;
/// The most values of one statement that are asked about one by one.
const MAX_VALUES: usize = 20;
/// The most columns a report lists, all statements together: a server may
/// send 65,535 for each of them. PostgreSQL has at most 1,664.
const MAX_COLUMNS: usize = 20_000;
/// The longest row of an answer of the catalogue.
const MAX_ANSWER: u64 = 64 << 10;
/// The most tables a statement is said to change.
const MAX_TABLES: usize = 50;

/// A call that sends a statement, as the type checker knows it.
pub(crate) struct Call {
    pub(crate) which: Builtin,
    pub(crate) database: String,
    pub(crate) sql: String,
    /// The literal of the SQL.
    pub(crate) at: Span,
    /// The values after it, each with its place and its type.
    pub(crate) values: Vec<(Span, Type)>,
    /// What the rows are read into; `None` for `db_execute`.
    pub(crate) codec: Option<Codec>,
    /// The declaration the call is written in.
    pub(crate) within: String,
}

/// What `sarfar db check` found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatabaseReport {
    /// Every statement was checked, and every one fits. Warnings do not
    /// count against it.
    pub ok: bool,
    pub diagnostics: Vec<Diagnostic>,
    /// The `@allow` declarations of the file, as `sarfar check` lists them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<Capability>,
    /// Every statement of the program, in the order of the source. Empty
    /// when the program does not check.
    pub statements: Vec<Statement>,
}

/// One statement of the program, and what the database says of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Statement {
    /// The name the program calls the database.
    pub database: String,
    pub builtin: String,
    pub sql: String,
    pub file: String,
    /// Where the SQL is.
    pub span: Span,
    /// The declaration it is written in: a function's name, `Type.method`,
    /// `main`, `test "name"`, or `const NAME`.
    pub function: String,
    pub status: Status,
    /// The type of the value of each of `$1`, `$2`, and so on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
    /// The columns of its rows. `null` when it returns none, when it was not
    /// described, and when the report has more than 20,000 already.
    pub columns: Option<Vec<ColumnFound>>,
    /// The tables it changes or locks rows of, as the server says. What a
    /// function does that it calls is not known.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<String>,
    /// A struct that takes its rows, to write into the program. Left out
    /// for a statement without rows, and when a column's name is no name of
    /// a field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Fits,
    DoesNotFit,
    /// The server could not be asked, or could not answer.
    NotChecked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnFound {
    pub name: String,
    /// Its type, as PostgreSQL names it.
    #[serde(rename = "type")]
    pub ty: String,
    /// Its table allows `NULL`. Left out when it does not, and also when it
    /// is not known, as for a value the query computes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub may_be_null: bool,
}

impl DatabaseReport {
    /// A report of what stopped the check before any database was asked.
    pub fn failure(diagnostics: Vec<Diagnostic>) -> DatabaseReport {
        DatabaseReport {
            ok: false,
            diagnostics,
            capabilities: Vec::new(),
            statements: Vec::new(),
        }
    }

    /// 0 when every statement was checked and fits, 3 when one could not be
    /// checked (or a file not be read), whatever else was found, and 1 when
    /// one does not fit or the program does not check.
    pub fn exit_code(&self) -> i32 {
        let outside = [ErrorId::Io.code(), ErrorId::DatabaseNotAsked.code()];
        let unasked = self
            .diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error && outside.contains(&d.id.as_str()));
        let unchecked = |s: &Statement| s.status == Status::NotChecked;
        match self.ok {
            true => 0,
            false if unasked || self.statements.iter().any(unchecked) => 3,
            false => 1,
        }
    }
}

/// Something to tell, in the numbers of the loaded program.
struct Finding {
    id: ErrorId,
    severity: Severity,
    at: Span,
    message: String,
    fix: Option<String>,
    expected: Option<String>,
    actual: Option<String>,
}

impl Finding {
    fn new(id: ErrorId, at: Span, message: String, fix: impl Into<String>) -> Finding {
        Finding {
            id,
            severity: Severity::Error,
            at,
            message,
            fix: Some(fix.into()).filter(|fix| !fix.is_empty()),
            expected: None,
            actual: None,
        }
    }

    fn types(mut self, expected: impl Into<String>, actual: impl Into<String>) -> Finding {
        self.expected = Some(expected.into());
        self.actual = Some(actual.into());
        self
    }
}

/// What the catalogue says of a described statement.
#[derive(Default)]
struct Facts {
    /// The columns, by their place, whose table allows `NULL`, with the name
    /// of the table and of its column.
    nullable: HashMap<usize, (String, String)>,
    /// The columns, by their place, whose table never has `NULL` in them.
    full: HashSet<usize>,
    /// Of each column whether the query can name it as it is named in the
    /// rows: a column of a table, under its own name. `count` is not the
    /// name of anything in `select count(*)`.
    own: Vec<bool>,
    /// The names of the types this program does not know by their number.
    types: HashMap<u32, String>,
    /// The tables it changes, and those it only locks rows of.
    changes: Vec<String>,
    locks: Vec<String>,
    /// The catalogue did not answer all of it.
    partial: bool,
}

impl Facts {
    fn type_name(&self, id: u32) -> String {
        match self.types.get(&id) {
            Some(name) => name.clone(),
            None => rows::type_name(id),
        }
    }

    /// The column at `at` of `columns` converted to the type `cast`, as the
    /// query writes it: `status::text`. A value the query computes, or gives
    /// another name, is `(…)`, which [`explained`] says more of.
    fn converted(&self, columns: &[Column], at: usize, cast: &str) -> String {
        match self.own.get(at) {
            Some(true) => format!("{}::{cast}", quoted(&shown(&columns[at].name, 63))),
            _ => format!("(…)::{cast}"),
        }
    }

    /// The same with the name it has in the rows: `status::text as status`.
    fn cast(&self, columns: &[Column], at: usize, cast: &str) -> String {
        let name = quoted(&shown(&columns[at].name, 63));
        format!("{} as {name}", self.converted(columns, at, cast))
    }
}

/// `fix`, with what its `…` stands for.
fn explained(fix: String) -> String {
    match fix.contains("(…)") {
        true => format!("{fix} Write what the query gives there now in place of `…`."),
        false => fix,
    }
}

/// Everything of a check that does not change while it runs.
pub(crate) struct Check<'a> {
    /// The file that is checked, as it was named, and its text.
    pub(crate) path: &'a str,
    pub(crate) source: &'a str,
    pub(crate) map: &'a SourceMap,
    pub(crate) declared: &'a Declared,
    pub(crate) databases: &'a Databases,
}

/// The time an exchange may take, and what the session is told of it.
struct Asking {
    session: Connection,
    time: std::time::Duration,
}

type Answer<T> = Result<T, Failure>;

impl Check<'_> {
    /// Ask the databases of `calls`, which are in the order of the source.
    pub(crate) fn run(&self, calls: &[Call]) -> DatabaseReport {
        let mut names: Vec<&str> = Vec::new();
        for call in calls {
            if !names.contains(&call.database.as_str()) {
                names.push(&call.database);
            }
        }
        // As for a run: what is not granted is said before anything is done.
        let missing: Vec<Finding> = names
            .iter()
            .filter(|name| self.databases.named(name).is_none())
            .map(|name| self.not_granted(name, calls))
            .collect();
        if !missing.is_empty() {
            return DatabaseReport::failure(self.told(missing));
        }
        let mut statements: Vec<Statement> = calls.iter().map(|call| self.unasked(call)).collect();
        let mut findings = Vec::new();
        let mut room = MAX_COLUMNS;
        for name in names {
            let Some(database) = self.databases.named(name) else {
                continue;
            };
            let mine: Vec<usize> = (0..calls.len())
                .filter(|&at| calls[at].database == name)
                .collect();
            self.database(
                database,
                calls,
                &mine,
                &mut statements,
                &mut findings,
                &mut room,
            );
        }
        findings.sort_by_key(|f| (f.at.start.line, f.at.start.column));
        let ok = !findings.iter().any(|f| f.severity == Severity::Error);
        // What makes the check fail is told before what may be nothing.
        if findings.len() > MAX_DIAGNOSTICS && !ok {
            findings.retain(|f| f.severity == Severity::Error);
        }
        findings.truncate(MAX_DIAGNOSTICS);
        DatabaseReport {
            ok,
            diagnostics: self.told(findings),
            capabilities: Vec::new(),
            statements,
        }
    }

    fn told(&self, findings: Vec<Finding>) -> Vec<Diagnostic> {
        findings
            .into_iter()
            .map(|f| {
                let mut told =
                    Diagnostic::new(self.path, self.source, f.id, f.at, f.message, f.fix)
                        .with_types(f.expected, f.actual);
                told.severity = f.severity;
                self.map.fix(told)
            })
            .collect()
    }

    /// Where the file that is checked declares `name`, else where it is
    /// first used.
    fn declaration(&self, name: &str, calls: &[Call]) -> Span {
        self.declared.database(0, name).map_or_else(
            || {
                let used = calls.iter().find(|call| call.database == name);
                used.map_or(Span::point(1, 1), |call| call.at)
            },
            |decl| decl.span,
        )
    }

    fn not_granted(&self, name: &str, calls: &[Call]) -> Finding {
        Finding::new(
            ErrorId::CapabilityNotGranted,
            self.declaration(name, calls),
            format!("the database `{name}` is not granted, so nothing was checked"),
            format!("Check it with `--allow-db-read {name}=postgres://USER@localhost/DATABASE`, with the user and the database of your server; `?password_file=FILE` or `?password_env=NAME` at the end says where a password is (docs/databases.md). To read is enough, also for a program that writes: no statement of it is executed."),
        )
    }

    fn unasked(&self, call: &Call) -> Statement {
        let (file, span) = self
            .map
            .locate(call.at)
            .unwrap_or_else(|| (self.path.to_string(), call.at));
        Statement {
            database: call.database.clone(),
            builtin: call.which.name().to_string(),
            sql: call.sql.clone(),
            file,
            span,
            function: call.within.clone(),
            status: Status::NotChecked,
            values: call.values.iter().map(|(_, ty)| ty.to_string()).collect(),
            columns: None,
            changes: Vec::new(),
            row: None,
        }
    }

    /// Ask one database about its statements, `mine` of `calls`.
    fn database(
        &self,
        database: &Database,
        calls: &[Call],
        mine: &[usize],
        statements: &mut [Statement],
        findings: &mut Vec<Finding>,
        room: &mut usize,
    ) {
        let name = &database.name;
        let again =
            "This says nothing about the program. See to the server or the grant, and check again.";
        let session = match Connection::open(database, self.databases) {
            Ok(session) => session,
            Err(failure) => {
                findings.push(Finding::new(
                    ErrorId::DatabaseNotAsked,
                    self.declaration(name, calls),
                    format!(
                        "the database `{name}` cannot be asked, so {} not checked: {}",
                        were(mine.len(), "statement", "was", "were"),
                        not_opened(failure)
                    ),
                    again,
                ));
                return;
            }
        };
        let mut asking = Asking {
            session,
            time: self.databases.time(),
        };
        let mut partial = false;
        for (done, &at) in mine.iter().enumerate() {
            let call = &calls[at];
            let before = findings.len();
            let asked = self.statement(
                &mut asking,
                call,
                &mut statements[at],
                findings,
                room,
                &mut partial,
            );
            let told = &findings[before..];
            let unasked = told.iter().any(|f| f.id == ErrorId::DatabaseNotAsked);
            let wrong = told.iter().any(|f| f.severity == Severity::Error);
            match asked {
                Ok(()) if unasked => {}
                Ok(()) if wrong => statements[at].status = Status::DoesNotFit,
                Ok(()) => statements[at].status = Status::Fits,
                Err(failure) => {
                    // Half an answer is none.
                    findings.truncate(before);
                    let rest = match mine.len() - done - 1 {
                        0 => "this statement was not checked".to_string(),
                        1 => "this statement and the one after it were not checked".to_string(),
                        n => format!("this statement and the {n} after it were not checked"),
                    };
                    findings.push(Finding::new(
                        ErrorId::DatabaseNotAsked,
                        call.at,
                        format!(
                            "the database `{name}` cannot be asked any more, so {rest}: {}",
                            ended(failure)
                        ),
                        again,
                    ));
                    // The connection is closed, not used again: what is left
                    // of an answer in it would be taken for the next one.
                    return;
                }
            }
        }
        if partial {
            let mut finding = Finding::new(
                ErrorId::DatabaseNotAsked,
                self.declaration(name, calls),
                format!("the catalogue of the database `{name}` did not answer, so nothing is said of columns that may be NULL and of what the statements change"),
                "The statements themselves were checked. Let the user of the grant read `pg_catalog`, as every user may by default.",
            );
            finding.severity = Severity::Warning;
            findings.push(finding);
        }
        asking.session.close();
    }

    /// Ask about one statement. An `Err` is a session that cannot be used
    /// any more.
    fn statement(
        &self,
        asking: &mut Asking,
        call: &Call,
        out: &mut Statement,
        findings: &mut Vec<Finding>,
        room: &mut usize,
        partial: &mut bool,
    ) -> Answer<()> {
        let kinds: Vec<Option<Kind>> = call.values.iter().map(|(_, ty)| Kind::of(ty)).collect();
        // The checker let nothing else through.
        let ids: Vec<u32> = kinds.iter().map(|k| k.map_or(0, Kind::id)).collect();
        asking.begin()?;
        match asking.describe(&call.sql, &ids)? {
            Ok(description) => {
                let facts = asking.facts(&description)?;
                *partial |= facts.partial;
                asking.roll_back()?;
                self.compare(call, &description, &facts, out, findings, room);
            }
            Err(refusal) => {
                asking.roll_back()?;
                let blamed = if refusal.code.starts_with("42") && !ids.is_empty() {
                    asking.values_it_takes(&call.sql, &ids)?
                } else {
                    Vec::new()
                };
                self.refused(call, &kinds, &refusal, &blamed, findings);
                if blamed.is_empty() {
                    return Ok(());
                }
                // The statement as it is once those values are put right:
                // its rows are told about now, not at the next check.
                let mut right = ids;
                for (at, id, _) in &blamed {
                    right[*at] = *id;
                }
                asking.begin()?;
                if let Ok(description) = asking.describe(&call.sql, &right)? {
                    let facts = asking.facts(&description)?;
                    *partial |= facts.partial;
                    self.compare(call, &description, &facts, out, findings, room);
                }
                asking.roll_back()?;
            }
        }
        Ok(())
    }

    /// The server does not take the statement. `blamed` are the parameters
    /// it reads as another type than they are sent as, with that type.
    fn refused(
        &self,
        call: &Call,
        kinds: &[Option<Kind>],
        refusal: &Refusal,
        blamed: &[(usize, u32, String)],
        findings: &mut Vec<Finding>,
    ) {
        let name = &call.database;
        let Refusal { code, message, .. } = refusal;
        if !blamed.is_empty() {
            for (at, id, ty) in blamed {
                let (Some((span, sent)), Some(Some(kind))) = (call.values.get(*at), kinds.get(*at))
                else {
                    continue;
                };
                let n = at + 1;
                let number = |kind| matches!(kind, Kind::Int | Kind::Float | Kind::Decimal);
                let (wanted, fix) = match Kind::reading(*id) {
                    Some(wanted) if wanted == *kind => (
                        ty.clone(),
                        format!("Have the SQL convert it, `${n}::{ty}`."),
                    ),
                    Some(wanted) => {
                        // Those PostgreSQL converts when it is told to.
                        let converts = *kind == Kind::Str
                            || wanted == Kind::Str
                            || (number(*kind) && number(wanted));
                        let or = match converts {
                            true => format!(", or have the SQL convert it, `${n}::{ty}`"),
                            false => String::new(),
                        };
                        let fix = format!("Pass a value of the type `{}`{or}.", wanted.name());
                        (wanted.name().to_string(), fix)
                    }
                    None => {
                        let pass = match kind {
                            Kind::Str => "Write",
                            _ => "Pass the value as a `string`, and write",
                        };
                        (ty.clone(), format!("{pass} `${n}::{ty}` in the SQL: the database then reads the text as a value of that type."))
                    }
                };
                findings.push(
                    Finding::new(
                        ErrorId::StatementRefused,
                        *span,
                        format!("the database `{name}` takes a value of the type {ty} for `${n}`, and this one, of the type `{sent}`, is sent as {}: SQLSTATE {code}: {message}", kind.sent_as()),
                        fix,
                    )
                    .types(wanted, sent.to_string()),
                );
            }
            return;
        }
        let at = refusal
            .position
            .and_then(|position| self.in_literal(call, position))
            .unwrap_or(call.at);
        // Not the statement's fault: the server's state, or what it lacks.
        let of_the_server = ["08", "25", "40", "53", "55", "57", "58", "XX"];
        // But for the one of a statement that changes a view which cannot be
        // changed.
        let of_the_server = |code: &str| {
            code != "55000" && of_the_server.iter().any(|class| code.starts_with(class))
        };
        if of_the_server(code) {
            findings.push(Finding::new(
                ErrorId::DatabaseNotAsked,
                at,
                format!("this statement was not checked, because the database `{name}` cannot read it now: SQLSTATE {code}: {message}"),
                "This says nothing about the program. See to what the server says, and check again.",
            ));
            return;
        }
        let fix = match (&refusal.hint, code.as_str()) {
            (Some(hint), _) => format!("The database says: {hint}"),
            (None, "42P01") => "Write the name of a table that is there, with its schema where the `search_path` of the granted user does not reach it. Tables are made by the people who run the database.".to_string(),
            (None, "42703") => "Write the name of a column that the table has.".to_string(),
            (None, "42601") => "Write the statement as PostgreSQL reads it: the place shown is where it stopped.".to_string(),
            _ => "Change the statement at the place shown.".to_string(),
        };
        findings.push(Finding::new(
            ErrorId::StatementRefused,
            at,
            format!(
                "the database `{name}` does not take this statement: SQLSTATE {code}: {message}"
            ),
            fix,
        ));
    }

    /// The place in the source of the character `position`, from 1, of the
    /// SQL of `call`, and of the word that begins there.
    fn in_literal(&self, call: &Call, position: u32) -> Option<Span> {
        let (_, local) = self.map.locate(call.at)?;
        let (_, text, first) = self.map.files().nth(file_index(call.at.start.line)?)?;
        let found = place(text, local, &call.sql, position)?;
        let global = |pos: Pos| Pos::new(pos.line + first - 1, pos.column);
        Some(Span::new(global(found.start), global(found.end)))
    }

    /// Compare what the server described with what the program does with it.
    fn compare(
        &self,
        call: &Call,
        description: &Description,
        facts: &Facts,
        out: &mut Statement,
        findings: &mut Vec<Finding>,
        room: &mut usize,
    ) {
        let name = call.which.name();
        let wrong = |message: String, fix: String| {
            Finding::new(ErrorId::RowsDoNotFit, call.at, message, fix)
        };
        if description.parameters.len() != call.values.len() {
            findings.push(Finding::new(
                ErrorId::StatementRefused,
                call.at,
                format!(
                    "the database `{}` reads {} in this statement, and {} it",
                    call.database,
                    were(description.parameters.len(), "parameter", "", "").trim_end(),
                    were(call.values.len(), "value", "follows", "follow")
                ),
                "Pass one value for each of `$1`, `$2`, and so on, in that order, after the SQL.",
            ));
        }
        out.changes = facts.changes.iter().chain(&facts.locks).cloned().collect();
        self.writes(call, facts, findings);
        let columns: Option<Vec<Column>> = description
            .columns
            .as_ref()
            .map(|columns| columns.iter().map(|c| c.column.clone()).collect());
        let codec = call.codec.as_ref();
        let row = codec.map(|codec| (codec, rows::row_shape(codec, call.which)));
        if let Some(columns) = &columns {
            if columns.len() <= *room {
                *room -= columns.len();
                out.columns = Some(listed(columns, facts));
                out.row = row_struct(columns, facts, row);
            }
        }
        match (&columns, row) {
            (None, None) => {}
            (None, Some((codec, row))) => {
                let names: Vec<String> = rows::wanted(codec, row)
                    .into_iter()
                    .filter_map(|wanted| wanted.column)
                    .map(|column| quoted(&column))
                    .collect();
                let fix = if names.is_empty() {
                    "Add `returning` and the column, or run the statement with `db_execute`, which gives the number of rows it changed.".to_string()
                } else {
                    format!("Add `returning {}` at the end, or run the statement with `db_execute`, which gives the number of rows it changed.", names.join(", "))
                };
                findings.push(wrong(rows::returns_none(name), fix));
            }
            (Some(columns), None) => findings.push(wrong(
                rows::RETURNS_ROWS.to_string(),
                format!("Leave out `returning`, or read the rows with `db_query` into a type for their columns, {}.", names_of(columns)),
            )),
            (Some(columns), Some((codec, row))) => {
                let names = |id| facts.type_name(id);
                if let Err(problems) = Plan::find(columns, codec, row, &names, MAX_MISFITS) {
                    let wanted = rows::wanted(codec, row);
                    for problem in &problems {
                        findings.push(misfit(
                            call.at, problem, &problems, columns, &wanted, facts, out,
                        ));
                    }
                }
                self.nulls(call, codec, row, columns, facts, findings);
            }
        }
    }

    /// Columns that may be `NULL`, read into what cannot be.
    fn nulls(
        &self,
        call: &Call,
        codec: &Codec,
        row: usize,
        columns: &[Column],
        facts: &Facts,
        findings: &mut Vec<Finding>,
    ) {
        let target = match &codec.shapes[row] {
            Shape::Struct(record) => record.display.clone(),
            _ => String::new(),
        };
        let named = |name: &String| columns.iter().position(|column| column.name == *name);
        let all = rows::wanted(codec, row);
        let mut told = 0;
        for wanted in &all {
            let at = match &wanted.column {
                Some(name) => named(name),
                None if columns.len() == 1 => Some(0),
                None => None,
            };
            // The other column of an amount of money, which never is `NULL`:
            // no `Option` takes one without the other.
            let other = all.iter().find(|other| {
                wanted.money && other.field == wanted.field && other.column != wanted.column
            });
            let other = other.filter(|other| {
                let at = other.column.as_ref().and_then(named);
                at.is_some_and(|at| facts.full.contains(&at))
            });
            if wanted.optional && other.is_none() {
                continue;
            }
            // Of the wrong type it was told with the right one.
            let Some(at) = at.filter(|&at| Kind::reading(columns[at].type_id) == Some(wanted.kind))
            else {
                continue;
            };
            let Some((table, column)) = facts.nullable.get(&at) else {
                continue;
            };
            let name = shown(&columns[at].name, 63);
            let ty = &wanted.ty;
            told += 1;
            if told > MAX_MISFITS {
                break;
            }
            let in_sql = quoted(column);
            if let Some(other) = other {
                let without = shown(other.column.as_deref().unwrap_or_default(), 63);
                let ty =
                    |wanted: &Wanted| rows::hidden(wanted.kind.name().to_string(), wanted.secret);
                let mut finding = Finding::new(
                    ErrorId::MayBeNull,
                    call.at,
                    format!("the column `{name}` may be NULL and `{without}` may not, and money that has only one of the two would be an `Err` for the whole query. The table `{table}` allows NULL in `{column}`; whether this query can give such a row is not known"),
                    format!("Read the two into fields of their own, `{name}: Option[{}]` and `{without}: {}`, or leave such rows out of the query, `where {in_sql} is not null`. If the query leaves them out already, nothing is wrong.", ty(wanted), ty(other)),
                );
                finding.severity = Severity::Warning;
                findings.push(finding);
                continue;
            }
            let (into, fix) = match &wanted.field {
                Some(field) => (
                    format!("the field `{field}` of `{target}` is no `Option`"),
                    format!("Declare the field as an `Option`, `{field}: Option[{ty}]`, or leave such rows out of the query, `where {in_sql} is not null`. If the query leaves them out already, nothing is wrong."),
                ),
                None => (
                    format!("the type is `{ty}`, no `Option`"),
                    format!("Read it into an `Option[{ty}]`, or leave such rows out of the query, `where {in_sql} is not null`. If the query leaves them out already, nothing is wrong."),
                ),
            };
            let mut finding = Finding::new(
                ErrorId::MayBeNull,
                call.at,
                format!("the column `{name}` may be NULL, which would be an `Err` for the whole query, and {into}. The table `{table}` allows NULL in `{column}`; whether this query can give such a row is not known"),
                fix,
            )
            .types(format!("Option[{ty}]"), ty.clone());
            finding.severity = Severity::Warning;
            findings.push(finding);
        }
    }

    /// A statement that changes something, in a file that says it only
    /// reads.
    fn writes(&self, call: &Call, facts: &Facts, findings: &mut Vec<Finding>) {
        let name = &call.database;
        let file = file_index(call.at.start.line).unwrap_or(0);
        let reads = |file: usize| {
            let declared = self.declared.database(file, name);
            declared.is_some_and(|decl| decl.kind == crate::ast::AllowKind::DbRead)
        };
        let (does, tables) = match (&facts.changes[..], &facts.locks[..]) {
            ([], []) => return,
            ([], locks) => ("locks rows of", locks),
            (changes, _) => ("changes", changes),
        };
        if !reads(file) {
            return;
        }
        let tables: Vec<String> = tables.iter().map(|table| format!("`{table}`")).collect();
        let what = format!(
            "this statement {does} {}, and this file declares only `@allow(db_read: \"{name}\")`",
            tables.join(", ")
        );
        let (message, more) = if reads(0) {
            (
                format!("{what}: every transaction of the program is READ ONLY, and the database refuses the statement in it"),
                if file == 0 { "" } else { ", and at the top of the file you run" },
            )
        } else {
            (
                format!("{what}, which tells a reader that it changes nothing"),
                "",
            )
        };
        findings.push(Finding::new(
            ErrorId::StatementWrites,
            call.at,
            message,
            format!("Declare `@allow(db_write: \"{name}\")` at the top of this file{more}, or leave the change out of the statement."),
        ));
    }
}

impl Asking {
    fn begin(&mut self) -> Answer<()> {
        self.session.allow(self.time);
        // The second one is for the server: were this process stopped, or the
        // network gone, the locks of a statement would be held until
        // somebody noticed, and whoever changes a table waits for them, and
        // everybody else for that one.
        let begin = format!(
            "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY; SET LOCAL statement_timeout = {0}; SET LOCAL idle_in_transaction_session_timeout = {0}",
            self.time.as_millis()
        );
        // Alone, and answered, before a statement of the program is sent:
        // none is ever read outside of this transaction.
        match self.session.simple(&begin)? {
            (_, Session::InTransaction) => Ok(()),
            _ => Err(Failure::Lost("it did not begin a transaction".into())),
        }
    }

    fn roll_back(&mut self) -> Answer<()> {
        self.session.allow(self.time);
        match self.session.simple("ROLLBACK")? {
            (_, Session::Idle) => Ok(()),
            _ => Err(Failure::Lost("it did not end a transaction".into())),
        }
    }

    fn describe(&mut self, sql: &str, types: &[u32]) -> Answer<Result<Description, Refusal>> {
        self.session.allow(self.time);
        match self.session.describe(sql, types)? {
            // The server gave up, as it was told to, after the time one
            // statement has: the next would wait as long.
            Err(refusal) if refusal.code == "57014" => Err(Failure::Lost(
                "it did not read the statement within its time (`--db-seconds`), perhaps because somebody holds a lock on a table (SQLSTATE 57014)".into(),
            )),
            answer => Ok(answer),
        }
    }

    /// Whether the server takes `sql` with parameters of the types `types`,
    /// in a transaction of its own, and what it says of it then.
    fn described_alone(&mut self, sql: &str, types: &[u32]) -> Answer<Option<Description>> {
        self.begin()?;
        let described = self.describe(sql, types)?;
        self.roll_back()?;
        Ok(described.ok())
    }

    /// The parameters that `sql` takes as something else than the type they
    /// are sent as, by asking for the types the server gives them itself.
    /// None when it does not take the statement then either: what is wrong
    /// is something else.
    fn values_it_takes(&mut self, sql: &str, sent: &[u32]) -> Answer<Vec<(usize, u32, String)>> {
        let Some(description) = self.described_alone(sql, &vec![0; sent.len()])? else {
            return Ok(Vec::new());
        };
        let same = |a: u32, b: u32| a == b || Kind::reading(a).is_some_and(|k| k.id() == b);
        let mut others: Vec<(usize, u32)> = description
            .parameters
            .iter()
            .zip(sent)
            .enumerate()
            .filter(|(_, (takes, sent))| **takes != 0 && takes != sent)
            .map(|(at, (takes, _))| (at, *takes))
            .collect();
        // An `int` is sent as bigint, which a column of the type integer
        // takes, and a function of integers does not.
        if others.len() > MAX_VALUES {
            others.retain(|(at, takes)| !same(*takes, sent[*at]));
        }
        if others.len() > MAX_VALUES {
            return Ok(Vec::new());
        }
        // An `int` is compared with a `numeric` as it is: another type than
        // the server would have chosen is no mistake where it takes it. So
        // each is put back alone, and is one only when that is refused.
        if others.len() > 1 {
            let mut right = sent.to_vec();
            for (at, takes) in &others {
                right[*at] = *takes;
            }
            for (at, takes) in &others {
                right[*at] = sent[*at];
                if self.described_alone(sql, &right)?.is_none() {
                    right[*at] = *takes;
                }
            }
            others.retain(|(at, _)| right[*at] != sent[*at]);
        }
        let mut facts = Facts::default();
        if !others.is_empty() {
            self.begin()?;
            self.types(others.iter().map(|(_, id)| *id), &mut facts)?;
            self.roll_back()?;
        }
        let named = others
            .into_iter()
            .map(|(at, id)| (at, id, facts.type_name(id)));
        Ok(named.collect())
    }

    /// Ask the catalogue about a statement that was just described, whose
    /// transaction is still open.
    fn facts(&mut self, description: &Description) -> Answer<Facts> {
        let mut facts = Facts::default();
        // The locks that reading the statement took: a table that is only
        // read is locked in the mode AccessShareLock, one with `for update`
        // and its kin in RowShareLock, one to be changed in RowExclusiveLock.
        let locks = self.ask(
            "select distinct pg_catalog.quote_ident(n.nspname) || '.' || pg_catalog.quote_ident(c.relname), (l.mode <> 'RowShareLock')::pg_catalog.text from pg_catalog.pg_locks l join pg_catalog.pg_class c on c.oid = l.relation join pg_catalog.pg_namespace n on n.oid = c.relnamespace where l.locktype = 'relation' and l.granted and l.pid = pg_catalog.pg_backend_pid() and l.database = (select d.oid from pg_catalog.pg_database d where d.datname = pg_catalog.current_database()) and l.mode not in ('AccessShareLock') order by 1, 2",
            &[],
        )?;
        let Some(locks) = locks else {
            facts.partial = true;
            return Ok(facts);
        };
        for lock in locks.iter().take(MAX_TABLES) {
            if let [Some(table), Some(changed)] = &lock[..] {
                let list = if changed == "true" {
                    &mut facts.changes
                } else {
                    &mut facts.locks
                };
                list.push(shown(table, 130));
            }
        }
        facts.locks.retain(|table| !facts.changes.contains(table));
        let columns = description.columns.as_deref().unwrap_or_default();
        facts.own = columns.iter().map(|c| c.source.is_some()).collect();
        let sources: Vec<(usize, (u32, u16))> = columns
            .iter()
            .enumerate()
            .filter_map(|(at, column)| Some((at, column.source?)))
            .collect();
        if !sources.is_empty() {
            let tables = array(sources.iter().map(|(_, (table, _))| table.to_string()));
            let numbers = array(sources.iter().map(|(_, (_, n))| n.to_string()));
            // `NULL` of a table alone: a view does not say what its columns
            // allow.
            let found = self.ask(
                "select k.at::pg_catalog.text, c.relname::pg_catalog.text, a.attname::pg_catalog.text, case when c.relkind in ('r', 'p', 'f') then (not a.attnotnull and not t.typnotnull)::pg_catalog.text end from rows from (pg_catalog.unnest($1::pg_catalog.oid[]), pg_catalog.unnest($2::pg_catalog.int4[])) with ordinality as k(rel, att, at) join pg_catalog.pg_class c on c.oid = k.rel join pg_catalog.pg_attribute a on a.attrelid = k.rel and a.attnum = k.att join pg_catalog.pg_type t on t.oid = a.atttypid",
                &[tables, numbers],
            )?;
            let Some(found) = found else {
                facts.partial = true;
                return Ok(facts);
            };
            for row in found {
                let [Some(at), Some(table), Some(column), null] = &row[..] else {
                    continue;
                };
                let at = at.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
                let Some((at, _)) = at.and_then(|at| sources.get(at)) else {
                    continue;
                };
                facts.own[*at] = columns[*at].column.name == *column;
                match null.as_deref() {
                    Some("true") => {
                        let named = (shown(table, 63), shown(column, 63));
                        facts.nullable.insert(*at, named);
                    }
                    Some("false") => {
                        facts.full.insert(*at);
                    }
                    _ => {}
                }
            }
        }
        self.types(columns.iter().map(|c| c.column.type_id), &mut facts)?;
        Ok(facts)
    }

    /// Ask for the names of those of `ids` that are not known by number.
    fn types(&mut self, ids: impl Iterator<Item = u32>, facts: &mut Facts) -> Answer<()> {
        let mut unknown: Vec<u32> = ids.filter(|id| rows::known(*id).is_none()).collect();
        unknown.sort_unstable();
        unknown.dedup();
        if unknown.is_empty() || facts.partial {
            return Ok(());
        }
        let ids = array(unknown.iter().map(u32::to_string));
        let found = self.ask(
            "select t.oid::pg_catalog.text, pg_catalog.format_type(t.oid, null) from pg_catalog.pg_type t where t.oid = any($1::pg_catalog.oid[])",
            &[ids],
        )?;
        match found {
            None => facts.partial = true,
            Some(found) => {
                for row in found {
                    if let [Some(id), Some(name)] = &row[..] {
                        if let Ok(id) = id.parse() {
                            facts.types.insert(id, shown(name, 130));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Run a question of SARFAR's own to the catalogue, with `values` as
    /// texts. `None` when the server refuses it, which leaves the
    /// transaction good for nothing but its end.
    #[allow(clippy::type_complexity)]
    fn ask(&mut self, sql: &str, values: &[String]) -> Answer<Option<Vec<Vec<Option<String>>>>> {
        self.session.allow(self.time);
        let types = vec![Kind::Str.id(); values.len()];
        let columns = match self.session.prepare(None, sql, &types) {
            Ok(Some(columns)) => columns.len(),
            Ok(None) => return Err(Failure::Lost("its catalogue gives no rows".into())),
            Err(Failure::Refused { .. }) => return Ok(None),
            Err(lost) => return Err(lost),
        };
        let values: Vec<Option<String>> = values.iter().cloned().map(Some).collect();
        self.session.run(&values, 0)?;
        let mut out = Vec::new();
        let mut held = 0;
        loop {
            match self.session.next(MAX_ANSWER) {
                Ok(Next::Row(row)) => {
                    held += row.len() as u64;
                    if held > MAX_MESSAGE {
                        return Err(Failure::Lost(
                            "its catalogue gives more than one holds".into(),
                        ));
                    }
                    // No question here has more answers than a statement has
                    // columns.
                    let texts = cells(&row, columns).filter(|_| out.len() < 1 << 16);
                    let Some(texts) = texts else {
                        return Err(Failure::Lost(
                            "its catalogue gives rows that are none".into(),
                        ));
                    };
                    let text = |cell: Option<&[u8]>| {
                        cell.map(|cell| String::from_utf8_lossy(cell).into_owned())
                    };
                    out.push(texts.into_iter().map(text).collect());
                }
                Ok(Next::End(_)) => return Ok(Some(out)),
                Err(Failure::Refused { .. }) => return Ok(None),
                Err(lost) => return Err(lost),
            }
        }
    }
}

/// `{1,2,3}`, an array as PostgreSQL reads it.
fn array(items: impl Iterator<Item = String>) -> String {
    format!("{{{}}}", items.collect::<Vec<_>>().join(","))
}

/// `1 statement was`, `3 statements were`.
fn were(n: usize, what: &str, one: &str, many: &str) -> String {
    match n {
        0 => format!("no {what} {one}"),
        1 => format!("1 {what} {one}"),
        n => format!("{n} {what}s {many}"),
    }
}

/// Why a session could not be used.
fn described(failure: Failure) -> String {
    match failure {
        Failure::Refused { code, message } => format!("SQLSTATE {code}: {message}"),
        Failure::Lost(why) => why,
        Failure::TooLong(bytes) => format!("it sent a row of {bytes} bytes"),
    }
}

/// Why a session did not start. What the server says then names the user,
/// the database, or the address, which are the grant's and stay out of what
/// this prints: its code alone is told.
fn not_opened(failure: Failure) -> String {
    let why = described(failure);
    let Some(code) = code_of(&why) else {
        return why;
    };
    let what = match code {
        "28P01" => "the server does not take the password of the grant",
        "28000" => "the server does not take the user of the grant",
        "3D000" => "the server has no database of the name in the grant",
        "53300" => "the server has no connection left",
        "57P03" => "the server is starting or stopping",
        _ => "the server did not start a session; its log says why",
    };
    format!("SQLSTATE {code}: {what}")
}

/// Why a session ended that had started. Its server may be a pooler that
/// logs in at the first statement, and says then whom it did not take.
fn ended(failure: Failure) -> String {
    let lost = matches!(failure, Failure::Lost(_));
    let why = described(failure);
    match code_of(&why).filter(|_| lost) {
        Some(code) => format!("SQLSTATE {code}: the server ended the session; its log says why"),
        None => why,
    }
}

/// The code in the words of an error that ended a session.
fn code_of(why: &str) -> Option<&str> {
    why.strip_prefix("SQLSTATE ").and_then(|rest| rest.get(..5))
}

fn names_of(columns: &[Column]) -> String {
    let names: Vec<String> = columns
        .iter()
        .take(9)
        .map(|c| format!("`{}`", shown(&c.name, 63)))
        .collect();
    match names.len() {
        9 => format!("{}, …", names[..8].join(", ")),
        _ => names.join(", "),
    }
}

fn listed(columns: &[Column], facts: &Facts) -> Vec<ColumnFound> {
    columns
        .iter()
        .enumerate()
        .map(|(at, column)| ColumnFound {
            name: shown(&column.name, 63),
            ty: facts.type_name(column.type_id),
            may_be_null: facts.nullable.contains_key(&at),
        })
        .collect()
}

/// The type of a field for the column at `at`, and, for a type SARFAR does
/// not read, the cast that makes it a text.
fn field_type(
    columns: &[Column],
    at: usize,
    facts: &Facts,
    secret: bool,
) -> (String, Option<String>) {
    let column = &columns[at];
    let kind = Kind::reading(column.type_id);
    let name = rows::hidden(kind.unwrap_or(Kind::Str).name().to_string(), secret);
    let ty = match facts.nullable.contains_key(&at) {
        true => format!("Option[{name}]"),
        false => name,
    };
    (ty, kind.is_none().then(|| facts.cast(columns, at, "text")))
}

/// What to do about one problem of the columns.
fn misfit(
    at: Span,
    problem: &Problem,
    all: &[Problem],
    columns: &[Column],
    wanted: &[Wanted],
    facts: &Facts,
    out: &Statement,
) -> Finding {
    let told = |fix: String| {
        let message = problem.message.clone();
        Finding::new(ErrorId::RowsDoNotFit, at, message, explained(fix))
    };
    match &problem.what {
        Misfit::NoRow => told(String::new()),
        Misfit::NotOne => told(match &out.row {
            Some(row) if !row.contains("//") => {
                let line: Vec<&str> = row.lines().map(str::trim).collect();
                format!(
                    "Declare a struct for the row, `{}`, and read the query into it.",
                    line.join(" ")
                )
            }
            _ => {
                "Select the one column the type is for, or declare a struct with a field for each."
                    .to_string()
            }
        }),
        Misfit::Twice(name) => told(format!(
            "Give one of the two another name, with `as`, and declare a field for it: `… as {}`.",
            quoted(&format!("other_{name}"))
        )),
        Misfit::Type { column, kind } => {
            let is = facts.type_name(columns[*column].type_id);
            let field = wanted.iter().find(|w| {
                w.column
                    .as_deref()
                    .is_none_or(|c| c == columns[*column].name)
            });
            let secret = field.is_some_and(|field| field.secret);
            let (ty, cast) = field_type(columns, *column, facts, secret);
            let days = matches!(columns[*column].type_id, 1114 | 1184) && *kind == Kind::Date;
            let money = field.is_some_and(|field| field.money);
            let field = field.and_then(|field| field.field.as_ref().map(|name| (name, field)));
            // A column that is converted has no table any more that says so.
            let null = match facts.nullable.contains_key(column) {
                true if !field.is_some_and(|(_, field)| field.optional) => " It may be NULL: read it into an `Option`, or leave such rows out of the query.",
                _ => "",
            };
            let converted = facts.cast(columns, *column, kind.cast());
            let read_as = Kind::reading(columns[*column].type_id).map(Kind::name);
            let fix = match (cast, field) {
                _ if days => format!("Take the day in the query, `{converted}`.{null}"),
                (Some(cast), _) if *kind == Kind::Str => {
                    format!("Have the query give it as a text, `{cast}`.{null}")
                }
                (Some(cast), Some((field, _))) => format!("Have the query give it as a text, `{cast}`, and declare the field so, `{field}: {ty}`."),
                (Some(cast), None) => format!("Have the query give it as a text, `{cast}`, and read it into a `{ty}`."),
                (None, _) if money => format!("Have the query convert it, `{converted}`.{null}"),
                (None, Some((field, _))) => format!("Declare the field as the column is, `{field}: {ty}`, or, if the field is right, have the query convert the column, `{converted}`."),
                (None, None) => format!("Read it into the type the column has, `{ty}`, or have the query convert it, `{}`.", facts.converted(columns, *column, kind.cast())),
            };
            let expected = field.map_or(kind.name(), |(_, field)| &field.ty);
            let actual = match read_as {
                Some(read) => format!("{is}, read as {read}"),
                None => is,
            };
            told(fix).types(expected, actual)
        }
        Misfit::Missing {
            column,
            field,
            kind,
        } => {
            // The one column nobody takes, where there is one of the type.
            let mut spare = all.iter().filter_map(|problem| match problem.what {
                Misfit::Extra(at) if Kind::reading(columns[at].type_id) == Some(*kind) => Some(at),
                _ => None,
            });
            let missing =
                |p: &&Problem| matches!(&p.what, Misfit::Missing { kind: k, .. } if k == kind);
            let one = all.iter().filter(missing).count() == 1;
            told(match (spare.next(), spare.next()) {
                (Some(at), None) if one => {
                    let name = shown(&columns[at].name, 63);
                    let is = match facts.own.get(at) {
                        Some(true) => quoted(&name),
                        _ => "(…)".to_string(),
                    };
                    format!("If `{name}` is the one, write `{is} as {}` in the query.", quoted(column))
                }
                _ => format!("Select it in the query, as `{column}`, or take the field `{field}` out of the type."),
            })
        }
        Misfit::Extra(column) => {
            let (ty, cast) = field_type(columns, *column, facts, false);
            let name = shown(&columns[*column].name, 63);
            told(match cast {
                None if crate::navigation::is_field_name(&name) => {
                    format!(
                        "Declare the field, `{name}: {ty}`, or leave the column out of the query."
                    )
                }
                Some(cast) if crate::navigation::is_field_name(&name) => {
                    format!("Leave the column out of the query, or have it give a text, `{cast}`, and declare the field, `{name}: {ty}`.")
                }
                _ => {
                    "Give the column the name of a field, with `as`, or leave it out of the query."
                        .to_string()
                }
            })
        }
    }
}

/// A struct that takes rows of `columns`: with the name, the currencies, and
/// the secrets of the one the program has, where it has one.
fn row_struct(columns: &[Column], facts: &Facts, row: Option<(&Codec, usize)>) -> Option<String> {
    let declared = match row {
        Some((codec, row)) => match &codec.shapes[row] {
            Shape::Struct(record) => Some((codec, record)),
            _ => None,
        },
        None => None,
    };
    // One value read as one needs no struct.
    if declared.is_none() && row.is_some() && columns.len() == 1 {
        return None;
    }
    let names: Vec<&str> = columns.iter().map(|c| c.name.as_str()).collect();
    let mut seen = std::collections::HashSet::new();
    let sound = |name: &&str| crate::navigation::is_field_name(name) && name.len() <= 63;
    if columns.is_empty() || !names.iter().all(|name| sound(name) && seen.insert(*name)) {
        return None;
    }
    let index: HashMap<&str, usize> = names.iter().enumerate().map(|(i, n)| (*n, i)).collect();
    let is_money = |name: &str| {
        declared.is_some_and(|(codec, record)| {
            let field = record.by_name.get(name).map(|at| &record.fields[*at]);
            field.is_some_and(|f| matches!(rows::unwrapped(codec, f.shape).0, Shape::Money(_)))
        })
    };
    let pair = |name: &str| -> Option<(usize, usize)> {
        let of = |end: &str, kind| {
            let at = *index.get(format!("{name}{end}").as_str())?;
            let is = Kind::reading(columns[at].type_id) == Some(kind) || is_money(name);
            is.then_some(at)
        };
        let (amount, currency) = (of("_amount", Kind::Decimal)?, of("_currency", Kind::Str)?);
        // Money cannot say that only one of the two is `NULL`.
        let null = |at| facts.nullable.contains_key(&at);
        let full = |at| facts.full.contains(&at);
        if (null(amount) && full(currency)) || (full(amount) && null(currency)) {
            return None;
        }
        // A field of this name would take the place of the money.
        if index.contains_key(name) || !crate::navigation::is_field_name(name) {
            return None;
        }
        Some((amount, currency))
    };
    // What to select in place of a column that no such field takes.
    let note = |at: usize, cast: &str| {
        format!(
            "    // `{}` is of the type {}: select `{}`\n",
            names[at],
            facts.type_name(columns[at].type_id),
            facts.cast(columns, at, cast)
        )
    };
    let mut fields = Vec::new();
    for (at, name) in names.iter().enumerate() {
        let stem = name
            .strip_suffix("_amount")
            .or_else(|| name.strip_suffix("_currency"));
        let money = stem.and_then(|stem| Some((stem, pair(stem)?)));
        let (field, mut ty, note, null) = match money {
            // Written at the first of the two.
            Some((_, (amount, currency))) if at != amount.min(currency) => continue,
            Some((stem, (amount, currency))) => {
                let null = |at| facts.nullable.contains_key(&at);
                // The program has it as money, and the table does not yet.
                let notes = [(amount, Kind::Decimal), (currency, Kind::Str)]
                    .into_iter()
                    .filter(|(at, kind)| Kind::reading(columns[*at].type_id) != Some(*kind))
                    .map(|(at, kind)| note(at, kind.cast()))
                    .collect::<String>();
                (
                    stem,
                    "money".to_string(),
                    Some(notes),
                    null(amount) || null(currency),
                )
            }
            None => {
                let kind = Kind::reading(columns[at].type_id);
                let ty = kind.unwrap_or(Kind::Str).name().to_string();
                let note = kind.is_none().then(|| {
                    format!(
                        "    // a {}: select `{}`\n",
                        facts.type_name(columns[at].type_id),
                        facts.cast(columns, at, "text")
                    )
                });
                (*name, ty, note, facts.nullable.contains_key(&at))
            }
        };
        let was = declared.and_then(|(codec, record)| {
            let shape = record.fields[*record.by_name.get(field)?].shape;
            Some(rows::unwrapped(codec, shape))
        });
        let mut optional = null;
        if let Some((shape, was_optional, secret)) = was {
            if let (Shape::Money(Some(code)), "money") = (shape, ty.as_str()) {
                ty = format!("money[{code}]");
            }
            ty = rows::hidden(ty, secret);
            // It may know more than the catalogue: an outer join.
            optional |= was_optional;
        }
        if optional {
            ty = format!("Option[{ty}]");
        }
        fields.push(format!("{}    {field}: {ty}", note.unwrap_or_default()));
    }
    let name = declared.map_or("Row", |(_, record)| record.display.as_str());
    Some(format!("struct {name} {{\n{}\n}}", fields.join(",\n")))
}

/// The place in `text`, a source file, of the character `position`, from 1,
/// of the string that the literal at `literal` stands for, and of the word
/// that begins there. `None` when the literal is not what `sql` is: then
/// nothing is claimed.
fn place(text: &str, literal: Span, sql: &str, position: u32) -> Option<Span> {
    let start = LineIndex::new(text).offset(literal.start)?;
    if text[start..].starts_with("\"\"\"") {
        return place_in_lines(text, literal, sql, position);
    }
    let mut source = text[start..].chars().peekable();
    let mut at = literal.start;
    if source.next()? != '"' {
        return None;
    }
    at.column += 1;
    let wanted: Vec<char> = sql.chars().collect();
    // Where each character begins, and the literal's end.
    let mut starts = Vec::with_capacity(wanted.len() + 1);
    for &char in &wanted {
        starts.push(at);
        let mut read = source.next()?;
        at.column += 1;
        let raw = read != '\\';
        if !raw {
            at.column += 1;
            read = match source.next()? {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                other => other,
            };
        }
        // The lexer takes no text with a line's end in it; the end of a line
        // is counted all the same, not trusted to be impossible.
        if raw && matches!(read, '\n' | '\r') {
            if read == '\r' && source.peek() == Some(&'\n') {
                source.next();
            }
            read = '\n';
            at = Pos::new(at.line + 1, 1);
        }
        if read != char {
            return None;
        }
    }
    starts.push(at);
    if source.next()? != '"' {
        return None;
    }
    let first = (position as usize).checked_sub(1)?;
    if first > wanted.len() {
        return None;
    }
    if first == wanted.len() {
        // The end of the statement: the quote that closes it.
        return Some(Span::new(at, Pos::new(at.line, at.column + 1)));
    }
    Some(Span::new(starts[first], starts[word_end(&wanted, first)]))
}

/// [`place`] in a text over several lines (v0.92).
fn place_in_lines(text: &str, literal: Span, sql: &str, position: u32) -> Option<Span> {
    let (places, end) = crate::lexer::text_places(text, literal.start)?;
    let wanted: Vec<char> = sql.chars().collect();
    if !places.iter().map(|(ch, _)| ch).eq(&wanted) {
        return None;
    }
    let first = (position as usize).checked_sub(1)?;
    if first > wanted.len() {
        return None;
    }
    let Some((_, start)) = places.get(first) else {
        return Some(Span::new(end, Pos::new(end.line, end.column + 3)));
    };
    let last = word_end(&wanted, first) - 1;
    // A word ends in its line, but a text in it may go on in the next.
    let to = places[first..=last]
        .iter()
        .filter(|(ch, at)| at.line == start.line && *ch != '\n')
        .last()
        .map_or(*start, |(_, at)| *at);
    let wide = 1 + u32::from(text_at(text, to) == Some('\\'));
    Some(Span::new(*start, Pos::new(to.line, to.column + wide)))
}

fn text_at(text: &str, at: Pos) -> Option<char> {
    text[LineIndex::new(text).offset(at)?..].chars().next()
}

/// The end of the word at `first`: a name, whole with its table (`t."Name"`),
/// a number, a text, or one character of anything else.
fn word_end(sql: &[char], first: usize) -> usize {
    let mut at = first;
    while let Some(&char) = sql.get(at) {
        let before = (at > first).then(|| sql[at - 1]);
        if matches!(char, '"' | '\'') && matches!(before, None | Some('.')) {
            let end = sql[at + 1..].iter().position(|c| *c == char);
            at = end.map_or(at + 1, |n| at + n + 2);
            // `"t"."Name"` goes on.
            if char != '"' || sql.get(at) != Some(&'.') {
                break;
            }
        } else if char.is_alphanumeric() || matches!(char, '_' | '$' | '.') {
            at += 1;
        } else {
            break;
        }
    }
    at.max(first + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text under the place of `position` in the only literal of `text`.
    fn under(text: &str, sql: &str, position: u32) -> Option<(u32, String)> {
        let line = text.lines().position(|line| line.contains('"')).unwrap();
        let source = text.lines().nth(line).unwrap();
        let column = source.chars().position(|c| c == '"').unwrap();
        let start = Pos::new(line as u32 + 1, column as u32 + 1);
        let found = place(text, Span::new(start, start), sql, position)?;
        assert_eq!(found.start.line, line as u32 + 1);
        let (from, to) = (found.start.column as usize, found.end.column as usize);
        let under: String = source.chars().skip(from - 1).take(to - from).collect();
        Some((found.start.column, under))
    }

    #[test]
    fn a_position_is_found_through_escapes_and_characters_of_many_bytes() {
        let text = "\n  é := \"select \\\"ü\\\", 'ö\\\\',\\n\\tprize, \\{ from t\"  // \"x\"\n";
        let sql = "select \"ü\", 'ö\\',\n\tprize, { from t";
        let at = |what: &str| sql[..sql.find(what).unwrap()].chars().count() as u32 + 1;
        let word = |what: &str| under(text, sql, at(what)).unwrap().1;
        assert_eq!(word("prize"), "prize");
        assert_eq!(word("\"ü\""), "\\\"ü\\\"");
        assert_eq!(word("'ö"), "'ö\\\\'");
        assert_eq!(word("{"), "\\{");
        assert_eq!(word(", {"), ",");
        assert_eq!(under(text, sql, 1), Some((9, "select".to_string())));
        // The end of the statement, and past it.
        let end = sql.chars().count() as u32 + 1;
        assert_eq!(under(text, sql, end).unwrap().1, "\"");
        assert_eq!(under(text, sql, end + 1), None);
        assert_eq!(under(text, sql, 0), None);
        assert_eq!(under(text, sql, u32::MAX), None);
        for (sql, word) in [
            ("t.prize,", "t.prize"),
            ("t.\\\"Prize\\\" from", "t.\\\"Prize\\\""),
            ("\\\"t\\\".\\\"a b\\\".c d", "\\\"t\\\".\\\"a b\\\".c"),
            ("'a b'.c", "'a b'"),
            ("\\\"open", "\\\""),
            ("$1::x", "$1"),
            ("= $1", "="),
        ] {
            let text = format!("\"{sql}\"");
            let sql = sql.replace('\\', "");
            assert_eq!(under(&text, &sql, 1).unwrap().1, word);
        }
        // In a text over several lines, whose indentation is not in the SQL.
        let text = "x := f(\"\"\"\r\n    select \"ü\", 'ö\\\\'\n\n      from t\n    where prize\n    \"\"\", 1)";
        let sql = "select \"ü\", 'ö\\'\n\n  from t\nwhere prize";
        let start = Pos::new(1, 8);
        let at = |what: &str| {
            let position = sql[..sql.find(what).unwrap()].chars().count() as u32 + 1;
            let found = place(text, Span::new(start, start), sql, position).unwrap();
            assert_eq!(found.start.line, found.end.line);
            (found.start.line, found.start.column, found.end.column)
        };
        assert_eq!(at("select"), (2, 5, 11));
        assert_eq!(at("'ö"), (2, 17, 22));
        assert_eq!(at("from"), (4, 7, 11));
        assert_eq!(at("prize"), (5, 11, 16));
        let end = sql.chars().count() as u32 + 1;
        let end = place(text, Span::new(start, start), sql, end).unwrap();
        assert_eq!((end.start, end.end), (Pos::new(6, 5), Pos::new(6, 8)));
        // Not the literal it is said to be.
        assert_eq!(under(text, "select 1", 1), None);
        assert_eq!(under("\"select 1", "select 1", 1), None);
    }
}
