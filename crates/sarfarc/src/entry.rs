//! Calling a function (v0.78): `sarfar call` and the `sarfar_call`
//! tool call one `@entry` function of a file with its arguments as a JSON
//! object, and give back its result as JSON (`docs/calling.md`).
//!
//! The arguments are data from start to end. They never become source
//! text: the code the compiler writes for a call (`driver`) names the
//! function, its parameters, and their types, all taken from the
//! program's own declarations, and reads the host's text while it runs,
//! through a built-in no program can name ([`Builtin::EntryInput`]). It
//! decodes the whole object with `from_json` into a struct whose fields
//! are the parameters, so every rule of `json.md` applies to every
//! argument, and an unknown, missing, or repeated argument is refused as
//! an unknown, missing, or repeated field would be. Only then is the
//! function called, so its `requires` clauses see decoded values, and its
//! result is written with `to_json`. The code lives at lines no file has
//! ([`DRIVER_LINE`]), as the prelude does, so a diagnostic about it is
//! never confused with one about the program.

use serde::{Serialize, Serializer};

use crate::ast::*;
use crate::builtins::{ENTRY_INPUT, ENTRY_OUTPUT};
use crate::diagnostics::{Diagnostic, ErrorId};
use crate::json::{Codec, Shape, SAFE_INT};
use crate::span::{Pos, Span};

/// The first line of the code the compiler writes for a call: past the
/// prelude's lines, so the passes treat it as the prelude's, code no file
/// holds, whose built-in calls are always the built-ins.
pub const DRIVER_LINE: u32 = 2_000_000_000;

/// Whether a line is one of the code written for a call.
pub fn in_driver(line: u32) -> bool {
    line >= DRIVER_LINE
}

/// An `@entry` function whose mark checked: what a call decodes and
/// encodes, found by the type checker.
#[derive(Debug, Clone, PartialEq)]
pub struct EntrySig {
    pub name: String,
    pub name_span: Span,
    /// Where `@entry` is written.
    pub mark: Span,
    pub params: Vec<EntryParam>,
    /// The result's type as written and what writes it; `None` for a
    /// function that returns nothing, whose call gives `null`.
    pub result: Option<(String, Codec)>,
    /// The result is a `Result[T, E]`.
    pub returns_result: bool,
    /// Its `requires` and `ensures` clauses, as the formatter writes them.
    pub contracts: Vec<String>,
    /// Its head as SARFAR writes it: `vat(net: money[EUR], rate: decimal) -> money[EUR]`.
    pub signature: String,
}

/// One parameter of an entry.
#[derive(Debug, Clone, PartialEq)]
pub struct EntryParam {
    pub name: String,
    /// The type a host's value is decoded into: `Invoice` for `&Invoice`.
    pub ty: String,
    /// Declared `&T`: decoded as a `T` and lent to the call.
    pub lent: bool,
    /// An `Option[...]`, which a host may leave out.
    pub optional: bool,
    pub codec: Codec,
}

/// The struct the compiler declares for the arguments of `function`. `<`
/// cannot start a name in source, so no program can name it.
pub fn arguments_struct(function: &str) -> String {
    format!("<arguments of {function}>")
}

/// The code written for a call: the items to add to the program, and
/// where in them the decode and the call are.
pub(crate) struct Driver {
    pub(crate) items: Vec<Item>,
    /// The `?` after the decode: an `Err` there is an argument refused.
    pub(crate) decode: Span,
    /// The call of the function: a `requires` broken there is the
    /// caller's.
    pub(crate) call: Span,
    /// The host speaks JSON numbers (`--numbers`).
    pub(crate) numbers: bool,
}

/// Fresh spans on the driver's line, one for each node.
struct Spans(u32);

impl Spans {
    fn next(&mut self) -> Span {
        self.0 += 2;
        Span::new(
            Pos::new(DRIVER_LINE, self.0),
            Pos::new(DRIVER_LINE, self.0 + 1),
        )
    }
}

/// The code for a call of `func`, which the parser read from the file
/// named: a struct of its parameters and a `test` block that decodes
/// them, calls `func`, and hands its result over as JSON
/// (`to_json_numbers` with `numbers`). The parameters' types are the
/// declared ones, as loading resolved them, so an import alias or a list
/// means here what it means in the file.
pub(crate) fn driver(func: &Function, numbers: bool) -> Driver {
    let mut spans = Spans(0);
    let args_name = arguments_struct(&func.name);
    // Local names the function cannot have.
    let local = |what: &str| {
        let mut name = format!("entry_{what}");
        while name == func.name || func.params.iter().any(|p| p.name == name) {
            name.push('_');
        }
        name
    };
    let fields: Vec<FieldDecl> = func
        .params
        .iter()
        .map(|param| FieldDecl {
            name: param.name.clone(),
            name_span: spans.next(),
            ty: param.ty.referent().clone(),
            default: None,
            span: spans.next(),
        })
        .collect();
    let decl = StructDecl {
        name: args_name.clone(),
        name_span: spans.next(),
        type_params: Vec::new(),
        fields,
        invariants: Vec::new(),
        span: spans.next(),
        public: false,
    };
    let name = |name: &str, spans: &mut Spans| Expr::Name {
        name: name.to_string(),
        span: spans.next(),
    };
    let call = |callee: Expr, args: Vec<Expr>, spans: &mut Spans| Expr::Call {
        callee: Box::new(callee),
        args,
        span: spans.next(),
    };
    let args_local = local("arguments");
    let mut stmts = Vec::new();
    // `arguments: <arguments of f> := from_json(<entry input>())?`
    let input = call(name(ENTRY_INPUT, &mut spans), Vec::new(), &mut spans);
    let decoded = call(name("from_json", &mut spans), vec![input], &mut spans);
    let decode = spans.next();
    stmts.push(Stmt::Let {
        mutable: false,
        name: args_local.clone(),
        name_span: spans.next(),
        ty: Some(Type::Named(args_name.clone(), Vec::new())),
        init: Expr::Try {
            expr: Box::new(decoded),
            span: decode,
        },
        span: spans.next(),
    });
    // `<arguments of f>(a: a_, b: b_) := arguments`
    let locals: Vec<String> = func
        .params
        .iter()
        .enumerate()
        .map(|(i, _)| local(&format!("a{i}")))
        .collect();
    if !func.params.is_empty() {
        let fields = func
            .params
            .iter()
            .zip(&locals)
            .map(|(param, local)| PatBinding {
                field: param.name.clone(),
                field_span: spans.next(),
                pattern: Pattern::Name {
                    name: local.clone(),
                    span: spans.next(),
                },
            })
            .collect();
        stmts.push(Stmt::LetTuple {
            mutable: false,
            pattern: Pattern::Fields {
                name: args_name.clone(),
                span: spans.next(),
                fields,
            },
            init: name(&args_local, &mut spans),
            span: spans.next(),
        });
    }
    // `f(a_, &b_)`: a `&T` parameter is lent the decoded value.
    let args = func
        .params
        .iter()
        .zip(&locals)
        .map(|(param, local)| {
            let value = name(local, &mut spans);
            if param.ty.is_ref() {
                Expr::Borrow {
                    mutable: false,
                    expr: Box::new(value),
                    span: spans.next(),
                }
            } else {
                value
            }
        })
        .collect();
    let called = call(name(&func.name, &mut spans), args, &mut spans);
    let call_span = called.span();
    let output = |value: Expr, spans: &mut Spans| Stmt::Expr {
        expr: call(name(ENTRY_OUTPUT, spans), vec![value], spans),
        span: spans.next(),
    };
    if func.ret.is_nothing() {
        stmts.push(Stmt::Expr {
            expr: called,
            span: spans.next(),
        });
        let null = Expr::Str {
            parts: vec![StrPart::Text("null".into())],
            span: spans.next(),
        };
        stmts.push(output(null, &mut spans));
    } else {
        let writer = if numbers {
            "to_json_numbers"
        } else {
            "to_json"
        };
        let written = call(name(writer, &mut spans), vec![called], &mut spans);
        stmts.push(output(written, &mut spans));
    }
    let body_span = spans.next();
    let test = TestDecl {
        name: format!("<call of {}>", func.name),
        name_span: spans.next(),
        body: Block {
            stmts,
            span: body_span,
        },
        span: spans.next(),
    };
    Driver {
        items: vec![Item::Struct(decl), Item::Test(test)],
        decode,
        call: call_span,
        numbers,
    }
}

/// How a call ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CallStatus {
    /// The function returned; for a `Result`, an `Ok`. Exit code 0.
    Returned,
    /// The function returned the `Err` of its `Result`: an answer of the
    /// rule, not a fault. Exit code 4.
    ReturnedErr,
    /// The call was refused for what the caller passed: a function that
    /// is not an entry (`SFR-E0121`), or arguments (`SFR-E0122`). Exit 5.
    Refused,
    /// The call stopped at a step that a person has to approve, and nobody
    /// did (`SFR-E0128`, v0.87). What came before the step was done. The same
    /// call goes on once it is approved. Exit code 7.
    NeedsApproval,
    /// The same, and a person said no (`SFR-E0129`). Exit code 8.
    Denied,
    /// The program stopped while the call ran: a broken `ensures`, a
    /// run-time error, a step limit. The program's fault. Exit code 1.
    Failed,
    /// The program does not check; nothing ran. Exit code 1.
    DoesNotCheck,
    /// It checked, and a capability it declares was not granted
    /// (`SFR-E0076`); nothing ran. Exit code 1.
    DoesNotStart,
    /// The file, or the arguments' file or standard input, could not be
    /// read (`SFR-E0024`, v0.78); nothing ran. Exit code 3.
    CannotBeRead,
    /// The worker process that did the call was stopped by a hard limit
    /// or ended abnormally (`SFR-E0112`, `SFR-E0113`, v0.80): whatever it
    /// had computed went with it, and no result is reported. Exit code 6.
    Stopped,
}

/// The result of a call (v0.78). Human output and JSON are two
/// views of it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CallReport {
    /// `true` when the function returned, an `Err` of its `Result`
    /// included: `diagnostics` is empty.
    pub ok: bool,
    pub status: CallStatus,
    pub function: String,
    /// The result as `to_json` (or `to_json_numbers`) wrote it, exactly:
    /// one line of JSON, `null` for a function that returns nothing.
    /// `None` when the call did not return. The CLI's `--output json` and
    /// `sarfar_call` show it as the JSON value it is, not as a string.
    pub result: Option<String>,
    /// What the program wrote with `echo` and `print` during the call.
    pub stdout: String,
    pub diagnostics: Vec<Diagnostic>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<crate::Capability>,
    /// The records of the call's audit log, when it was asked for in the
    /// report (`"audit": true` of `sarfar_call`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub audit: Vec<crate::chain::ChainedRecord>,
    /// The hash of the last record of the call's audit log, its seal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audit_seal: Option<String>,
    /// What a person is asked, or said no to (v0.87): with the statuses
    /// `needs_approval` and `denied`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval: Option<crate::approvals::Pending>,
}

impl CallReport {
    /// A call that could not start because a file or the input could not
    /// be read (v0.78): the same report, with its `SFR-E0024`.
    pub fn cannot_be_read(function: &str, diagnostics: Vec<Diagnostic>) -> CallReport {
        CallReport {
            ok: false,
            status: CallStatus::CannotBeRead,
            function: shown_name(function),
            result: None,
            stdout: String::new(),
            diagnostics,
            capabilities: Vec::new(),
            audit: Vec::new(),
            audit_seal: None,
            approval: None,
        }
    }

    /// A call whose worker process was stopped by a hard limit or ended
    /// abnormally (v0.80): no result, and the one diagnostic of the
    /// process that started the worker.
    pub fn worker_ended(function: &str, diagnostics: Vec<Diagnostic>) -> CallReport {
        CallReport {
            status: CallStatus::Stopped,
            ..CallReport::cannot_be_read(function, diagnostics)
        }
    }

    /// The process exit code of `sarfar call`.
    pub fn exit_code(&self) -> i32 {
        match self.status {
            CallStatus::Returned => 0,
            CallStatus::Stopped => 6,
            CallStatus::ReturnedErr => 4,
            CallStatus::Refused => 5,
            CallStatus::NeedsApproval => 7,
            CallStatus::Denied => 8,
            CallStatus::CannotBeRead => 3,
            _ if self.diagnostics.iter().any(|d| d.id == ErrorId::Io.code()) => 3,
            _ => 1,
        }
    }
}

/// The entries of a file (v0.78), for `sarfar call --list` and
/// the `sarfar_entries` tool.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EntriesReport {
    pub ok: bool,
    pub entries: Vec<EntryInfo>,
    pub diagnostics: Vec<Diagnostic>,
}

/// One entry, as a host sees it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EntryInfo {
    pub name: String,
    pub signature: String,
    pub file: String,
    pub span: Span,
    pub parameters: Vec<ParamInfo>,
    /// `null` for a function that returns nothing.
    pub result: Option<TypeInfo>,
    /// The result is a `Result[T, E]`: the call gives `{"Ok": {"value":
    /// ...}}` or `{"Err": {"error": ...}}`.
    pub returns_result: bool,
    pub contracts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParamInfo {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    /// `false` only for an `Option[...]`, which may be left out.
    pub required: bool,
    /// The value is decoded, then lent to the call (`&T`).
    pub lent: bool,
    pub schema: Json,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TypeInfo {
    #[serde(rename = "type")]
    pub ty: String,
    pub schema: Json,
}

impl EntryInfo {
    /// `numbers`: the schemas are those of a host that speaks JSON numbers
    /// (`--numbers`).
    pub(crate) fn of(sig: &EntrySig, file: &str, numbers: bool) -> EntryInfo {
        let (taken, written) = if numbers {
            (NumberForm::TakenTrusted, NumberForm::WrittenAsNumber)
        } else {
            (NumberForm::Taken, NumberForm::Written)
        };
        EntryInfo {
            name: sig.name.clone(),
            signature: sig.signature.clone(),
            file: file.to_string(),
            span: sig.name_span,
            parameters: sig
                .params
                .iter()
                .map(|p| ParamInfo {
                    name: p.name.clone(),
                    ty: p.ty.clone(),
                    required: !p.optional,
                    lent: p.lent,
                    schema: schema(&p.codec, taken),
                })
                .collect(),
            result: sig.result.as_ref().map(|(ty, codec)| TypeInfo {
                ty: ty.clone(),
                schema: schema(codec, written),
            }),
            returns_result: sig.returns_result,
            contracts: sig.contracts.clone(),
        }
    }
}

/// A JSON value with its keys in the order they are written, for a
/// schema.
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(u64),
    /// A bound of an `int`.
    Int(i64),
    /// A bound of a `float`.
    Float(f64),
    Str(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Serialize for Json {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        use serde::ser::{SerializeMap, SerializeSeq};
        match self {
            Json::Null => out.serialize_unit(),
            Json::Bool(b) => out.serialize_bool(*b),
            // Only counts are written as numbers in a schema.
            Json::Number(n) => out.serialize_u64(*n),
            Json::Int(n) => out.serialize_i64(*n),
            Json::Float(x) => out.serialize_f64(*x),
            Json::Str(text) => out.serialize_str(text),
            Json::Array(items) => {
                let mut seq = out.serialize_seq(Some(items.len()))?;
                for item in items {
                    seq.serialize_element(item)?;
                }
                seq.end()
            }
            Json::Object(members) => {
                let mut map = out.serialize_map(Some(members.len()))?;
                for (key, value) in members {
                    map.serialize_entry(key, value)?;
                }
                map.end()
            }
        }
    }
}

impl Json {
    fn obj(members: Vec<(&str, Json)>) -> Json {
        Json::Object(
            members
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        )
    }

    fn str(text: &str) -> Json {
        Json::Str(text.to_string())
    }
}

/// Which numbers a schema describes: where they go, and whether the host
/// speaks JSON numbers (`--numbers`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberForm {
    /// The arguments: a decimal is a string, an `int` is one that a binary
    /// float holds.
    Taken,
    /// The arguments with `--numbers`: a decimal is either, an `int` any.
    TakenTrusted,
    /// The result: a decimal is a string, an `int` any.
    Written,
    /// The result with `--numbers`: both are numbers.
    WrittenAsNumber,
}

/// A JSON Schema (2020-12) of what a codec reads or writes: the same
/// table the decoder reads by, so the two cannot disagree. A struct or an
/// enum is described once, under `$defs`, by its name.
pub fn schema(codec: &Codec, numbers: NumberForm) -> Json {
    let mut defs: Vec<(String, Json)> = Vec::new();
    let mut seen: Vec<usize> = Vec::new();
    let root = shape_schema(codec, numbers, codec.root, &mut defs, &mut seen);
    if defs.is_empty() {
        return root;
    }
    let mut members = match root {
        Json::Object(members) => members,
        other => vec![("allOf".to_string(), Json::Array(vec![other]))],
    };
    members.push(("$defs".to_string(), Json::Object(defs)));
    Json::Object(members)
}

/// A reference to the definition of the type written `name`, escaped
/// for a JSON pointer (`~` as `~0`, `/` as `~1`, RFC 6901). Definitions
/// are keyed by the whole type, `Page[int]` and `Page[string]` apart, and
/// `a.P` apart from `b.P` (v0.78 review).
fn reference(name: &str) -> Json {
    let escaped = name.replace('~', "~0").replace('/', "~1");
    Json::obj(vec![("$ref", Json::Str(format!("#/$defs/{escaped}")))])
}

/// What a decimal written as a string must look like: a JSON number.
pub const DECIMAL_PATTERN: &str = "^-?(0|[1-9][0-9]*)(\\.[0-9]+)?([eE][+-]?[0-9]+)?$";

/// What a date must look like. The calendar (a day the month has, years
/// 0001 to 9999) is the decoder's to check.
pub const DATE_PATTERN: &str = "^[0-9]{4}-[0-9]{2}-[0-9]{2}$";

fn decimal_schema(numbers: NumberForm) -> Json {
    let pattern = ("pattern", Json::str(DECIMAL_PATTERN));
    let description = |text: &str| ("description", Json::str(text));
    Json::obj(match numbers {
        NumberForm::Taken | NumberForm::Written => vec![
            ("type", Json::str("string")),
            pattern,
            description("an exact decimal, at most 18 places, as a string: \"19.99\""),
        ],
        NumberForm::TakenTrusted => vec![
            (
                "type",
                Json::Array(vec![Json::str("string"), Json::str("number")]),
            ),
            pattern,
            description(
                "an exact decimal, at most 18 places: a JSON number or a string of one, \"19.99\"",
            ),
        ],
        NumberForm::WrittenAsNumber => vec![
            ("type", Json::str("number")),
            description("an exact decimal, at most 18 places, as a JSON number: 19.99"),
        ],
    })
}

fn shape_schema(
    codec: &Codec,
    numbers: NumberForm,
    at: usize,
    defs: &mut Vec<(String, Json)>,
    seen: &mut Vec<usize>,
) -> Json {
    match &codec.shapes[at] {
        Shape::Int => {
            let (least, most) = match numbers {
                NumberForm::Taken => (-SAFE_INT, SAFE_INT),
                _ => (i64::MIN, i64::MAX),
            };
            Json::obj(vec![
                ("type", Json::str("integer")),
                ("minimum", Json::Int(least)),
                ("maximum", Json::Int(most)),
            ])
        }
        Shape::Float => Json::obj(vec![
            ("type", Json::str("number")),
            ("minimum", Json::Float(-f64::MAX)),
            ("maximum", Json::Float(f64::MAX)),
        ]),
        Shape::Decimal => decimal_schema(numbers),
        Shape::Money(code) => {
            let currency = match code {
                Some(code) => Json::obj(vec![("const", Json::str(code))]),
                None => Json::obj(vec![
                    ("type", Json::str("string")),
                    (
                        "enum",
                        Json::Array(
                            crate::money::CURRENCIES
                                .iter()
                                .map(|c| Json::str(c.code))
                                .collect(),
                        ),
                    ),
                ]),
            };
            Json::obj(vec![
                ("type", Json::str("object")),
                (
                    "properties",
                    Json::obj(vec![
                        ("amount", decimal_schema(numbers)),
                        ("currency", currency),
                    ]),
                ),
                (
                    "required",
                    Json::Array(vec![Json::str("amount"), Json::str("currency")]),
                ),
                ("additionalProperties", Json::Bool(false)),
            ])
        }
        Shape::Date => Json::obj(vec![
            ("type", Json::str("string")),
            ("format", Json::str("date")),
            ("pattern", Json::str(DATE_PATTERN)),
        ]),
        Shape::Str => Json::obj(vec![("type", Json::str("string"))]),
        Shape::Bool => Json::obj(vec![("type", Json::str("boolean"))]),
        Shape::Array(elem) => Json::obj(vec![
            ("type", Json::str("array")),
            ("items", shape_schema(codec, numbers, *elem, defs, seen)),
        ]),
        Shape::Set(elem) => Json::obj(vec![
            ("type", Json::str("array")),
            ("items", shape_schema(codec, numbers, *elem, defs, seen)),
            ("uniqueItems", Json::Bool(true)),
        ]),
        Shape::Tuple(parts) => {
            let items = parts
                .iter()
                .map(|part| shape_schema(codec, numbers, *part, defs, seen))
                .collect();
            let n = Json::Number(parts.len() as u64);
            Json::obj(vec![
                ("type", Json::str("array")),
                ("prefixItems", Json::Array(items)),
                ("items", Json::Bool(false)),
                ("minItems", n.clone()),
                ("maxItems", n),
            ])
        }
        Shape::Map { key, value } => {
            let mut members = vec![
                ("type", Json::str("object")),
                (
                    "additionalProperties",
                    shape_schema(codec, numbers, *value, defs, seen),
                ),
            ];
            if codec.shapes[*key] == Shape::Date {
                members.push((
                    "propertyNames",
                    Json::obj(vec![("format", Json::str("date"))]),
                ));
            }
            Json::obj(members)
        }
        Shape::Option(inner) => Json::obj(vec![(
            "anyOf",
            Json::Array(vec![
                shape_schema(codec, numbers, *inner, defs, seen),
                Json::obj(vec![("type", Json::str("null"))]),
            ]),
        )]),
        Shape::Secret(inner) => Json::obj(vec![
            (
                "allOf",
                Json::Array(vec![shape_schema(codec, numbers, *inner, defs, seen)]),
            ),
            (
                "description",
                Json::str("read as a secret: the program cannot show it, and no error quotes it"),
            ),
        ]),
        Shape::Struct(record) => {
            let name = record.ty.clone();
            if !seen.contains(&at) {
                seen.push(at);
                let mut properties = Vec::new();
                let mut required = Vec::new();
                for field in &record.fields {
                    properties.push((
                        field.name.clone(),
                        shape_schema(codec, numbers, field.shape, defs, seen),
                    ));
                    let optional = field.default.is_some()
                        || matches!(codec.shapes[field.shape], Shape::Option(_));
                    if !optional {
                        required.push(Json::Str(field.name.clone()));
                    }
                }
                let def = Json::obj(vec![
                    ("type", Json::str("object")),
                    ("properties", Json::Object(properties)),
                    ("required", Json::Array(required)),
                    ("additionalProperties", Json::Bool(false)),
                ]);
                defs.push((name.clone(), def));
            }
            reference(&name)
        }
        Shape::Enum { ty, variants, .. } => {
            if !seen.contains(&at) {
                seen.push(at);
                let mut options = Vec::new();
                for variant in variants {
                    if variant.fields.is_empty() {
                        options.push(Json::obj(vec![(
                            "const",
                            Json::Str(variant.display.clone()),
                        )]));
                        continue;
                    }
                    let mut properties = Vec::new();
                    let mut required = Vec::new();
                    for field in &variant.fields {
                        properties.push((
                            field.name.clone(),
                            shape_schema(codec, numbers, field.shape, defs, seen),
                        ));
                        if !matches!(codec.shapes[field.shape], Shape::Option(_)) {
                            required.push(Json::Str(field.name.clone()));
                        }
                    }
                    let inner = Json::obj(vec![
                        ("type", Json::str("object")),
                        ("properties", Json::Object(properties)),
                        ("required", Json::Array(required)),
                        ("additionalProperties", Json::Bool(false)),
                    ]);
                    options.push(Json::obj(vec![
                        ("type", Json::str("object")),
                        (
                            "properties",
                            Json::Object(vec![(variant.display.clone(), inner)]),
                        ),
                        (
                            "required",
                            Json::Array(vec![Json::Str(variant.display.clone())]),
                        ),
                        ("additionalProperties", Json::Bool(false)),
                    ]));
                }
                defs.push((ty.clone(), Json::obj(vec![("oneOf", Json::Array(options))])));
            }
            reference(ty)
        }
    }
}

/// A function's name as the caller passed it, for a message (v0.78): at
/// most 64 characters, and any character a terminal would act on, or a
/// reader would not see, as `?`. A name is the caller's text, not ours.
pub fn shown_name(name: &str) -> String {
    let mut out = String::new();
    for (count, c) in name.chars().enumerate() {
        if count == 64 {
            out.push('…');
            break;
        }
        out.push(if crate::json::unprintable(c) { '?' } else { c });
    }
    out
}

/// `SFR-E0121`: `function` is not an entry of the file named.
pub(crate) fn not_an_entry(
    file: &str,
    source: &str,
    program: &Program,
    function: &str,
) -> Diagnostic {
    let asked = function;
    let function = &shown_name(function);
    let in_file = |f: &&Function| crate::sources::in_main_file(f.span.start.line);
    let functions: Vec<&Function> = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Function(f) => Some(f),
            _ => None,
        })
        .collect();
    let entries: Vec<&Function> = functions
        .iter()
        .copied()
        .filter(in_file)
        .filter(|f| f.entry.is_some())
        .collect();
    let listed = if entries.is_empty() {
        "This file has no entry: no function in it is marked `@entry`, so a host cannot call any of them.".to_string()
    } else {
        let heads: Vec<String> = entries
            .iter()
            .map(|f| format!("`{}`", crate::navigation::function_signature(f)))
            .collect();
        format!(
            "Call one of the entries of this file: {}.",
            heads.join(", ")
        )
    };
    let own = functions.iter().find(|f| f.name == asked && in_file(f));
    let elsewhere = functions
        .iter()
        .find(|f| declared_name(&f.name) == asked && f.entry.is_some() && !in_file(f));
    let (span, message, more) = match (own, elsewhere) {
        (Some(f), _) => (
            f.name_span,
            format!("`{function}` is not marked `@entry`, so a host cannot call it"),
            format!(" Whether a host may call `{function}` is decided in its file: the person who owns it writes `@entry` on the line before it."),
        ),
        (None, Some(_)) => (
            Span::point(1, 1),
            format!("`{function}` is an entry of a file this file imports, not of this file"),
            " A call reaches only the entries of the file it names: name the file that declares it.".to_string(),
        ),
        (None, None) => (
            Span::point(1, 1),
            format!("this file has no function `{function}`"),
            String::new(),
        ),
    };
    Diagnostic::new(
        file,
        source,
        ErrorId::NotAnEntry,
        span,
        message,
        Some(format!("{listed}{more}")),
    )
}

/// What a stop of a call means (v0.78): an `Err` of the decode is
/// an argument refused, and a `requires` broken at the call is the
/// caller's (`SFR-E0122`, [`CallStatus::Refused`]); anything else is the
/// program's ([`CallStatus::Failed`]), and one that stopped in the code
/// written for the call (a step limit at the call, a result too deep to
/// write) points at the function.
pub(crate) fn classify(
    file: &str,
    source: &str,
    func: &Function,
    driver: &Driver,
    diag: Diagnostic,
) -> (CallStatus, Diagnostic) {
    if diag.id == ErrorId::Unhandled.code() && diag.span == driver.decode {
        let text = diag
            .message
            .strip_prefix("unhandled error: ")
            .unwrap_or(&diag.message);
        return (
            CallStatus::Refused,
            arguments_refused(file, source, func, text, driver.numbers),
        );
    }
    if diag.id == ErrorId::ContractBroken.code() && diag.span == driver.call {
        return (
            CallStatus::Refused,
            requires_broken(file, source, func, &diag.message),
        );
    }
    // Nothing of the program ran.
    if diag.id == ErrorId::Sandbox.code() {
        return (CallStatus::DoesNotStart, diag);
    }
    for (id, status) in [
        (ErrorId::ApprovalNeeded, CallStatus::NeedsApproval),
        (ErrorId::ApprovalDenied, CallStatus::Denied),
    ] {
        if diag.id == id.code() {
            return (status, diag);
        }
    }
    if in_driver(diag.span.start.line) {
        let mut diag = diag;
        diag.file = file.to_string();
        diag.span = func.name_span;
        diag.snippet = crate::diagnostics::snippet_line(source, func.name_span);
        return (CallStatus::Failed, diag);
    }
    (CallStatus::Failed, diag)
}

/// The object a host passes, written out: `{"net": <money[EUR]>, "rate": <decimal>}`.
fn template(func: &Function) -> String {
    let members: Vec<String> = func
        .params
        .iter()
        .map(|p| format!("\"{}\": <{}>", p.name, p.ty.referent()))
        .collect();
    format!("{{{}}}", members.join(", "))
}

/// Whether a decode failed at an `int` that a binary float may have made of
/// another.
fn wants_smaller_int(text: &str) -> bool {
    let what = text.rsplit_once(" (line ").map_or(text, |(what, _)| what);
    what.ends_with(crate::json::NUMBER_REFUSED) && what.contains("expected an int from ")
}

/// Whether a decode failed at a number where a decimal is a string. Of a
/// secret the message does not say what was found, so there it is whether
/// a decimal or an amount was expected.
fn wants_decimal_string(text: &str) -> bool {
    use crate::json::{DECIMAL_STRING, NUMBER_REFUSED};
    let what = text.rsplit_once(" (line ").map_or(text, |(what, _)| what);
    what.ends_with(NUMBER_REFUSED)
        || (what.contains("found <secret>")
            && (what.contains(DECIMAL_STRING) || what.contains("an amount of money")))
}

/// `SFR-E0122` for a decode that failed: `text` is the decode's `Err`,
/// whose path starts at the object of the arguments, so `$.net` is the
/// parameter `net`. `numbers`: the call takes decimals as numbers too.
fn arguments_refused(
    file: &str,
    source: &str,
    func: &Function,
    text: &str,
    numbers: bool,
) -> Diagnostic {
    let name = &func.name;
    let shown = format!("`{}`", arguments_struct(name));
    let text = if text.starts_with("$:") {
        text.replace(
            &format!("{shown} has no fields"),
            &format!("`{name}` takes no arguments"),
        )
        .replace(&format!("{shown} has"), &format!("`{name}` takes"))
        .replace("unknown field", "unknown argument")
        .replace(&format!("of {shown}"), &format!("of `{name}`"))
        .replace("missing field", "missing argument")
        .replace("the field", "the argument")
        .replace(
            &format!("an object for {shown}"),
            &format!("an object of the arguments of `{name}`"),
        )
    } else {
        text.to_string()
    };
    // The parameter the path starts with.
    let param = text.strip_prefix("$.").and_then(|rest| {
        let end = rest.find(['.', '[', ':']).unwrap_or(rest.len());
        func.params.iter().find(|p| p.name == rest[..end])
    });
    let span = param.map_or(func.name_span, |p| p.span);
    let optional: Vec<&str> = func
        .params
        .iter()
        .filter(|p| matches!(p.ty.referent(), Type::Named(n, a) | Type::Enum(n, a) if n == "Option" && a.len() == 1))
        .map(|p| p.name.as_str())
        .collect();
    let left_out = if optional.is_empty() {
        String::new()
    } else {
        format!(" `{}` may be left out or `null`.", optional.join("`, `"))
    };
    let fix = if !numbers && wants_smaller_int(&text) {
        format!("Many programs keep a JSON number as a binary float, which holds not every whole number past 2^53: `9007199254740993` is sent as `9007199254740992`. For an identifier, declare a `string` in place of the `int` and send the digits as one. For a host that writes JSON numbers and keeps every digit, whoever starts the call allows them with `--numbers` (`\"numbers\": true` of `sarfar_call`); decimals of the result are then numbers too. Nothing of `{name}` ran.")
    } else if !numbers && wants_decimal_string(&text) {
        format!("Send a decimal, and the amount of a `money`, as a JSON string with the digits it has at its source: `\"19.99\"`, `{{\"amount\": \"19.99\", \"currency\": \"EUR\"}}`. Quoting a number that already went through a float does not bring its digits back. For a host that writes JSON numbers and keeps every digit, whoever starts the call allows them with `--numbers` (`\"numbers\": true` of `sarfar_call`); the result then has numbers too. Nothing of `{name}` ran.")
    } else {
        format!("Pass one JSON object with one key for each parameter of `{name}` and nothing else, each value as `from_json` reads its type (docs/json.md): `{}`.{left_out} Nothing of `{name}` ran.", template(func))
    };
    let mut diag = Diagnostic::new(
        file,
        source,
        ErrorId::EntryArguments,
        span,
        format!("the arguments of `{name}` are refused: {text}"),
        Some(fix),
    );
    if let Some(param) = param {
        diag.expected_type = Some(param.ty.referent().to_string());
    }
    diag
}

/// `SFR-E0122` for a `requires` of the function that the arguments do
/// not meet: `message` is the stop of `SFR-E0105` at the call, which
/// names the clause and the values of the parameters it reads (`<secret>`
/// for a secret).
fn requires_broken(file: &str, source: &str, func: &Function, message: &str) -> Diagnostic {
    let name = &func.name;
    let rest = message
        .split_once("does not meet ")
        .map_or(message, |(_, rest)| rest);
    let clause = func
        .contracts
        .iter()
        .find(|c| c.kind == ContractKind::Requires && rest.starts_with(&format!("`{}`", c.text())));
    let span = clause.map_or(func.name_span, |c| c.span);
    // The clause's line is in the file named: no other file to name.
    let rest = rest.replace(&format!(" of the file that declares `{name}`)"), ")");
    let rule = clause.map_or_else(|| "its rule".to_string(), |c| format!("`{}`", c.source));
    Diagnostic::new(
        file,
        source,
        ErrorId::EntryArguments,
        span,
        format!("the arguments of `{name}` do not meet {rest}"),
        Some(format!("Pass arguments for which {rule} holds. The rule is part of the declaration of `{name}` and is checked on every call before its body runs: nothing of `{name}` ran.")),
    )
}
