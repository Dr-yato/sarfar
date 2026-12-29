//! Databases (v0.86): the types of `db_query`, `db_query_one`,
//! `db_query_optional`, and `db_execute`, and the rules of their first two
//! arguments, which are literals.
//!
//! The SQL is a text of the source and nothing else: no name, no `+`, no
//! interpolation. So the statement a program sends is known before it runs,
//! by the checker and by a reviewer, and no value can become a part of it: a
//! value goes after the SQL and is sent beside it. The rows of a query are
//! read into the type of the place the result goes, as `from_json` reads a
//! document.

use super::json::{mentions_free_param, result_of, Use};
use super::Checker;
use crate::ast::*;
use crate::db::sql::{self, Verb};
use crate::diagnostics::ErrorId;
use crate::pretty::expr_text;
use crate::span::Span;

/// The types a column is read into and a value is sent as.
fn plain(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Int | Type::Float | Type::Decimal | Type::Date | Type::String | Type::Bool
    )
}

/// `ty` without an `Option` and, under it, a `secret`.
fn unwrapped(ty: &Type) -> &Type {
    let inner = match ty {
        Type::Enum(name, args) if name == "Option" && args.len() == 1 => &args[0],
        other => other,
    };
    match inner {
        Type::Secret(inner) => inner,
        other => other,
    }
}

const PLAIN: &str = "`int`, `decimal`, `string`, `bool`, `date`, or `float`";

impl Checker {
    /// Whether `expr` is a call of a query, whose result type comes from the
    /// place it goes to.
    pub(super) fn is_query(&self, expr: &Expr) -> bool {
        let Expr::Call { callee, .. } = expr else {
            return false;
        };
        matches!(callee.as_ref(), Expr::Name { name, .. }
            if self.is_builtin_name(name)
                && Builtin::from_name(name)
                    .is_some_and(|which| which.is_sql() && which != Builtin::DbExecute))
    }

    /// The first argument of a call of a database, which is a literal name.
    pub(super) fn database_name(&mut self, function: &str, arg: &Expr) {
        let name = match arg {
            Expr::Str { parts, .. } => literal_text(parts),
            _ => None,
        };
        if name.as_deref().is_some_and(crate::db::is_name) {
            return;
        }
        self.emit(
            ErrorId::DatabaseCall,
            arg.span(),
            match name {
                Some(_) => format!("`{}` is not the name of a database", expr_text(arg)),
                None => format!("the database of `{function}` is a name written out, not a value"),
            },
            Some(format!("Write the name in quotes, a letter followed by letters, digits, and `_`: `{function}(\"shop\", ...)`, and declare it at the top of this file: `@allow(db_read: \"shop\")`, or `db_write` to change it. So a reader sees every database a program can reach.")),
            None,
            None,
        );
    }

    /// A built-in of databases, or `db_transaction`, named where a value is
    /// expected: called through a value, its database would not be known
    /// before the program runs.
    pub(super) fn database_as_value(&mut self, name: &str, span: Span) {
        let call = if name == crate::capabilities::DB_TRANSACTION {
            "db_transaction(\"shop\", body)".to_string()
        } else {
            format!("{name}(\"shop\", \"...\")")
        };
        self.emit(
            ErrorId::NotAFunction,
            span,
            format!("`{name}` cannot be used as a value"),
            Some(format!("Write a function that calls it, with the database and the SQL written out, `{call}`, and use that function as the value.")),
            None,
            Some("built-in function".into()),
        );
    }

    /// Type a call of one of the four built-ins that send a statement.
    pub(super) fn synth_sql(
        &mut self,
        which: Builtin,
        args: &[Expr],
        span: Span,
        expected: Option<&Type>,
    ) -> Type {
        let name = which.name();
        self.json.remove(&span);
        for literal in &args[..2] {
            let _ = self.check_expr(literal, Some(&Type::String));
        }
        self.database_name(name, &args[0]);
        let statement = self.statement(which, args, span);
        for (at, arg) in args.iter().enumerate().skip(2) {
            self.sql_value(name, arg, at - 1);
        }
        if which == Builtin::DbExecute {
            return result_of(Type::Int);
        }
        let ty = self.rows_type(which, args, span, expected);
        if statement.is_none() {
            // Nothing about the rows of a statement that is none.
            return ty.map_or(Type::Error, result_of);
        }
        let Some(target) = ty else {
            return Type::Error;
        };
        if let Some((codec, _)) = self.json_codec(&target, span, Use::Rows) {
            self.json.insert(span, codec);
        }
        result_of(target)
    }

    /// The SQL: a literal, one statement, of a kind the built-in sends, with
    /// as many parameters as values follow it.
    fn statement(&mut self, which: Builtin, args: &[Expr], span: Span) -> Option<sql::Statement> {
        let name = which.name();
        let refuse = |cx: &mut Self, at: Span, message: String, fix: String| {
            cx.emit(ErrorId::DatabaseCall, at, message, Some(fix), None, None);
            None
        };
        let text = match &args[1] {
            Expr::Str { parts, .. } => literal_text(parts),
            _ => None,
        };
        let Some(text) = text else {
            // `"select ..." + " from ..."`: for the sake of short lines (v0.92).
            fn pieces(expr: &Expr) -> bool {
                match expr {
                    Expr::Str { parts, .. } => literal_text(parts).is_some(),
                    Expr::Binary {
                        op: BinOp::Add,
                        left,
                        right,
                        ..
                    } => pieces(left) && pieces(right),
                    _ => false,
                }
            }
            if pieces(&args[1]) {
                return refuse(
                    self,
                    args[1].span(),
                    format!("the SQL of `{name}` must be one text, and this is several with `+` between them"),
                    format!("Write it over several lines between `\"\"\"`, beginning on the line after the first: `{name}(\"shop\", \"\"\"`, then the lines of the statement, then `\"\"\", values...)`. The indentation is not part of it."),
                );
            }
            return refuse(
                self,
                args[1].span(),
                format!("the SQL of `{name}` must be one text written out in the call, with no name, no `+`, and no `{{...}}`"),
                format!("Write the statement as one literal with `$1`, `$2` where a value goes, and pass the values after it: `{name}(\"shop\", \"select ... where id = $1\", id)`. A value is then sent beside the statement and never becomes a part of it. For another statement, write another call."),
            );
        };
        let statement = match sql::read(&text) {
            Ok(statement) => statement,
            Err((message, fix)) => return refuse(self, args[1].span(), message, fix),
        };
        if which == Builtin::DbExecute && statement.verb == Verb::Reads {
            return refuse(
                self,
                args[1].span(),
                "`db_execute` gives the number of rows a statement changed, and this one reads"
                    .to_string(),
                "Read rows with `db_query`, one row with `db_query_one`, or one that may not be there with `db_query_optional`.".to_string(),
            );
        }
        let values = args.len() - 2;
        if values != statement.parameters {
            let count = |n: usize, what: &str| match n {
                0 => format!("no {what}"),
                1 => format!("1 {what}"),
                n => format!("{n} {what}s"),
            };
            return refuse(
                self,
                span,
                format!(
                    "the SQL has {}, and {} follow{} it",
                    count(statement.parameters, "parameter"),
                    count(values, "value"),
                    if values > 1 { "" } else { "s" }
                ),
                "Pass one value for each of `$1`, `$2`, and so on, in that order, after the SQL. A parameter used twice is one value.".to_string(),
            );
        }
        Some(statement)
    }

    /// The value of parameter `$n`.
    fn sql_value(&mut self, function: &str, arg: &Expr, n: usize) {
        self.allow_borrow = true;
        let ty = self.check_expr(arg, None);
        self.allow_borrow = false;
        let ty = ty.referent().clone();
        if ty.contains_error() {
            return;
        }
        let text = expr_text(arg);
        if self.holds_secret(&ty) {
            self.emit(
                ErrorId::SecretShown,
                arg.span(),
                format!("`{function}` would send `{text}`, a secret, to a database"),
                Some(format!("What a program sends to a database is stored there and read by others. If it belongs there, write `reveal({text})` in place of `{text}` and declare `@allow(reveal)` at the top of this file, where a reviewer reads it.")),
                Some("a value without a secret".into()),
                Some(ty.to_string()),
            );
            return;
        }
        if plain(unwrapped(&ty)) {
            return;
        }
        let fix = match unwrapped(&ty) {
            Type::Money(_) => format!("Money is two columns, its amount and its currency: pass `amount({text}), currency({text})`, for a `numeric` and a `text` column."),
            Type::Array(_) | Type::Struct(..) | Type::Map(..) | Type::Tuple(_) | Type::Set(_) => format!("Pass its parts one by one. For many rows in one statement, pass `to_json({text})` and take it apart in the SQL: `insert into t select * from json_populate_recordset(null::t, $1::json)`, or `... where id in (select value::bigint from json_array_elements_text($1::json))`."),
            _ => format!("Pass a value of one of {PLAIN}, or an `Option` of one, whose `None` is `NULL`."),
        };
        self.emit(
            ErrorId::DatabaseType,
            arg.span(),
            format!("the value of `${n}` is a `{ty}`, which is no value of a column"),
            Some(fix),
            Some(PLAIN.replace('`', "")),
            Some(ty.to_string()),
        );
    }

    /// The type a query's result holds, `[T]`, `T`, or `Option[T]`, from the
    /// place it goes to, when `T` is a type a row is read into.
    fn rows_type(
        &mut self,
        which: Builtin,
        args: &[Expr],
        span: Span,
        expected: Option<&Type>,
    ) -> Option<Type> {
        let name = which.name();
        let (written, holds) = match which {
            Builtin::DbQuery => ("[Product]", "every row"),
            Builtin::DbQueryOne => ("Product", "the one row"),
            _ => ("Option[Product]", "one row or none"),
        };
        let shown = expr_text(&args[0]);
        let place = format!("Declare it on the place the result goes, with a struct that has a field for each column: `found: {written} := {name}({shown}, ...)?`, or `found: Result[{written}, string] := {name}({shown}, ...)`.");
        let target = match expected {
            Some(ty) if ty.contains_error() => return None,
            Some(Type::Enum(result, parts))
                if result == "Result"
                    && parts.len() == 2
                    && !mentions_free_param(&parts[0], &self.type_scope) =>
            {
                parts[0].clone()
            }
            Some(ty) if !mentions_free_param(ty, &self.type_scope) && !ty.contains_ref() => {
                self.emit(
                    ErrorId::GenericArgs,
                    span,
                    format!("`{name}` returns a `Result`, and this place takes a `{ty}`"),
                    Some(format!("The database may refuse the statement. Write `{name}(...)?` to pass the error on, or `match` on the `Result`.")),
                    Some(format!("Result[{ty}, string]")),
                    Some(ty.to_string()),
                );
                return None;
            }
            _ => {
                self.emit(
                    ErrorId::GenericArgs,
                    span,
                    format!("`{name}` does not say what type its rows have"),
                    Some(place),
                    None,
                    None,
                );
                return None;
            }
        };
        let row = match (&target, which) {
            (Type::Array(row), Builtin::DbQuery) => Some(row.as_ref()),
            (Type::Enum(option, args), Builtin::DbQueryOptional)
                if option == "Option" && args.len() == 1 =>
            {
                Some(&args[0])
            }
            (row, Builtin::DbQueryOne) => Some(row),
            _ => None,
        };
        let Some(row) = row else {
            let other = match &target {
                Type::Array(_) => "`db_query` returns every row as an array.",
                Type::Enum(name, _) if name == "Option" => {
                    "`db_query_optional` returns one row or none as an `Option`."
                }
                _ => "`db_query_one` returns the one row there is.",
            };
            self.emit(
                ErrorId::GenericArgs,
                span,
                format!("`{name}` returns {holds}, and this place takes a `{target}`"),
                Some(format!("{other} {place}")),
                None,
                Some(target.to_string()),
            );
            return None;
        };
        self.row_type(name, row, span).then(|| target.clone())
    }

    /// Whether a row can be read into `row`: a struct of plain values and
    /// money, or one plain value; each of them may be an `Option`, and a
    /// `secret`.
    fn row_type(&mut self, function: &str, row: &Type, span: Span) -> bool {
        let refuse = |cx: &mut Self, what: String, fix: String, part: &Type| {
            cx.emit(
                ErrorId::DatabaseType,
                span,
                what,
                Some(fix),
                Some("a struct of plain values, or one plain value".into()),
                Some(part.to_string()),
            );
            false
        };
        // `db_query_optional` of an `Option` could not tell its two `None`s
        // apart.
        let nested = function == "db_query_optional"
            && matches!(row, Type::Enum(name, _) if name == "Option");
        if plain(unwrapped(row)) && !nested {
            return true;
        }
        let Type::Struct(name, args) = row else {
            let fix = match row {
                Type::Money(_) => "Money is two columns, so it is read as a field of a struct: a field `net` takes the columns `net_amount` and `net_currency`.".to_string(),
                Type::Enum(..) if nested => "Read the column into a struct with an `Option` field: a row that is not there and a row whose column is NULL are then two things.".to_string(),
                _ => format!("Declare a struct with a field for each column, each {PLAIN}, or `money`, for `net_amount` and `net_currency`, or an `Option` of one of them."),
            };
            return refuse(
                self,
                format!("a row of a database cannot be read into a `{row}`"),
                fix,
                row,
            );
        };
        let Some(declared) = self.structs.get(name).cloned() else {
            return false;
        };
        let subst = self.args_subst(name, args);
        let fields: Vec<(String, Type)> = declared
            .iter()
            .map(|(field, ty)| (field.clone(), super::generics::substitute(ty, &subst)))
            .collect();
        if fields.is_empty() {
            return refuse(
                self,
                format!("`{row}` has no fields, so no column can be read into it"),
                "Declare a field for each column of the query.".to_string(),
                row,
            );
        }
        // The columns each field takes: no two fields may take the same.
        let mut columns: Vec<String> = Vec::new();
        for (field, ty) in &fields {
            if ty.contains_error() {
                return false;
            }
            let inner = unwrapped(ty);
            let takes = if plain(inner) {
                vec![field.clone()]
            } else if matches!(inner, Type::Money(_)) {
                vec![format!("{field}_amount"), format!("{field}_currency")]
            } else {
                let fix = match inner {
                    Type::Array(_) | Type::Struct(..) | Type::Map(..) | Type::Tuple(_) | Type::Set(_) => format!("A column holds one value. Read the parts with a query of their own; or have the database write them as JSON into a `string` field, `json_agg(...)::text as {field}`, and read that with `from_json`."),
                    Type::Enum(..) => format!("Read the column into a `string` field, `{field}: string`, and `match` on its text, so that a value the program does not know is dealt with."),
                    _ => format!("Give the field one of the types {PLAIN}, `money`, or an `Option` of one of them."),
                };
                return refuse(
                    self,
                    format!(
                        "a row of a database cannot be read into `{row}`: its field `{field}` is a `{ty}`"
                    ),
                    fix,
                    ty,
                );
            };
            for column in takes {
                if columns.contains(&column) {
                    return refuse(
                        self,
                        format!("two fields of `{row}` take the column `{column}`"),
                        "A field of the type `money` takes two columns, its name with `_amount` and with `_currency`. Rename one of the fields.".to_string(),
                        row,
                    );
                }
                columns.push(column);
            }
        }
        true
    }
}
