//! Rows into the type the program names. The rules are those of typed JSON
//! (`docs/json.md`): a column for every field and a field for every column,
//! nothing converted, defaulted, rounded, or ignored, `NULL` only into an
//! `Option`, and digits read as digits. What is wrong is one line that names
//! the column, what was found, and what was wanted.
//!
//! A [`Plan`] is made from the columns, before the statement runs, so a
//! query that does not fit its type changes nothing.

use super::shown;
use super::sql::quoted;
use super::wire::{cells, Column};
use crate::ast::{Builtin, Type};
use crate::date::Date;
use crate::decimal::Dec;
use crate::json::{Codec, Shape, Tree};
use crate::money::{find_currency, Money, MoneyError};

/// What a value of the program is for the database, and the other way round:
/// the types of PostgreSQL that hold exactly what one of SARFAR does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Int,
    Float,
    Decimal,
    Date,
    Str,
    Bool,
}

impl Kind {
    /// The object id of the type a parameter is sent as.
    pub fn id(self) -> u32 {
        match self {
            Kind::Int => 20,
            Kind::Float => 701,
            Kind::Decimal => 1700,
            Kind::Date => 1082,
            Kind::Str => 25,
            Kind::Bool => 16,
        }
    }

    /// What a value of the type `ty` is sent as, itself or in an `Option`.
    pub(crate) fn of(ty: &Type) -> Option<Kind> {
        let ty = match ty.referent() {
            Type::Enum(name, args) if name == "Option" => args.first()?,
            other => other,
        };
        Some(match ty {
            Type::Int => Kind::Int,
            Type::Float => Kind::Float,
            Type::Decimal => Kind::Decimal,
            Type::Date => Kind::Date,
            Type::String => Kind::Str,
            Type::Bool => Kind::Bool,
            _ => return None,
        })
    }

    /// What a column of the type `id` is read as.
    pub fn reading(id: u32) -> Option<Kind> {
        [
            Kind::Int,
            Kind::Float,
            Kind::Decimal,
            Kind::Date,
            Kind::Str,
            Kind::Bool,
        ]
        .into_iter()
        .find(|kind| kind.reads(id))
    }

    /// Whether a column of the type `id` is read as this.
    fn reads(self, id: u32) -> bool {
        match self {
            Kind::Int => matches!(id, 20 | 21 | 23),
            Kind::Str => matches!(id, 25 | 1042 | 1043),
            kind => id == kind.id(),
        }
    }

    /// The type of SARFAR.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Int => "int",
            Kind::Float => "float",
            Kind::Decimal => "decimal",
            Kind::Date => "date",
            Kind::Str => "string",
            Kind::Bool => "bool",
        }
    }

    /// The type a value of this is sent as.
    pub fn sent_as(self) -> &'static str {
        match self {
            Kind::Float => "double precision",
            kind => kind.cast(),
        }
    }

    /// The type to cast a column to.
    pub fn cast(self) -> &'static str {
        match self {
            Kind::Int => "bigint",
            Kind::Float => "float8",
            Kind::Decimal => "numeric",
            Kind::Date => "date",
            Kind::Str => "text",
            Kind::Bool => "boolean",
        }
    }
}

/// The name of a type by its object id.
pub(crate) fn type_name(id: u32) -> String {
    match known(id) {
        Some(name) => name.to_string(),
        None => format!("a type of its own (number {id})"),
    }
}

/// The types that have a name here: those a program is likely to meet.
pub(crate) fn known(id: u32) -> Option<&'static str> {
    Some(match id {
        16 => "boolean",
        17 => "bytea",
        20 => "bigint",
        21 => "smallint",
        23 => "integer",
        25 => "text",
        114 => "json",
        700 => "real",
        701 => "double precision",
        790 => "money",
        1000 => "boolean[]",
        1005 => "smallint[]",
        1007 => "integer[]",
        1009 => "text[]",
        1015 => "character varying[]",
        1016 => "bigint[]",
        1042 => "character",
        1043 => "character varying",
        1082 => "date",
        1083 => "time",
        1114 => "timestamp",
        1184 => "timestamp with time zone",
        1186 => "interval",
        1231 => "numeric[]",
        1700 => "numeric",
        2950 => "uuid",
        3802 => "jsonb",
        _ => return None,
    })
}

/// How one part of a row is read.
#[derive(Debug, Clone)]
struct Source {
    /// The part's place in the path of an error: ` ` and the column, or
    /// nothing for a row that is one value.
    name: String,
    optional: bool,
    secret: bool,
    from: Cells,
}

#[derive(Debug, Clone)]
enum Cells {
    Column(usize, Kind),
    /// An amount and its currency; the currency the type names, if any.
    Money {
        amount: usize,
        currency: usize,
        code: Option<&'static str>,
    },
}

/// How the rows of one statement are read.
#[derive(Debug, Clone)]
pub struct Plan {
    columns: usize,
    sources: Vec<Source>,
    /// A struct, or one value.
    fields: bool,
}

/// `shape` without its `Option` and `secret`, and whether it had them.
pub(crate) fn unwrapped(codec: &Codec, mut shape: usize) -> (&Shape, bool, bool) {
    let (mut optional, mut secret) = (false, false);
    loop {
        match &codec.shapes[shape] {
            Shape::Option(inner) if !optional && !secret => {
                optional = true;
                shape = *inner;
            }
            Shape::Secret(inner) if !secret => {
                secret = true;
                shape = *inner;
            }
            plain => return (plain, optional, secret),
        }
    }
}

fn kind_of(shape: &Shape) -> Option<Kind> {
    Some(match shape {
        Shape::Int => Kind::Int,
        Shape::Float => Kind::Float,
        Shape::Decimal => Kind::Decimal,
        Shape::Date => Kind::Date,
        Shape::Str => Kind::Str,
        Shape::Bool => Kind::Bool,
        _ => return None,
    })
}

/// Columns, as a message lists them.
fn listed(names: impl Iterator<Item = String>) -> String {
    let names: Vec<String> = names.take(9).map(|name| format!("`{name}`")).collect();
    match names.len() {
        9 => format!("{}, …", names[..8].join(", ")),
        _ => names.join(", "),
    }
}

/// One way in which the columns of a query are not what its type reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The whole of it, as the program's `Err` says it.
    pub message: String,
    pub what: Misfit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Misfit {
    /// The type is no row of a database, which the checker refuses.
    NoRow,
    /// One value is wanted, and there is another number of columns.
    NotOne,
    /// This column is of a type that is not read as `kind`.
    Type { column: usize, kind: Kind },
    /// Two columns have this name.
    Twice(String),
    /// There is no column of this name, which the field reads as `kind`.
    Missing {
        column: String,
        field: String,
        kind: Kind,
    },
    /// This column has no field.
    Extra(usize),
}

/// One column that a type reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    /// `None` for a type that is one value: its column has any name.
    pub column: Option<String>,
    /// The field, `None` for a type that is one value.
    pub field: Option<String>,
    pub kind: Kind,
    /// The value is an `Option`, so its column may hold `NULL`.
    pub optional: bool,
    /// The column is one of the two of an amount of money.
    pub money: bool,
    /// The value is a `secret`.
    pub secret: bool,
    /// The type the program reads it into, without the `Option`:
    /// `secret[string]`, `money[EUR]`.
    pub ty: String,
}

/// `ty`, or a secret of it.
pub(crate) fn hidden(ty: String, secret: bool) -> String {
    match secret {
        true => format!("secret[{ty}]"),
        false => ty,
    }
}

/// The columns the type `row` of `codec` reads, in the order of its fields.
pub fn wanted(codec: &Codec, row: usize) -> Vec<Wanted> {
    let Shape::Struct(record) = &codec.shapes[row] else {
        let (shape, optional, secret) = unwrapped(codec, row);
        let one = kind_of(shape).map(|kind| Wanted {
            column: None,
            field: None,
            kind,
            optional,
            money: false,
            secret,
            ty: hidden(kind.name().to_string(), secret),
        });
        return one.into_iter().collect();
    };
    let mut out = Vec::new();
    for field in &record.fields {
        let (shape, optional, secret) = unwrapped(codec, field.shape);
        let mut add = |column: String, kind: Kind, money| {
            let ty = match shape {
                Shape::Money(Some(code)) => format!("money[{code}]"),
                Shape::Money(None) => "money".to_string(),
                _ => kind.name().to_string(),
            };
            out.push(Wanted {
                column: Some(column),
                field: Some(field.name.clone()),
                kind,
                optional,
                money,
                secret,
                ty: hidden(ty, secret),
            })
        };
        if let Shape::Money(_) = shape {
            add(format!("{}_amount", field.name), Kind::Decimal, true);
            add(format!("{}_currency", field.name), Kind::Str, true);
        } else if let Some(kind) = kind_of(shape) {
            add(field.name.clone(), kind, false);
        }
    }
    out
}

/// The shape of one row in the codec of a query's result.
pub(crate) fn row_shape(codec: &Codec, which: Builtin) -> usize {
    match (&codec.shapes[codec.root], which) {
        (Shape::Array(row), Builtin::DbQuery) | (Shape::Option(row), Builtin::DbQueryOptional) => {
            *row
        }
        _ => codec.root,
    }
}

/// Why `db_execute` takes no statement that returns rows.
pub(crate) const RETURNS_ROWS: &str = "the statement returns rows, and `db_execute` gives only their number: leave out `returning`, or read them with `db_query`";

/// Why the query `name` takes no statement that returns none.
pub(crate) fn returns_none(name: &str) -> String {
    format!("the statement returns no rows for `{name}`: add `returning` and the columns, or run it with `db_execute`")
}

/// Find the column a kind is read from.
fn column(
    columns: &[Column],
    name: &str,
    kind: Kind,
    place: &str,
    wanted: &str,
    names: &Names,
) -> Result<Option<usize>, Problem> {
    let mut found = columns
        .iter()
        .enumerate()
        .filter(|(_, column)| column.name == name);
    let Some((at, column)) = found.next() else {
        return Ok(None);
    };
    if found.next().is_some() {
        return Err(Problem {
            message: format!(
                "the query gives two columns the name `{name}`: name each once, with `as`"
            ),
            what: Misfit::Twice(name.to_string()),
        });
    }
    fits(column, at, kind, place, wanted, names)?;
    Ok(Some(at))
}

/// The name of a type by its object id.
type Names<'a> = dyn Fn(u32) -> String + 'a;

fn fits(
    column: &Column,
    at: usize,
    kind: Kind,
    place: &str,
    wanted: &str,
    names: &Names,
) -> Result<(), Problem> {
    if kind.reads(column.type_id) {
        return Ok(());
    }
    let name = shown(&column.name, 63);
    let message = format!(
        "the column `{name}` is of the type {}, and {place} is {wanted}, read from {}: change the type, or write `{}::{}` in the query where the database can convert it",
        names(column.type_id),
        match kind {
            Kind::Int => "smallint, integer, or bigint",
            Kind::Str => "text, character varying, or character",
            kind => match kind {
                Kind::Float => "double precision",
                Kind::Decimal => "numeric",
                Kind::Date => "date",
                _ => "boolean",
            },
        },
        quoted(&name),
        kind.cast(),
    );
    Err(Problem {
        message,
        what: Misfit::Type { column: at, kind },
    })
}

impl Plan {
    /// How rows of `columns` become the type `row` of `codec`.
    pub fn new(columns: &[Column], codec: &Codec, row: usize) -> Result<Plan, String> {
        Plan::find(columns, codec, row, &type_name, 1).map_err(|problems| {
            let first = problems.into_iter().next();
            first.map_or_else(String::new, |problem| problem.message)
        })
    }

    /// [`Plan::new`] with every problem there is, up to `most`, and types
    /// named by `names`.
    pub fn find(
        columns: &[Column],
        codec: &Codec,
        row: usize,
        names: &Names,
        most: usize,
    ) -> Result<Plan, Vec<Problem>> {
        let no_row = |message: String| Problem {
            message,
            what: Misfit::NoRow,
        };
        let Shape::Struct(record) = &codec.shapes[row] else {
            let (shape, optional, secret) = unwrapped(codec, row);
            let kind = kind_of(shape).ok_or_else(|| {
                vec![no_row(
                    "a row is read into a struct or one plain value".into(),
                )]
            })?;
            let [column] = columns else {
                return Err(vec![Problem {
                    message: format!(
                        "the query gives {} columns, and the type is one {}: select one column, or declare a struct with a field for each",
                        columns.len(),
                        kind.name()
                    ),
                    what: Misfit::NotOne,
                }]);
            };
            let wants = format!("`{}`", kind.name());
            fits(column, 0, kind, "the type", &wants, names).map_err(|why| vec![why])?;
            return Ok(Plan {
                columns: 1,
                sources: vec![Source {
                    name: String::new(),
                    optional,
                    secret,
                    from: Cells::Column(0, kind),
                }],
                fields: false,
            });
        };
        let mut sources = Vec::with_capacity(record.fields.len());
        let mut wanted = Vec::new();
        let mut problems = Vec::new();
        for field in &record.fields {
            let (shape, optional, secret) = unwrapped(codec, field.shape);
            let place = format!("the field `{}` of `{}`", field.name, record.display);
            let mut find = |name: String, kind: Kind, wants: &str| {
                let at = column(columns, &name, kind, &place, wants, names).and_then(|at| {
                    at.ok_or_else(|| {
                        let have = if columns.is_empty() {
                            "no column".to_string()
                        } else {
                            listed(columns.iter().map(|c| shown(&c.name, 63)))
                        };
                        Problem {
                            message: format!(
                                "the query has no column `{name}` for {place}: it gives {have}. A column is named as its field is, with `as` where the table calls it something else"
                            ),
                            what: Misfit::Missing {
                                column: name.clone(),
                                field: field.name.clone(),
                                kind,
                            },
                        }
                    })
                });
                wanted.push(name);
                at.map_err(|why| problems.push(why)).ok()
            };
            let from = if let Shape::Money(code) = shape {
                let amount = find(
                    format!("{}_amount", field.name),
                    Kind::Decimal,
                    "`money`, whose amount",
                );
                let currency = find(
                    format!("{}_currency", field.name),
                    Kind::Str,
                    "`money`, whose currency",
                );
                amount.zip(currency).map(|(amount, currency)| Cells::Money {
                    amount,
                    currency,
                    code: *code,
                })
            } else if let Some(kind) = kind_of(shape) {
                let wants = format!("`{}`", kind.name());
                find(field.name.clone(), kind, &wants).map(|at| Cells::Column(at, kind))
            } else {
                problems.push(no_row(format!("{place} is of a type no column holds")));
                None
            };
            if problems.len() >= most {
                break;
            }
            if let Some(from) = from {
                sources.push(Source {
                    name: field.name.clone(),
                    optional,
                    secret,
                    from,
                });
            }
        }
        for (at, extra) in columns.iter().enumerate() {
            if problems.len() >= most {
                break;
            }
            if wanted.contains(&extra.name) {
                continue;
            }
            problems.push(Problem {
                message: format!(
                    "the query gives a column `{}`, and `{}` has no such field: it takes {}. Leave the column out of the query, or declare the field",
                    shown(&extra.name, 63),
                    record.display,
                    listed(wanted.iter().cloned())
                ),
                what: Misfit::Extra(at),
            });
        }
        if !problems.is_empty() {
            problems.truncate(most);
            return Err(problems);
        }
        Ok(Plan {
            columns: columns.len(),
            sources,
            fields: true,
        })
    }

    /// Read one row. `at` is its place in an error, `$` or `$[3]`.
    pub fn row(&self, row: &[u8], at: &str) -> Result<Tree, String> {
        let cells = cells(row, self.columns)
            .ok_or_else(|| format!("{at}: the server sent a row that is not one"))?;
        let mut values = Vec::with_capacity(self.sources.len());
        for source in &self.sources {
            let value = source.read(&cells).map_err(|why| {
                let dot = if source.name.is_empty() { "" } else { "." };
                format!("{at}{dot}{}: {why}", source.name)
            })?;
            values.push(value);
        }
        Ok(if self.fields {
            Tree::Struct(values)
        } else {
            values.pop().unwrap_or(Tree::None)
        })
    }
}

impl Source {
    fn read(&self, cells: &[Option<&[u8]>]) -> Result<Tree, String> {
        let value = match &self.from {
            Cells::Column(at, kind) => match cells[*at] {
                None => None,
                Some(cell) => Some(self.value(cell, *kind)?),
            },
            Cells::Money {
                amount,
                currency,
                code,
            } => match (cells[*amount], cells[*currency]) {
                (None, None) => None,
                (Some(amount), Some(currency)) => Some(self.money(amount, currency, *code)?),
                (None, _) => return Err("the currency is there, and the amount is NULL".into()),
                _ => return Err("the amount is there, and the currency is NULL".into()),
            },
        };
        let Some(value) = value else {
            return if self.optional {
                Ok(Tree::None)
            } else {
                Err("NULL, where only an `Option` may be missing: declare the type as an `Option`, or leave such rows out of the query".into())
            };
        };
        let value = if self.secret {
            Tree::Secret(Box::new(value))
        } else {
            value
        };
        Ok(if self.optional {
            Tree::Some(Box::new(value))
        } else {
            value
        })
    }

    /// `text` as a message shows it.
    fn found(&self, text: &str) -> String {
        if self.secret {
            "<secret>".to_string()
        } else {
            format!("`{}`", shown(text, 24))
        }
    }

    fn value(&self, cell: &[u8], kind: Kind) -> Result<Tree, String> {
        let text = std::str::from_utf8(cell).map_err(|_| "text that is not UTF-8".to_string())?;
        let not = |what: &str| format!("{} is not {what}", self.found(text));
        Ok(match kind {
            Kind::Str => Tree::Str(text.to_string()),
            Kind::Int => Tree::Int(text.parse().map_err(|_| not("an `int` of 64 bits"))?),
            Kind::Bool => match text {
                "t" => Tree::Bool(true),
                "f" => Tree::Bool(false),
                _ => return Err(not("a `bool`")),
            },
            Kind::Date => Tree::Date(
                Date::parse(text).map_err(|_| not("a day from 0001-01-01 to 9999-12-31"))?,
            ),
            Kind::Decimal => Tree::Decimal(self.decimal(text)?),
            Kind::Float => {
                let digits = text
                    .bytes()
                    .all(|b| b.is_ascii_digit() || b"+-.e".contains(&b));
                match text.parse::<f64>() {
                    Ok(x) if digits && x.is_finite() => Tree::Float(x),
                    _ => return Err(not("a number a `float` holds")),
                }
            }
        })
    }

    /// The digits as they are, with the places the database keeps.
    fn decimal(&self, text: &str) -> Result<Dec, String> {
        Dec::parse(text).map_err(|why| {
            format!(
                "{} {why}: nothing is rounded here, so round it in the query, `round(..., 2)`",
                self.found(text)
            )
        })
    }

    fn money(
        &self,
        amount: &[u8],
        currency: &[u8],
        code: Option<&'static str>,
    ) -> Result<Tree, String> {
        let text = |cell| std::str::from_utf8(cell).map_err(|_| "text that is not UTF-8");
        let (amount, currency) = (text(amount)?, text(currency)?);
        let known = find_currency(currency).ok_or_else(|| {
            format!(
                "unknown currency {}: expected an ISO 4217 code, such as `EUR`",
                self.found(currency)
            )
        })?;
        if let Some(code) = code.filter(|code| *code != known.code) {
            return Err(format!(
                "an amount in {code} is wanted, and this one is in {}: nothing is converted",
                self.found(known.code)
            ));
        }
        Money::new(self.decimal(amount)?, known.code)
            .map(Tree::Money)
            .map_err(|why| match why {
                // Of a secret the type says the currency, or nobody does.
                MoneyError::TooManyPlaces { .. } if self.secret && code.is_none() => {
                    "the amount <secret> is finer than the minor unit of its currency: nothing is rounded".to_string()
                }
                MoneyError::TooManyPlaces { places, .. } => format!(
                    "the amount {} is finer than the minor unit of {}, which has {places} decimal places: nothing is rounded",
                    self.found(amount),
                    known.code
                ),
                _ => format!("the amount {} is too large for money", self.found(amount)),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::{Field, Record};

    fn columns(list: &[(&str, u32)]) -> Vec<Column> {
        list.iter()
            .map(|(name, type_id)| Column {
                name: name.to_string(),
                type_id: *type_id,
            })
            .collect()
    }

    fn row(cells: &[Option<&str>]) -> Vec<u8> {
        let mut out = (cells.len() as u16).to_be_bytes().to_vec();
        for cell in cells {
            match cell {
                None => out.extend((-1i32).to_be_bytes()),
                Some(text) => {
                    out.extend((text.len() as i32).to_be_bytes());
                    out.extend(text.as_bytes());
                }
            }
        }
        out
    }

    /// The codec of a struct `Row` of these fields.
    fn of(fields: &[(&str, Vec<Shape>)]) -> Codec {
        let mut shapes = Vec::new();
        let fields = fields
            .iter()
            .map(|(name, chain)| {
                // Each shape of a chain is inside the one before.
                for (i, shape) in chain.iter().enumerate() {
                    let inner = shapes.len() + 1;
                    shapes.push(match shape {
                        Shape::Option(_) if i + 1 < chain.len() => Shape::Option(inner),
                        Shape::Secret(_) if i + 1 < chain.len() => Shape::Secret(inner),
                        other => other.clone(),
                    });
                }
                Field {
                    name: name.to_string(),
                    shape: shapes.len() - chain.len(),
                    default: None,
                }
            })
            .collect();
        shapes.push(Shape::Struct(Record::new(
            "Row".into(),
            "Row".into(),
            fields,
        )));
        Codec {
            root: shapes.len() - 1,
            shapes,
            target: "Row".into(),
            defaults: 0,
            numbers: true,
        }
    }

    fn one(shape: Vec<Shape>, id: u32, cell: Option<&str>) -> Result<Tree, String> {
        let codec = of(&[("x", shape)]);
        let plan = Plan::new(&columns(&[("x", id)]), &codec, codec.root)?;
        match plan.row(&row(&[cell]), "$")? {
            Tree::Struct(mut fields) => Ok(fields.remove(0)),
            _ => unreachable!(),
        }
    }

    #[test]
    fn each_type_reads_its_own_columns_exactly() {
        let dec = |s: &str| Tree::Decimal(Dec::parse(s).unwrap());
        for (shape, id, cell, want) in [
            (Shape::Int, 20, "9223372036854775807", Tree::Int(i64::MAX)),
            (Shape::Int, 21, "-1", Tree::Int(-1)),
            (Shape::Int, 23, "7", Tree::Int(7)),
            (Shape::Bool, 16, "t", Tree::Bool(true)),
            (Shape::Str, 1043, "a", Tree::Str("a".into())),
            (Shape::Str, 1042, "a  ", Tree::Str("a  ".into())),
            (Shape::Decimal, 1700, "0.10", dec("0.10")),
            (Shape::Float, 701, "1e+300", Tree::Float(1e300)),
            (
                Shape::Date,
                1082,
                "2026-02-28",
                Tree::Date(Date::parse("2026-02-28").unwrap()),
            ),
        ] {
            assert_eq!(one(vec![shape], id, Some(cell)), Ok(want), "{cell}");
        }
        assert_eq!(
            one(vec![Shape::Option(0), Shape::Int], 20, None),
            Ok(Tree::None)
        );
        assert_eq!(
            one(vec![Shape::Option(0), Shape::Int], 20, Some("3")),
            Ok(Tree::Some(Box::new(Tree::Int(3))))
        );
    }

    #[test]
    fn whatever_does_not_fit_says_the_column_the_type_found_and_the_type_wanted() {
        for (shape, id, cell, says) in [
            (Shape::Int, 25, "7", "`x` is of the type text"),
            (Shape::Int, 1700, "7", "x::bigint"),
            (Shape::Str, 2950, "7", "uuid"),
            (Shape::Str, 99_999, "7", "number 99999"),
            (Shape::Decimal, 701, "7", "double precision"),
            (Shape::Float, 700, "7", "real"),
            (Shape::Date, 1114, "7", "timestamp"),
            (Shape::Int, 20, "", "$.x: `` is not"),
            (Shape::Int, 20, "9223372036854775808", "64 bits"),
            (Shape::Bool, 16, "true", "not a `bool`"),
            (Shape::Decimal, 1700, "NaN", "`NaN`"),
            (Shape::Decimal, 1700, "0.1234567890123456789", "18 places"),
            (
                Shape::Decimal,
                1700,
                "999999999999999999999999999999999999999999",
                "too large",
            ),
            (Shape::Float, 701, "Infinity", "`float`"),
            (Shape::Float, 701, "NaN", "`float`"),
            (Shape::Date, 1082, "infinity", "a day from"),
            (Shape::Date, 1082, "0044-03-15 BC", "a day from"),
            (Shape::Date, 1082, "12/25/2026", "a day from"),
        ] {
            let why = one(vec![shape], id, Some(cell)).expect_err(cell);
            assert!(why.contains(says), "{cell}: {why}");
        }
        assert!(one(vec![Shape::Int], 20, None)
            .unwrap_err()
            .contains("NULL"));
    }

    #[test]
    fn a_secret_is_wrapped_and_never_quoted() {
        let secret = || vec![Shape::Secret(0), Shape::Int];
        assert_eq!(
            one(secret(), 20, Some("4711")),
            Ok(Tree::Secret(Box::new(Tree::Int(4711))))
        );
        let why = one(secret(), 20, Some("DE89")).unwrap_err();
        assert!(why.contains("<secret>") && !why.contains("DE89"), "{why}");
        // Nor is the currency of an amount, where the type does not say it.
        let codec = of(&[("net", vec![Shape::Secret(0), Shape::Money(None)])]);
        let columns = columns(&[("net_amount", 1700), ("net_currency", 25)]);
        let plan = Plan::new(&columns, &codec, codec.root).unwrap();
        for amount in ["0.12345", "99999999999999999999999999999999999999"] {
            let why = plan
                .row(&row(&[Some(amount), Some("KWD")]), "$")
                .unwrap_err();
            assert!(
                why.contains("<secret>") && !why.contains("KWD") && !why.contains('3'),
                "{why}"
            );
        }
    }

    #[test]
    fn columns_and_fields_match_one_to_one() {
        let codec = of(&[("a", vec![Shape::Int]), ("b", vec![Shape::Int])]);
        let plan = |list: &[(&str, u32)]| Plan::new(&columns(list), &codec, codec.root);
        // In any order.
        let read = plan(&[("b", 20), ("a", 20)]).unwrap();
        assert_eq!(
            read.row(&row(&[Some("2"), Some("1")]), "$"),
            Ok(Tree::Struct(vec![Tree::Int(1), Tree::Int(2)]))
        );
        for (list, says) in [
            (&[("a", 20)][..], "no column `b`"),
            (&[], "no column"),
            (&[("a", 20), ("b", 20), ("c", 20)], "a column `c`"),
            (
                &[("a", 20), ("b", 20), ("b", 20)],
                "two columns the name `b`",
            ),
            (&[("A", 20), ("b", 20)], "no column `a`"),
        ] {
            let why = plan(list).unwrap_err();
            assert!(why.contains(says), "{why}");
        }
    }

    #[test]
    fn money_is_an_amount_and_its_currency() {
        let read = |code, cells: &[Option<&str>], ids: (u32, u32)| {
            let codec = of(&[("net", vec![Shape::Option(0), Shape::Money(code)])]);
            let columns = columns(&[("net_amount", ids.0), ("net_currency", ids.1)]);
            let tree = Plan::new(&columns, &codec, codec.root)?.row(&row(cells), "$")?;
            Ok::<_, String>(tree)
        };
        let ok = |tree: Option<Money>| {
            Ok(Tree::Struct(vec![match tree {
                Some(money) => Tree::Some(Box::new(Tree::Money(money))),
                None => Tree::None,
            }]))
        };
        let ids = (1700, 1042);
        let euros = Money::new(Dec::parse("19.99").unwrap(), "EUR").unwrap();
        assert_eq!(
            read(Some("EUR"), &[Some("19.9900"), Some("EUR")], ids),
            ok(Some(euros))
        );
        assert_eq!(read(None, &[None, None], ids), ok(None));
        for (code, cells, ids, says) in [
            (
                Some("EUR"),
                [Some("1"), Some("USD")],
                ids,
                "nothing is converted",
            ),
            (None, [Some("1"), Some("eur")], ids, "unknown currency"),
            (None, [Some("0.005"), Some("EUR")], ids, "finer"),
            (None, [Some("1"), None], ids, "the currency is NULL"),
            (None, [None, Some("EUR")], ids, "the amount is NULL"),
            (
                None,
                [Some("1"), Some("EUR")],
                (701, 25),
                "`net_amount` is of the type double",
            ),
        ] {
            let why = read(code, &cells, ids).unwrap_err();
            assert!(why.contains(says), "{why}");
        }
    }

    #[test]
    fn a_row_that_is_not_one_is_refused_whatever_it_holds() {
        let codec = of(&[("a", vec![Shape::Str]), ("b", vec![Shape::Str])]);
        let plan = Plan::new(&columns(&[("a", 25), ("b", 25)]), &codec, codec.root).unwrap();
        let good = row(&[Some("one"), Some("two")]);
        assert!(plan.row(&good, "$").is_ok());
        for cut in 0..good.len() {
            assert!(plan.row(&good[..cut], "$").is_err(), "{cut}");
        }
        assert!(plan.row(&[&good[..], b"x"].concat(), "$").is_err());
        let mut seed = 1u64;
        for _ in 0..50_000 {
            let mut bad = good.clone();
            for _ in 0..2 {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let at = (seed >> 33) as usize % bad.len();
                bad[at] = (seed >> 24) as u8;
            }
            let _ = plan.row(&bad, "$");
        }
    }
}
