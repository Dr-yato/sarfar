//! Running the built-ins of databases (v0.86): `db_query`, `db_query_one`,
//! `db_query_optional`, `db_execute`, and the ends of a transaction, which
//! only the prelude's `db_transaction` names. [`crate::db`] speaks to the
//! server; this file counts what comes back, turns it into values, and
//! writes what was done into the audit log.
//!
//! **Nothing is left half done.** Every statement runs in a transaction: the
//! one `db_transaction` opened, or one of its own, which is committed only
//! when the statement's rows were read into the program's type, its
//! invariants included, and its record is in the log. Any other end, an
//! `Err`, a limit, a broken contract, or the death of this process, commits
//! nothing: what does not send `COMMIT` is rolled back by the server when the
//! connection closes.
//!
//! **A test keeps nothing (v0.92).** In a `test` block every transaction of
//! the program is a savepoint inside one that is opened at the first use of
//! the database and always rolled back ([`Connection::in_test`]). A commit asks
//! for the deferred constraints as a real one would, and gives the savepoint
//! back; the test's next statement sees what it wrote, and nobody else ever
//! does.
//!
//! **Nothing is done twice.** A statement or a transaction that failed is an
//! `Err` for the program. It is never sent again from here.

use std::rc::Rc;

use super::json::tree_bytes;
use super::value::Value;
use super::{Rt, Vm};
use crate::ast::{AllowKind, Builtin};
use crate::audit::Event;
use crate::db::rows::{self, row_shape, Kind, Plan};
use crate::db::wire::{Connection, Failure, Next, Session, MAX_MESSAGE, MAX_SENT};
use crate::db::{Database, Databases};
use crate::diagnostics::ErrorId;
use crate::json::{Codec, Tree};
use crate::span::Span;
use crate::Interface;

/// The steps a statement costs besides its text and its rows: what a server
/// does with one is far more than a step of the interpreter.
const STATEMENT_STEPS: u64 = 1_000;
/// The most bytes the values of one result may take, as the memory limit
/// counts them, whatever that limit is: a server cannot fill the host's
/// memory of a run without one.
const MAX_RESULT: u64 = 256 << 20;
/// How much a result grows between two looks at the memory limit.
const LOOK: u64 = 64 << 10;

/// A call of a database as compiled: everything but the values.
pub(super) struct Call {
    pub(super) which: Builtin,
    pub(super) database: String,
    pub(super) sql: String,
    /// What each value is sent as.
    pub(super) kinds: Vec<Kind>,
    /// What the rows are read into; `None` for `db_execute`.
    pub(super) codec: Option<Rc<Codec>>,
}

/// The sessions of a run.
#[derive(Default)]
pub(super) struct Sessions {
    open: Vec<(String, Connection)>,
    /// The databases this test has begun its transaction on (v0.92).
    tested: Vec<String>,
    transaction: Option<Transaction>,
    /// The statement that was sent and is not in the log yet.
    running: Option<Running>,
}

struct Transaction {
    database: String,
    /// A statement in it failed, so it can only be rolled back.
    failed: bool,
    span: Span,
}

struct Running {
    call: Rc<Call>,
    /// In a transaction of its own, not one of `db_transaction`.
    own: bool,
    rows: u64,
    span: Span,
}

/// Why a statement gave no result: a word for the log, which quotes nothing,
/// and the message of the program's `Err`.
struct Trouble {
    word: String,
    message: String,
}

type Outcome<T> = Result<T, Trouble>;

fn trouble<T>(word: &str, message: String) -> Outcome<T> {
    Err(Trouble {
        word: word.to_string(),
        message,
    })
}

/// What went wrong between this process and the server, for the program.
/// The code comes first, so that a program can ask for it with
/// `starts_with(error, "SQLSTATE 40001")`.
fn failed(database: &str, failure: Failure) -> Trouble {
    let (word, message) = match failure {
        Failure::Refused { code, message } => (
            code.clone(),
            format!("SQLSTATE {code}: {message} (database `{database}`)"),
        ),
        Failure::Lost(why) => (
            "connection".to_string(),
            format!("the database `{database}` cannot be used: {why}"),
        ),
        Failure::TooLong(bytes) => (
            "too_large".to_string(),
            format!("the database `{database}` sent a row of {bytes} bytes, more than the {MAX_MESSAGE} one may have: select less"),
        ),
    };
    Trouble { word, message }
}

/// What a statement gave.
enum Done {
    Changed(u64),
    Rows(Tree),
}

impl Sessions {
    /// Take the session with `database` out. Whoever does not put it back
    /// closes it, and the server rolls back what was open.
    fn take(&mut self, database: &str) -> Option<Connection> {
        let at = self.open.iter().position(|(name, _)| name == database)?;
        Some(self.open.swap_remove(at).1)
    }

    /// The session with `database`, one that is open or a new one. A test
    /// has only one with each: what it did there ended with it, and a second
    /// one would show it tables in which none of that ever happened.
    fn session(
        &mut self,
        database: &Database,
        all: &Databases,
        in_test: bool,
    ) -> Result<Connection, Failure> {
        let name = &database.name;
        if let Some(session) = self.take(name) {
            return Ok(session);
        }
        if self.tested.contains(name) {
            return Err(Failure::Lost("its connection was lost in this test, and with it everything the test did there: nothing after that says what a run would do".to_string()));
        }
        let session = Connection::open(database, all)?;
        if in_test {
            self.tested.push(name.clone());
        }
        Ok(session)
    }

    fn put(&mut self, database: &str, connection: Connection) {
        self.open.push((database.to_string(), connection));
    }
}

/// The end of a transaction of a test that is kept: the constraints that
/// wait for a commit are held against it now, and what their triggers do is
/// kept with it. Then those that wait at the start of a transaction are put
/// back to waiting, by their names, since `ALL` would name also those that
/// do not. One that has its name with another that cannot wait, or whose
/// schema this user may not use, stays asked at once, which refuses more
/// than a run and never less.
const KEEP: &str = "SET CONSTRAINTS ALL IMMEDIATE; DO $$ DECLARE waiting text; BEGIN SELECT string_agg(DISTINCT format('%I.%I', n.nspname, c.conname), ', ') INTO waiting FROM pg_catalog.pg_constraint c JOIN pg_catalog.pg_namespace n ON n.oid = c.connamespace WHERE c.condeferred AND has_schema_privilege(n.oid, 'USAGE') AND NOT EXISTS (SELECT FROM pg_catalog.pg_constraint o WHERE o.conname = c.conname AND o.connamespace = c.connamespace AND NOT o.condeferrable); IF waiting IS NOT NULL THEN EXECUTE 'SET CONSTRAINTS ' || waiting || ' DEFERRED'; END IF; END $$; RELEASE SAVEPOINT sarfar";
/// The same for a transaction that may only read.
const KEEP_READ: &str = "RELEASE SAVEPOINT sarfar";
/// The end of a transaction of a test that is taken back.
const TAKE_BACK: &str = "ROLLBACK TO SAVEPOINT sarfar; RELEASE SAVEPOINT sarfar";

/// How a transaction begins. `SET LOCAL` ends with it, so a server between
/// this process and the database (a pooler) sees whole transactions only.
/// With `extra_float_digits` a `float` comes with every digit it needs to be
/// the same again: a user, a database, or a PostgreSQL before 12 may have it
/// at a value that rounds to 15 of them. In a test it is a savepoint, after
/// the first time only that.
fn begin(
    database: &Database,
    connection: &mut Connection,
    milliseconds: u128,
    in_test: bool,
) -> String {
    let settings =
        format!("SET LOCAL statement_timeout = {milliseconds}; SET LOCAL extra_float_digits = 3");
    if connection.in_test {
        return format!("SAVEPOINT sarfar; {settings}");
    }
    // Also when the server refuses it: what is then sent to roll it back is
    // refused too, and the session is closed.
    connection.in_test = in_test;
    format!(
        "BEGIN ISOLATION LEVEL {} {}; {settings}{}",
        // A standby has no serializable transactions; its snapshot is
        // consistent, and nothing can be written there.
        if connection.standby {
            "REPEATABLE READ"
        } else {
            "SERIALIZABLE"
        },
        if database.writes {
            "READ WRITE"
        } else {
            "READ ONLY"
        },
        if in_test { "; SAVEPOINT sarfar" } else { "" },
    )
}

impl<'a> Vm<'a> {
    /// The grant of the database a call names. The run compared the grants
    /// with the declarations before it started, so only a test gets here
    /// without one.
    fn granted(&self, name: &str, writes: bool, span: Span) -> Rt<&'a Database> {
        let options = self.io.options();
        if let Some(database) = options.databases.named(name) {
            return Ok(database);
        }
        let kind = if writes || options.databases.wanted.iter().any(|wanted| wanted == name) {
            AllowKind::DbWrite
        } else {
            AllowKind::DbRead
        };
        let flag = crate::capabilities::database_flag(kind, name);
        let fix = match options.interface {
            Interface::Cli => format!("Test against a database that is there for tests: `sarfar test {flag}`. What a test writes is rolled back when it ends. A rule that takes its data as arguments is tested without a database."),
            Interface::Mcp => format!("No tool of `sarfar mcp` gives a program a database. Test the rules that take their data as arguments here, and the rest with `sarfar test {flag}`."),
        };
        Err(self.diag(
            ErrorId::DatabaseNotGranted,
            self.user_span(span),
            format!("permission denied: the database `{name}` is not granted"),
            Some(fix),
        ))
    }

    /// One statement: its values are on the stack.
    pub(super) fn database(&mut self, call: &Rc<Call>, span: Span) -> Rt<()> {
        // Texts of their own, which count like any while they are made: a
        // value may be given as a loan, and one value many times.
        let mut values = Vec::with_capacity(call.kinds.len());
        let mut bytes = call.sql.len();
        let (mut held, mut looked) = (0u64, 0u64);
        for kind in call.kinds.iter().rev() {
            let value = self.pop(span)?;
            if bytes > MAX_SENT {
                continue;
            }
            let value = self.sent(value, *kind, span)?;
            let len = value.as_ref().map_or(0, String::len);
            bytes += len;
            held += super::record::text_size(len as u64);
            values.push(value);
            if held - looked > LOOK {
                looked = held;
                self.reserve(held, "the values of a statement", span)?;
            }
        }
        values.reverse();
        self.pre_charge(STATEMENT_STEPS + bytes as u64 / 64)?;
        let database = self.granted(&call.database, call.which == Builtin::DbExecute, span)?;
        let own = self
            .db
            .transaction
            .as_ref()
            .is_none_or(|open| open.database != call.database);
        self.db.running = Some(Running {
            call: Rc::clone(call),
            own,
            rows: 0,
            span,
        });
        let done = if bytes > MAX_SENT {
            trouble(
                "too_large",
                format!(
                    "the values of this statement take more than the {MAX_SENT} bytes one may send"
                ),
            )
        } else {
            self.exchange(call, database, &values, own, span)?
        };
        match (done, &call.codec) {
            (Ok(Done::Rows(tree)), Some(codec)) => self.built(tree, codec, &[], span, true),
            (Ok(Done::Rows(_)), None) => Err(self.internal(span, "rows without a type")),
            (Ok(Done::Changed(count)), _) => {
                self.sent_rows(count);
                match self.settle(None)? {
                    Ok(()) => {
                        let count = i64::try_from(count).unwrap_or(i64::MAX);
                        let ok = self.variant("Result.Ok", vec![Value::Int(count)], span)?;
                        self.stack.push(ok);
                        Ok(())
                    }
                    Err(message) => self.decode_failed(message, span),
                }
            }
            (Err(trouble), _) => {
                // What was wrong first is what the program is told.
                let _ = self.settle(Some(trouble.word))?;
                self.decode_failed(trouble.message, span)
            }
        }
    }

    fn sent_rows(&mut self, count: u64) {
        if let Some(running) = &mut self.db.running {
            running.rows = count;
        }
    }

    /// A value in the text form of the type it is sent as. `None` is `NULL`.
    fn sent(&self, value: Value, kind: Kind, span: Span) -> Rt<Option<String>> {
        let value = match value {
            Value::Ref { slot, path, .. } => self.value_at(slot, &path).cloned(),
            value => Some(value),
        };
        let value = match value {
            Some(Value::Struct { shape, mut fields }) if shape.name == "Option.Some" => {
                fields.0.pop()
            }
            Some(Value::Struct { shape, .. }) if shape.name == "Option.None" => return Ok(None),
            value => value,
        };
        Ok(Some(match (value, kind) {
            (Some(Value::Int(n)), Kind::Int) => n.to_string(),
            (Some(Value::Float(x)), Kind::Float) => format!("{x:?}"),
            (Some(Value::Decimal(d)), Kind::Decimal) => d.to_text(),
            (Some(Value::Date(d)), Kind::Date) => d.to_text(),
            (Some(Value::Str(s)), Kind::Str) => s,
            (Some(Value::Bool(b)), Kind::Bool) => b.to_string(),
            _ => return Err(self.internal(span, "a value of a statement is not of its type")),
        }))
    }

    /// Send the statement and read what it gives. A session that can go on
    /// is put back; any other is closed, also when the run stops in here.
    fn exchange(
        &mut self,
        call: &Call,
        database: &Database,
        values: &[Option<String>],
        own: bool,
        span: Span,
    ) -> Rt<Outcome<Done>> {
        let name = call.which.name();
        let all = &self.io.options().databases;
        if !own && self.db.transaction.as_ref().is_some_and(|open| open.failed) {
            return Ok(trouble(
                "25P02",
                "SQLSTATE 25P02: an earlier statement of this transaction failed, so the transaction can only be rolled back: return its `Err`".to_string(),
            ));
        }
        let mut session = match self.db.session(database, all, self.in_test) {
            Ok(session) => session,
            Err(failure) => return Ok(Err(failed(&call.database, failure))),
        };
        let time = all.time();
        session.allow(time);
        let ids: Vec<u32> = call.kinds.iter().map(|kind| kind.id()).collect();
        let begin = own.then(|| begin(database, &mut session, time.as_millis(), self.in_test));
        let columns = match session.prepare(begin.as_deref(), &call.sql, &ids) {
            Ok(columns) => columns,
            Err(failure) => return Ok(self.refused(call, session, failure)),
        };
        // Whether the rows fit is known before the statement runs.
        let plan = match (columns, &call.codec) {
            (None, None) => None,
            (Some(columns), Some(codec)) => {
                match Plan::new(&columns, codec, row_shape(codec, call.which)) {
                    Ok(plan) => Some(plan),
                    Err(why) => {
                        self.db.put(&call.database, session);
                        return Ok(trouble("columns", why));
                    }
                }
            }
            (columns, _) => {
                self.db.put(&call.database, session);
                return Ok(trouble(
                    "columns",
                    if columns.is_some() {
                        rows::RETURNS_ROWS.to_string()
                    } else {
                        rows::returns_none(name)
                    },
                ));
            }
        };
        // One row more than wanted is enough to know that there are more.
        let most = if call.which == Builtin::DbQuery { 0 } else { 2 };
        if let Err(failure) = session.run(values, if plan.is_some() { most } else { 0 }) {
            return Ok(self.refused(call, session, failure));
        }
        let limited = self.budget.limited();
        let longest = if limited { self.budget.limit } else { u64::MAX };
        let (mut rows, mut held, mut looked) = (Vec::new(), 0u64, 0u64);
        let changed = loop {
            let row = match session.next(longest) {
                Ok(Next::Row(row)) => row,
                Ok(Next::End(count)) => break count,
                Err(Failure::TooLong(bytes)) if bytes <= MAX_MESSAGE => {
                    self.reserve(super::record::text_size(bytes), name, span)?;
                    return Err(self.internal(span, "a row over the memory limit fit under it"));
                }
                Err(failure) => return Ok(self.refused(call, session, failure)),
            };
            self.pre_charge(1 + row.len() as u64 / 64)?;
            let Some(plan) = &plan else {
                return Ok(trouble(
                    "rows",
                    "the server sent rows of a statement that has none".to_string(),
                ));
            };
            let at = if call.which == Builtin::DbQuery {
                format!("$[{}]", rows.len())
            } else {
                "$".to_string()
            };
            let tree = match plan.row(&row, &at) {
                Ok(tree) => tree,
                Err(why) => {
                    self.leave(&call.database, session);
                    return Ok(trouble("rows", why));
                }
            };
            held += tree_bytes(&tree);
            rows.push(tree);
            if held > MAX_RESULT {
                self.leave(&call.database, session);
                return Ok(trouble(
                    "too_large",
                    format!("the rows of this query take more than {MAX_RESULT} bytes as values: select fewer rows, or have the database add them up"),
                ));
            }
            if held - looked > LOOK {
                looked = held;
                self.reserve(held, name, span)?;
            }
        };
        self.reserve(held, name, span)?;
        // The server says how many rows it sent, and stops before the end
        // only where that was asked for. Fewer than there are must not look
        // like all of them.
        let whole = match changed {
            _ if plan.is_none() => true,
            Some(count) => count == rows.len() as u64,
            None => most != 0 && rows.len() as u64 == u64::from(most),
        };
        if !whole {
            let why = "the server does not speak PostgreSQL's protocol: another number of rows than it says";
            return Ok(Err(failed(&call.database, Failure::Lost(why.to_string()))));
        }
        self.db.put(&call.database, session);
        if plan.is_none() {
            return Ok(match changed {
                Some(count) => Ok(Done::Changed(count)),
                None => trouble(
                    "rows",
                    "the server did not say how many rows were changed".to_string(),
                ),
            });
        }
        self.sent_rows(rows.len() as u64);
        let first = |mut rows: Vec<Tree>| rows.swap_remove(0);
        Ok(match (call.which, rows.len()) {
            (Builtin::DbQuery, _) => Ok(Done::Rows(Tree::List(rows))),
            (Builtin::DbQueryOptional, 0) => Ok(Done::Rows(Tree::None)),
            (Builtin::DbQueryOptional, 1) => Ok(Done::Rows(Tree::Some(Box::new(first(rows))))),
            (_, 1) => Ok(Done::Rows(first(rows))),
            (_, 0) => trouble("rows", "the query found no row, and `db_query_one` gives exactly one: `db_query_optional` gives `None` for a row that may not be there".to_string()),
            _ => trouble("rows", format!("the query found more than one row, and `{name}` gives at most one: say which in the query, or read them all with `db_query`")),
        })
    }

    /// Leave a statement whose other rows are not wanted. The session is
    /// closed, which takes the statement back. A test, whose other steps are
    /// in the same session, reads the rows to their end in place of that.
    fn leave(&mut self, database: &str, mut session: Connection) {
        if session.in_test && session.finish().is_ok() {
            self.db.put(database, session);
        }
    }

    /// A failed exchange. The session goes on only after a refusal.
    fn refused<T>(&mut self, call: &Call, session: Connection, failure: Failure) -> Outcome<T> {
        if matches!(failure, Failure::Refused { .. }) {
            self.db.put(&call.database, session);
        }
        Err(failed(&call.database, failure))
    }

    /// End the statement that ran: write its record and, when it had a
    /// transaction of its own, commit it, or roll it back after `error`. An
    /// `Err` here is a commit that failed. The record comes first: a log
    /// that cannot take it stops the program before anything is kept.
    pub(super) fn settle(&mut self, error: Option<String>) -> Rt<Result<(), String>> {
        let Some(running) = &self.db.running else {
            return Ok(Ok(()));
        };
        // A record that cuts its text hashes all of it.
        let sql = running.call.sql.len();
        if self.audited() && sql > crate::audit::RECORD_TEXT {
            self.pre_charge(sql as u64 / 16)?;
        }
        let Some(running) = self.db.running.take() else {
            return Ok(Ok(()));
        };
        let failed = error.is_some();
        self.note_statement(&running, error)?;
        let database = &running.call.database;
        if !running.own {
            if let Some(open) = self.db.transaction.as_mut().filter(|_| failed) {
                open.failed = true;
            }
            return Ok(Ok(()));
        }
        if !failed {
            return self.commit(database, running.span);
        }
        self.roll_back(database);
        Ok(Ok(()))
    }

    fn note_statement(&mut self, running: &Running, error: Option<String>) -> Rt<()> {
        if !self.audited() {
            return Ok(());
        }
        let event = Event::Database {
            database: running.call.database.clone(),
            statement: running.call.sql.clone(),
            parameters: running.call.kinds.len() as u64,
            rows: error.is_none().then_some(running.rows),
            error,
            transaction: !running.own,
        };
        self.put_record(running.span, event)
    }

    fn note(
        &mut self,
        span: Span,
        database: &str,
        action: &'static str,
        error: Option<String>,
    ) -> Rt<()> {
        if !self.audited() {
            return Ok(());
        }
        self.put_record(
            span,
            Event::Transaction {
                database: database.to_string(),
                action,
                error,
            },
        )
    }

    /// Send `COMMIT`. A commit that was refused did not happen; of one that
    /// got no answer nobody here knows whether it did.
    fn commit(&mut self, database: &str, span: Span) -> Rt<Result<(), String>> {
        let lost = "the connection to the database was lost before the commit";
        let (action, word, message) = match self.db.take(database) {
            None => ("commit_failed", "connection".to_string(), lost.to_string()),
            Some(mut session) if session.in_test => {
                session.allow(self.io.options().databases.time());
                let granted = self.io.options().databases.named(database);
                let writes = granted.is_some_and(|d| d.writes);
                match session.simple(if writes { KEEP } else { KEEP_READ }) {
                    Ok((_, Session::InTransaction)) => {
                        self.db.put(database, session);
                        return Ok(Ok(()));
                    }
                    Ok(_) => ("commit_failed", "connection".to_string(), lost.to_string()),
                    Err(failure) => {
                        if matches!(failure, Failure::Refused { .. }) {
                            self.db.put(database, session);
                            self.roll_back(database);
                        }
                        let trouble = failed(database, failure);
                        ("commit_failed", trouble.word, trouble.message)
                    }
                }
            }
            Some(mut session) => {
                session.allow(self.io.options().databases.time());
                match session.simple("COMMIT") {
                    Ok((tag, Session::Idle)) if tag == "COMMIT" => {
                        self.db.put(database, session);
                        let granted = self.io.options().databases.named(database);
                        self.asking.commits += u64::from(granted.is_some_and(|d| d.writes));
                        return Ok(Ok(()));
                    }
                    // The answer to a transaction in which something failed.
                    Ok(_) => (
                        "commit_failed",
                        "25P02".to_string(),
                        format!("the database `{database}` rolled the transaction back in place of committing it"),
                    ),
                    Err(failure @ Failure::Refused { .. }) => {
                        self.db.put(database, session);
                        let trouble = failed(database, failure);
                        ("commit_failed", trouble.word, trouble.message)
                    }
                    Err(failure) => {
                        let trouble = failed(database, failure);
                        ("commit_unknown", trouble.word, format!("{}. The commit was sent and not answered, so whether it was made is not known: look before you do it again", trouble.message))
                    }
                }
            }
        };
        self.note(span, database, action, Some(word))?;
        Ok(Err(message))
    }

    /// Send `ROLLBACK`; a session that does not take it is closed, which
    /// does the same.
    fn roll_back(&mut self, database: &str) {
        let Some(mut session) = self.db.take(database) else {
            return;
        };
        session.allow(self.io.options().databases.time());
        let done = if session.in_test {
            matches!(session.simple(TAKE_BACK), Ok((_, Session::InTransaction)))
        } else {
            matches!(session.simple("ROLLBACK"), Ok((_, Session::Idle)))
        };
        if done {
            self.db.put(database, session);
        }
    }

    /// The three built-ins of the prelude's `db_transaction`.
    pub(super) fn transaction(&mut self, which: Builtin, span: Span) -> Rt<Value> {
        let name = self.pop_str(span)?;
        let done = match which {
            Builtin::DbBegin => self.begin_transaction(&name, span)?,
            _ => {
                let Some(open) = self.db.transaction.take() else {
                    return Err(self.internal(span, "a transaction ended before it began"));
                };
                if which == Builtin::DbRollback || open.failed {
                    self.roll_back(&name);
                    self.note(span, &name, "rollback", None)?;
                    if which == Builtin::DbRollback {
                        Ok(())
                    } else {
                        Err("the transaction was rolled back, though its function returned `Ok`: a statement in it had failed, so nothing of it was kept".to_string())
                    }
                } else {
                    // In the log before it is in the database. A commit that
                    // then fails has a second record.
                    if let Err(stop) = self.note(span, &name, "commit", None) {
                        self.db.transaction = Some(open);
                        return Err(stop);
                    }
                    self.commit(&name, span)?
                }
            }
        };
        match done {
            Ok(()) => self.variant("Result.Ok", vec![Value::Int(0)], span),
            Err(message) => self.variant("Result.Err", vec![Value::Str(message)], span),
        }
    }

    /// The record of a transaction that did not begin, and the `Err` of it.
    fn not_begun(&mut self, name: &str, failure: Failure, span: Span) -> Rt<Result<(), String>> {
        let trouble = failed(name, failure);
        self.note(span, name, "begin_failed", Some(trouble.word))?;
        Ok(Err(trouble.message))
    }

    fn begin_transaction(&mut self, name: &str, span: Span) -> Rt<Result<(), String>> {
        if let Some(open) = &self.db.transaction {
            let line = crate::sources::local_line(self.user_span(open.span).start.line);
            let at = self.user_span(span);
            return Err(self.diag(
                ErrorId::NestedTransaction,
                at,
                format!(
                    "a transaction of the database `{}` is open (line {line}), and this one would begin inside it",
                    open.database
                ),
                Some("One run has one transaction at a time, so that what a function wrote is kept or taken back as a whole. Take the statements out of the inner `db_transaction`, into a function that both places call, and let the outermost caller begin the transaction. The open one is rolled back.".into()),
            ));
        }
        self.pre_charge(STATEMENT_STEPS)?;
        let database = self.granted(name, false, span)?;
        let all = &self.io.options().databases;
        let mut session = match self.db.session(database, all, self.in_test) {
            Ok(session) => session,
            Err(failure) => return self.not_begun(name, failure, span),
        };
        session.allow(all.time());
        let begin = begin(database, &mut session, all.time().as_millis(), self.in_test);
        match session.simple(&begin) {
            Ok((_, Session::InTransaction)) => {}
            Ok(_) => {
                let why = "it did not begin a transaction".to_string();
                return self.not_begun(name, Failure::Lost(why), span);
            }
            Err(failure) => {
                if matches!(failure, Failure::Refused { .. }) {
                    self.db.put(name, session);
                    self.roll_back(name);
                }
                return self.not_begun(name, failure, span);
            }
        }
        self.db.put(name, session);
        self.db.transaction = Some(Transaction {
            database: name.to_string(),
            failed: false,
            span: self.user_span(span),
        });
        self.note(span, name, "begin", None)?;
        Ok(Ok(()))
    }

    /// The end of the run, however it came: what is open is rolled back, and
    /// the log says so. Nothing here can fail for the program, which has
    /// ended.
    pub(super) fn close_databases(&mut self) {
        if let Some(running) = self.db.running.take() {
            let _ = self.note_statement(&running, Some("stopped".to_string()));
        }
        if let Some(open) = self.db.transaction.take() {
            let _ = self.note(open.span, &open.database, "rollback", None);
        }
        let time = self.io.options().databases.time();
        for (_, mut session) in std::mem::take(&mut self.db.open) {
            if session.in_test {
                // Waited for, so that the next test finds no lock of this
                // one. Closing the session does the same a little later.
                session.allow(time);
                let _ = session.simple("ROLLBACK");
            }
            session.close();
        }
    }
}
