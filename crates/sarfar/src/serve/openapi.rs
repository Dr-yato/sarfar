//! `GET /openapi.json`: what a server offers, as an OpenAPI 3.1 document.

use std::path::Path;

use serde::Serialize;
use serde_json::{json, Map, Value};

use sarfarc::audit::TextHash;
use sarfarc::entry::EntryInfo;
use sarfarc::sources::Snapshot;
use sarfarc::VERSION;

/// The SHA-256 of a program: of the hashes of its files, in load order.
pub fn program_hash(snapshot: &Snapshot) -> String {
    let hashes: Vec<String> = snapshot
        .files()
        .map(|(_, text)| TextHash::of(text).sha256)
        .collect();
    TextHash::of(&hashes.join("\n")).sha256
}

/// Every `status` of a call's report.
pub const CALL_STATUS_WORDS: [&str; 10] = [
    "returned",
    "returned_err",
    "refused",
    "failed",
    "needs_approval",
    "denied",
    "does_not_check",
    "does_not_start",
    "cannot_be_read",
    "stopped",
];

/// What an entry is, for whoever may call it: its declaration, and the rules
/// that are written under it.
pub fn description(entry: &EntryInfo) -> String {
    let mut description = code(&entry.signature);
    for clause in &entry.contracts {
        description.push_str(&format!("\n\n{}", code(clause)));
    }
    description
}

/// A piece of the program as code in Markdown that ends where the piece
/// does, whatever is in it: a text in a `requires` could otherwise go on as
/// if the server said it, or hold characters that a model reads and a
/// person does not see.
pub fn code(text: &str) -> String {
    let text = super::printable(text);
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    match longest {
        0 => format!("`{text}`"),
        n => {
            let fence = "`".repeat(n + 1);
            format!("{fence} {text} {fence}")
        }
    }
}

/// The OpenAPI 3.1 description of a server. Its schemas are those of
/// `sarfar_entries`, each definition (`$defs`) moved to
/// `components/schemas`, where the references of an OpenAPI document are
/// looked up. A type with an `int` is not the same in the arguments and in a
/// result, nor is one with a decimal under `--numbers`: such a type has two
/// definitions, if it is used in both.
pub fn openapi(entries: &[EntryInfo], snapshot: &Snapshot, token: bool) -> Value {
    let mut schemas = Schemas {
        two_forms: two_forms(entries),
        ..Schemas::default()
    };
    let mut paths = Map::new();
    let answer = |what: &str, schema: Value| json!({"description": what, "content": {"application/json": {"schema": schema}}});
    let refused = |what: &str| {
        answer(
            what,
            json!({"anyOf": [
                {"$ref": "#/components/schemas/sarfar.CallReport"},
                {"$ref": "#/components/schemas/sarfar.NotCalled"}
            ]}),
        )
    };
    for entry in entries {
        let mut properties = Map::new();
        let mut required = Vec::new();
        for parameter in &entry.parameters {
            properties.insert(parameter.name.clone(), schemas.add(&parameter.schema));
            if parameter.required {
                required.push(parameter.name.clone());
            }
        }
        let result = match &entry.result {
            Some(result) => {
                schemas.apart = true;
                schemas.add(&result.schema)
            }
            None => json!({"type": "null"}),
        };
        schemas.apart = false;
        let mut operation = json!({
            "operationId": entry.name,
            "summary": format!("Call `{}`", entry.name),
            "description": description(entry),
            "requestBody": {"required": true, "content": {"application/json": {"schema": {
                "type": "object",
                "properties": properties,
                "required": required,
                "additionalProperties": false
            }}}},
            "responses": {
                "200": answer(
                    if entry.returns_result {
                        "The function returned: `status` is `returned` for an `Ok` and `returned_err` for an `Err`."
                    } else {
                        "The function returned."
                    },
                    json!({"allOf": [
                        {"$ref": "#/components/schemas/sarfar.CallReport"},
                        {"type": "object", "properties": {"result": result}}
                    ]}),
                ),
                "400": refused("The body is not JSON, or the request is not HTTP as this server reads it. Nothing ran."),
                "403": refused("A person said no to a step of the call: `status` is `denied` (or a web page sent the request from an origin that is not allowed). The steps before it were done."),
                "409": refused("The call stopped at a step that a person has to approve: `status` is `needs_approval`, and `approval` says what is asked. The steps before it were done. Once it is approved, the same call goes on past it."),
                "422": refused("The arguments are refused: `diagnostics` says which and why. Nothing of the function ran."),
                "500": refused("The program stopped, or its worker process was stopped: it may have done some of its work."),
                "503": refused("Nothing ran: too much to do, or the server is ending. Send the call again after `Retry-After` seconds.")
            }
        });
        if token {
            operation["security"] = json!([{"token": []}]);
            operation["responses"]["401"] = refused("The token is missing or wrong.");
        }
        paths.insert(format!("/call/{}", entry.name), json!({"post": operation}));
    }
    for (path, what) in [
        ("/entries", "The entries, with their types, JSON Schemas, and contracts, as `sarfar call FILE --list --output json` lists them."),
        ("/openapi.json", "This document."),
        ("/health", "Whether the server takes calls. Needs no token."),
    ] {
        let mut operation = json!({
            "summary": what,
            "responses": {"200": answer(what, json!({"type": "object"}))}
        });
        if token && path != "/health" {
            operation["security"] = json!([{"token": []}]);
        }
        paths.insert(path.to_string(), json!({"get": operation}));
    }
    let mut components = schemas.found;
    components.insert(
        "sarfar.CallReport".to_string(),
        json!({
            "type": "object",
            "description": "The report of `sarfar call --output json` (docs/calling.md).",
            "properties": {
                "ok": {"type": "boolean"},
                "status": {"type": "string", "enum": CALL_STATUS_WORDS},
                "function": {"type": "string"},
                "result": {"description": "What the function returned; `null` when it did not return."},
                "stdout": {"type": "string"},
                "diagnostics": {"type": "array", "items": {"$ref": "#/components/schemas/sarfar.Diagnostic"}},
                "audit_seal": {"type": "string", "description": "The last hash of the call's audit log."},
                "approval": {"type": "object", "description": "With the statuses `needs_approval` and `denied`: `digest` names the question, and `request` is the question as exact JSON text."}
            },
            "required": ["ok", "status", "function", "result", "stdout", "diagnostics"]
        }),
    );
    components.insert(
        "sarfar.Diagnostic".to_string(),
        json!({
            "type": "object",
            "properties": {
                "id": {"type": "string", "pattern": "^SFR-E[0-9]{4}$"},
                "message": {"type": "string"},
                "suggested_fix": {"type": ["string", "null"]}
            },
            "required": ["id", "message"]
        }),
    );
    components.insert(
        "sarfar.NotCalled".to_string(),
        json!({
            "type": "object",
            "description": "A request that did not become a call.",
            "properties": {
                "ok": {"const": false},
                "status": {"const": "not_called"},
                "reason": {"type": "string"},
                "message": {"type": "string"},
                "suggested_fix": {"type": "string"}
            },
            "required": ["ok", "status", "reason", "message", "suggested_fix"]
        }),
    );
    let mut components = json!({"schemas": components});
    if token {
        components["securitySchemes"] = json!({"token": {"type": "http", "scheme": "bearer"}});
    }
    let name = Path::new(snapshot.main().0)
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    json!({
        "openapi": "3.1.0",
        "info": {
            "title": name,
            "version": format!("sha256-{}", program_hash(snapshot)),
            "description": format!("The entries of `{name}`, served by sarfar {VERSION}. `version` is a hash of the program: it changes when the program does.")
        },
        "paths": paths,
        "components": components
    })
}

/// The types with one definition in arguments and another in results, or
/// with a reference to such a type.
fn two_forms(entries: &[EntryInfo]) -> Vec<String> {
    let definitions = |schema: &sarfarc::entry::Json| -> Map<String, Value> {
        let mut schema = serde_json::to_value(schema).unwrap_or_default();
        match schema.get_mut("$defs").map(Value::take) {
            Some(Value::Object(found)) => found,
            _ => Map::new(),
        }
    };
    let mut taken = Map::new();
    let mut written = Map::new();
    for entry in entries {
        for parameter in &entry.parameters {
            taken.extend(definitions(&parameter.schema));
        }
        if let Some(result) = &entry.result {
            written.extend(definitions(&result.schema));
        }
    }
    let (mut two, mut same): (Vec<_>, Vec<_>) = taken
        .into_iter()
        .filter(|(ty, _)| written.contains_key(ty))
        .partition(|(ty, taken)| written[ty] != *taken);
    loop {
        let names: Vec<&str> = two.iter().map(|(ty, _)| ty.as_str()).collect();
        let (more, rest): (Vec<_>, Vec<_>) = same
            .into_iter()
            .partition(|(_, definition)| names.iter().any(|ty| refers(definition, ty)));
        same = rest;
        if more.is_empty() {
            return two.into_iter().map(|(ty, _)| ty).collect();
        }
        two.extend(more);
    }
}

/// The type that a reference into `$defs` names.
fn referred(to: &str) -> Option<String> {
    // The escapes of a JSON pointer, in this order.
    to.strip_prefix("#/$defs/")
        .map(|ty| ty.replace("~1", "/").replace("~0", "~"))
}

fn refers(value: &Value, ty: &str) -> bool {
    match value {
        Value::Object(members) => members.iter().any(|(key, value)| {
            (key == "$ref" && value.as_str().and_then(referred).as_deref() == Some(ty))
                || refers(value, ty)
        }),
        Value::Array(items) => items.iter().any(|item| refers(item, ty)),
        _ => false,
    }
}

/// The definitions of an OpenAPI document, by a name such a document
/// allows.
#[derive(Default)]
struct Schemas {
    found: Map<String, Value>,
    /// Each type as the program writes it, with its name here.
    names: Vec<(String, String)>,
    /// The types that are used in arguments and in results and are not the
    /// same there.
    two_forms: Vec<String>,
    /// What is added now is a result, where those types have definitions of
    /// their own, `Invoice_result` beside `Invoice`.
    apart: bool,
}

impl Schemas {
    /// The name of the type `ty`: its own, with `_` for the characters no
    /// component's name may hold (`Page[int]` is `Page_int_`), and a number
    /// where two types would get the same.
    fn name(&mut self, ty: &str) -> String {
        // `T result` is the name of no type.
        let ty = &if self.apart && self.two_forms.iter().any(|known| known == ty) {
            format!("{ty} result")
        } else {
            ty.to_string()
        };
        if let Some((_, name)) = self.names.iter().find(|(known, _)| known == ty) {
            return name.clone();
        }
        let plain: String = ty
            .chars()
            .map(|c| match c {
                'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '-' | '_' => c,
                _ => '_',
            })
            .collect();
        let taken = |name: &str| self.names.iter().any(|(_, known)| known == name);
        let mut name = plain.clone();
        let mut number = 2;
        while taken(&name) {
            name = format!("{plain}.{number}");
            number += 1;
        }
        self.names.push((ty.to_string(), name.clone()));
        name
    }

    /// `schema` with its definitions taken out into this list and its
    /// references pointing there.
    fn add(&mut self, schema: &impl Serialize) -> Value {
        let mut schema = serde_json::to_value(schema).unwrap_or(Value::Bool(true));
        let defs = schema.as_object_mut().and_then(|root| root.remove("$defs"));
        self.point(&mut schema);
        if let Some(Value::Object(defs)) = defs {
            for (ty, mut def) in defs {
                let name = self.name(&ty);
                if !self.found.contains_key(&name) {
                    self.point(&mut def);
                    self.found.insert(name, def);
                }
            }
        }
        schema
    }

    fn point(&mut self, value: &mut Value) {
        match value {
            Value::Object(members) => {
                for (key, value) in members {
                    let ty = match value.as_str().and_then(referred) {
                        Some(ty) if key == "$ref" => ty,
                        _ => {
                            self.point(value);
                            continue;
                        }
                    };
                    *value = Value::String(format!("#/components/schemas/{}", self.name(&ty)));
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| self.point(item)),
            _ => {}
        }
    }
}
