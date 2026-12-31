//! Typed JSON (v0.77): the types of `from_json`, `to_json`, and
//! `to_json_numbers`, and the [`Codec`] each call is run with.
//!
//! The type a call reads or writes is known here and nowhere later: the
//! interpreter's values do not say whether a missing field may be left
//! out, which currency an amount must be in, or what a map's keys are. So
//! this module walks the type, once per call, into a table of shapes
//! ([`crate::json`]), and the interpreter decodes and encodes by that
//! table alone. **This walk is the one place that decides what JSON may
//! carry**: a type that reaches neither [`Walk::shape`]'s table nor its
//! refusal (`SFR-E0114`) cannot be read or written.
//!
//! `from_json` has no argument that says its type. It takes it from the
//! place its result goes, a declared `Result[T, string]`, or from the
//! call itself when that is written `T.from_json(text)` for a struct or
//! an enum `T`; with neither it is `SFR-E0048`.

use super::generics::substitute;
use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::json::{Codec, Field, Record, Shape};
use crate::pretty::expr_text;
use crate::span::Span;

/// What a call does with its type, for the words of `SFR-E0114`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Use {
    Decode,
    Encode,
    /// The rows of a database (v0.86), whose types `types::db` checked
    /// before: read like a document, but a default of a field stands for
    /// nothing, since every field has its column.
    Rows,
}

/// Why a type cannot be carried.
enum Problem {
    Function,
    Dyn,
    Param(String),
    MapKey(Type, Type),
    NestedOption(Type),
    Range,
    Borrow,
    /// A type that is not known: its own diagnostic was reported.
    Unknown,
}

/// A field the walk is inside.
#[derive(Clone)]
struct Inside {
    /// The struct that declares the field, as the program names it; empty
    /// for a variant.
    owner: String,
    /// The struct or the variant as declared, for messages.
    shown: String,
    field: String,
    ty: Type,
}

/// A struct written out without some of its fields, for a fix.
pub(super) struct Plain {
    pub(super) name: String,
    pub(super) decl: String,
    fields: Vec<(String, Type)>,
    /// The invariants that name a removed field, as written.
    pub(super) left_out: Vec<String>,
}

impl Plain {
    /// The fields of the literal that builds the struct, or the struct
    /// it stands for, from the value `from`: a field that is not copied
    /// is cloned, so the value stays whole.
    pub(super) fn copied(&self, from: &str) -> String {
        let fields: Vec<String> = self
            .fields
            .iter()
            .map(|(field, ty)| {
                if ty.is_copy() {
                    format!("{field}: {from}.{field}")
                } else {
                    format!("{field}: clone({from}.{field})")
                }
            })
            .collect();
        fields.join(", ")
    }

    pub(super) fn rules_left_out(&self) -> String {
        let rules: Vec<String> = self.left_out.iter().map(|r| format!("`{r}`")).collect();
        format!("the rule {}", rules.join(" and the rule "))
    }
}

/// The walk of one type into shapes.
struct Walk<'a> {
    cx: &'a Checker,
    usage: Use,
    shapes: Vec<Shape>,
    /// The shape of each type met, a type that holds itself among them.
    seen: Vec<(Type, usize)>,
    /// The default values the shapes name, in the order of their numbers.
    defaults: Vec<Expr>,
    /// The fields the walk is inside, the innermost last.
    inside: Vec<Inside>,
    /// The first type that cannot be carried, with the part of it that
    /// cannot and the field it is in.
    problem: Option<(Problem, Type, Option<Inside>)>,
}

impl Walk<'_> {
    fn refuse(&mut self, problem: Problem, ty: &Type) -> usize {
        if self.problem.is_none() {
            self.problem = Some((problem, ty.clone(), self.inside.last().cloned()));
        }
        self.push(Shape::Bool)
    }

    fn push(&mut self, shape: Shape) -> usize {
        self.shapes.push(shape);
        self.shapes.len() - 1
    }

    fn fields(&mut self, owner: &str, shown: &str, fields: &[(String, Type)]) -> Vec<Field> {
        let defaults = match self.usage {
            Use::Decode => self.cx.defaults.get(owner).cloned().unwrap_or_default(),
            Use::Encode | Use::Rows => Vec::new(),
        };
        let mut out = Vec::with_capacity(fields.len());
        for (name, ty) in fields {
            self.inside.push(Inside {
                owner: owner.to_string(),
                shown: shown.to_string(),
                field: name.clone(),
                ty: ty.clone(),
            });
            let shape = self.shape(ty);
            self.inside.pop();
            let default = defaults.iter().find(|(field, _)| field == name).map(|d| {
                self.defaults.push(d.1.clone());
                self.defaults.len() - 1
            });
            out.push(Field {
                name: name.clone(),
                shape,
                default,
            });
        }
        out
    }

    /// The shape of `ty`, or a refusal recorded in [`Walk::problem`].
    fn shape(&mut self, ty: &Type) -> usize {
        if let Some((_, known)) = self.seen.iter().find(|(seen, _)| seen == ty) {
            return *known;
        }
        let simple = match ty {
            Type::Int => Some(Shape::Int),
            Type::Float => Some(Shape::Float),
            Type::Decimal => Some(Shape::Decimal),
            Type::Money(code) => Some(Shape::Money(*code)),
            Type::Date => Some(Shape::Date),
            Type::String => Some(Shape::Str),
            Type::Bool => Some(Shape::Bool),
            _ => None,
        };
        if let Some(shape) = simple {
            let at = self.push(shape);
            self.seen.push((ty.clone(), at));
            return at;
        }
        match ty {
            Type::Array(elem) => {
                let elem = self.shape(elem);
                self.push(Shape::Array(elem))
            }
            // The language keeps sets to `int`, `string`, and `date`.
            Type::Set(elem) if matches!(**elem, Type::Int | Type::String | Type::Date) => {
                let elem = self.shape(elem);
                self.push(Shape::Set(elem))
            }
            Type::Tuple(parts) if !parts.is_empty() => {
                let parts = parts.iter().map(|part| self.shape(part)).collect();
                self.push(Shape::Tuple(parts))
            }
            // A JSON object's keys are strings, and a date is written as
            // one. An `int` is not: it would have to be converted.
            Type::Map(key, value) => {
                if !matches!(**key, Type::String | Type::Date) {
                    return self.refuse(Problem::MapKey((**key).clone(), (**value).clone()), ty);
                }
                let key = self.shape(key);
                let value = self.shape(value);
                self.push(Shape::Map { key, value })
            }
            // The prelude's `Option` is `null` or the value. JSON has one
            // `null`, so an `Option` straight inside another could not
            // tell `None` from `Some(None)`.
            Type::Enum(name, args) if name == "Option" && args.len() == 1 => {
                if matches!(&args[0], Type::Enum(inner, _) if inner == "Option") {
                    return self.refuse(Problem::NestedOption(args[0].clone()), ty);
                }
                let inner = self.shape(&args[0]);
                self.push(Shape::Option(inner))
            }
            Type::Struct(name, args) => {
                let Some(declared) = self.cx.structs.get(name).cloned() else {
                    return self.refuse(Problem::Unknown, ty);
                };
                // The type's own place first: a field may hold it again.
                let own = self.push(Shape::Bool);
                self.seen.push((ty.clone(), own));
                let subst = self.cx.args_subst(name, args);
                let fields: Vec<(String, Type)> = declared
                    .iter()
                    .map(|(field, ty)| (field.clone(), substitute(ty, &subst)))
                    .collect();
                let shown = declared_name(name).to_string();
                let fields = self.fields(name, &shown, &fields);
                let mut record = Record::new(name.clone(), shown, fields);
                record.ty = ty.to_string();
                self.shapes[own] = Shape::Struct(record);
                own
            }
            Type::Enum(name, args) => {
                let Some(declared) = self.cx.enums.get(name).cloned() else {
                    return self.refuse(Problem::Unknown, ty);
                };
                let own = self.push(Shape::Bool);
                self.seen.push((ty.clone(), own));
                let subst = self.cx.args_subst(name, args);
                let display = declared_name(name).to_string();
                let mut variants = Vec::with_capacity(declared.len());
                for (variant, fields) in &declared {
                    let fields: Vec<(String, Type)> = fields
                        .iter()
                        .map(|(field, ty)| (field.clone(), substitute(ty, &subst)))
                        .collect();
                    let shown = format!("{display}.{variant}");
                    // A variant's fields have no defaults (v0.41).
                    let fields = self.fields("", &shown, &fields);
                    variants.push(Record::new(
                        format!("{name}.{variant}"),
                        variant.clone(),
                        fields,
                    ));
                }
                let by_name = variants
                    .iter()
                    .enumerate()
                    .map(|(i, v)| (v.display.clone(), i))
                    .collect();
                self.shapes[own] = Shape::Enum {
                    ty: ty.to_string(),
                    display,
                    variants,
                    by_name,
                };
                own
            }
            // A secret is read as its plain type and wrapped (v0.76): an
            // account number in a document is a secret on arrival. It is
            // never written: `synth_to_json` refuses the type before the
            // walk (`SFR-E0117`).
            Type::Secret(inner) if self.usage != Use::Encode => {
                let inner = self.shape(inner);
                self.push(Shape::Secret(inner))
            }
            Type::Fn(..) => self.refuse(Problem::Function, ty),
            Type::Dyn(_) => self.refuse(Problem::Dyn, ty),
            Type::Param(name) => self.refuse(Problem::Param(name.clone()), ty),
            Type::Range => self.refuse(Problem::Range, ty),
            Type::Ref(_) | Type::RefMut(_) => self.refuse(Problem::Borrow, ty),
            _ => self.refuse(Problem::Unknown, ty),
        }
    }
}

/// Whether `ty` mentions a type parameter that is not in `scope`: one a
/// generic call has not fixed yet, which says nothing about what to
/// decode.
pub(super) fn mentions_free_param(ty: &Type, scope: &[String]) -> bool {
    match ty {
        Type::Param(name) => !scope.contains(name),
        Type::Array(inner) | Type::Set(inner) | Type::Ref(inner) | Type::RefMut(inner) => {
            mentions_free_param(inner, scope)
        }
        Type::Map(key, value) => {
            mentions_free_param(key, scope) || mentions_free_param(value, scope)
        }
        Type::Named(_, args) | Type::Struct(_, args) | Type::Enum(_, args) => {
            args.iter().any(|arg| mentions_free_param(arg, scope))
        }
        Type::Tuple(parts) => parts.iter().any(|part| mentions_free_param(part, scope)),
        Type::Fn(params, ret) => {
            params.iter().any(|p| mentions_free_param(p, scope)) || mentions_free_param(ret, scope)
        }
        _ => false,
    }
}

pub(super) fn result_of(ty: Type) -> Type {
    Type::Enum("Result".into(), vec![ty, Type::String])
}

impl Checker {
    /// The codec of `ty` for the call at `span`, with the default values
    /// it names, or `SFR-E0114` for the first part of `ty` that JSON
    /// cannot carry.
    pub(super) fn json_codec(
        &mut self,
        ty: &Type,
        span: Span,
        usage: Use,
    ) -> Option<(Codec, Vec<Expr>)> {
        let mut walk = Walk {
            cx: self,
            usage,
            shapes: Vec::new(),
            seen: Vec::new(),
            defaults: Vec::new(),
            inside: Vec::new(),
            problem: None,
        };
        let root = walk.shape(ty);
        let (shapes, defaults, problem) = (walk.shapes, walk.defaults, walk.problem);
        let Some((problem, part, field)) = problem else {
            let codec = Codec {
                shapes,
                root,
                target: ty.to_string(),
                defaults: defaults.len(),
                numbers: true,
            };
            return Some((codec, defaults));
        };
        if matches!(problem, Problem::Unknown) || part.contains_error() {
            return None;
        }
        // Where the part is: the field that holds it, or the type itself.
        let place = match &field {
            Some(inside) if inside.ty == part => {
                format!("field `{}` of `{}` is", inside.field, inside.shown)
            }
            Some(inside) => format!(
                "field `{}` of `{}`, a `{}`, holds",
                inside.field, inside.shown, inside.ty
            ),
            None if part == *ty => "the type is".to_string(),
            None => format!("`{ty}` holds"),
        };
        let (verb, call) = match usage {
            Use::Decode | Use::Rows => ("read from", "from_json"),
            Use::Encode => ("written as", "to_json"),
        };
        let (what, fix) = match problem {
            Problem::Function => (
                format!("a function, `{part}`"),
                format!(
                    "JSON carries data, never code. {}",
                    self.without_field(field.as_ref(), usage)
                ),
            ),
            Problem::Dyn => (
                format!("a trait object, `{part}`"),
                format!("A document does not say which type behind `{part}` it holds, and a `dyn` value does not show its fields. Use an enum with one variant for each type that implements the trait, `enum Any {{ First(value: A), Second(value: B) }}`, in place of `{part}`: JSON writes it as `{{\"First\": {{\"value\": ...}}}}`."),
            ),
            Problem::Param(name) => (
                format!("the type parameter `{name}`"),
                match usage {
                    Use::Decode | Use::Rows => format!("`from_json` needs the type itself, and inside this generic code `{name}` stands for any type. Decode in the caller, where the type is written out, `<Type>.from_json(text)`, and pass the decoded value to this function."),
                    Use::Encode => format!("`to_json` needs the type itself, and inside this generic code `{name}` stands for any type. Call `to_json(value)` in the caller, where the value's type is written out, or take a parameter `write: fn({name}) -> string` and pass `fn(v) {{ to_json(v) }}` from there."),
                },
            ),
            Problem::MapKey(key, value) => (
                format!("a map with `{key}` keys, `{part}`"),
                format!("The keys of a JSON object are strings, and nothing is converted. Declare the type as `Map[string, {value}]`, with the keys as text, or as `[({key}, {value})]`, an array of pairs."),
            ),
            Problem::NestedOption(inner) => (
                format!("an `Option` straight inside an `Option`, `{part}`"),
                format!("JSON has one `null`, so `Option.None` and `Option.Some(value: Option.None)` would be written the same. Declare the type as `{inner}`."),
            ),
            Problem::Range => (
                "a `range`".to_string(),
                "Carry the two ends as numbers, `(int, int)` or two `int` fields, and write `start..end` where the range is used.".to_string(),
            ),
            Problem::Borrow => (
                format!("a borrow, `{part}`"),
                format!("Use `{call}` on the value itself."),
            ),
            Problem::Unknown => return None,
        };
        self.emit(
            ErrorId::JsonType,
            span,
            format!("`{ty}` cannot be {verb} JSON: {place} {what}"),
            Some(fix),
            Some("a type made of data".into()),
            Some(part.to_string()),
        );
        None
    }

    /// The struct to declare in place of the plain struct `owner` without
    /// the fields `removed`: the other fields with their defaults, and
    /// the invariants that name none of the removed fields. `None` for a
    /// generic struct, a variant, or a struct with no other field.
    pub(super) fn plain_struct(&self, owner: &str, shown: &str, removed: &[&str]) -> Option<Plain> {
        let generic = self
            .type_params
            .get(owner)
            .is_some_and(|params| !params.is_empty());
        let fields: Vec<(String, Type)> = self
            .structs
            .get(owner)?
            .iter()
            .filter(|(field, _)| !removed.contains(&field.as_str()))
            .cloned()
            .collect();
        if generic || fields.is_empty() {
            return None;
        }
        let defaults = self.defaults.get(owner).cloned().unwrap_or_default();
        let declared: Vec<String> = fields
            .iter()
            .map(
                |(field, ty)| match defaults.iter().find(|(name, _)| name == field) {
                    Some((_, default)) => format!("{field}: {ty} := {}", expr_text(default)),
                    None => format!("{field}: {ty}"),
                },
            )
            .collect();
        let (mut kept, mut left_out) = (Vec::new(), Vec::new());
        for text in self.struct_rules.get(owner).into_iter().flatten() {
            // A rule names a field when the field's name is a word of it.
            let names = text
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .any(|word| removed.contains(&word));
            if names {
                left_out.push(text.clone());
            } else {
                kept.push(text.clone());
            }
        }
        let name = format!("{shown}Data");
        // An invariant stands on a line of its own, so a struct that has
        // one is written over several lines.
        let decl = if kept.is_empty() {
            format!("struct {name} {{ {} }}", declared.join(", "))
        } else {
            let rules: Vec<String> = kept.iter().map(|rule| format!("    {rule}")).collect();
            format!(
                "struct {name} {{\n    {}\n{}\n}}",
                declared.join(",\n    "),
                rules.join("\n")
            )
        };
        Some(Plain {
            name,
            decl,
            fields,
            left_out,
        })
    }

    /// How to keep a field that JSON cannot carry out of the type: the
    /// struct to declare without it, written out when the field is a
    /// plain struct's own, with what builds one from the other.
    fn without_field(&self, field: Option<&Inside>, usage: Use) -> String {
        let call = match usage {
            Use::Decode | Use::Rows => "from_json",
            Use::Encode => "to_json",
        };
        let Some(inside) = field else {
            return format!("Use `{call}` on a type that holds only data.");
        };
        let (shown, name) = (&inside.shown, &inside.field);
        let Some(plain) = self.plain_struct(&inside.owner, shown, &[name.as_str()]) else {
            return format!("Keep the field out of the type: declare a struct with the fields of `{shown}` except `{name}`, and use `{call}` on that.");
        };
        let (data, decl) = (&plain.name, &plain.decl);
        match usage {
            Use::Decode | Use::Rows => {
                let mut fix = format!("Keep the field out of the type that is read: declare `{decl}`, decode that, `data := {data}.from_json(text)?`, and build the value from it, `{shown}({}, {name}: <function>)`.", plain.copied("data"));
                if !plain.left_out.is_empty() {
                    fix.push_str(&format!(" `{data}` leaves out {}, which names `{name}`: it is checked when the `{shown}` is built, where breaking it stops the program.", plain.rules_left_out()));
                }
                fix
            }
            Use::Encode => {
                let mut fix = format!("Keep the field out of the type that is written: declare `{decl}` and write `to_json({data}({}))`, with the value where `value` stands.", plain.copied("value"));
                if !plain.left_out.is_empty() {
                    fix.push_str(&format!(
                        " `{data}` leaves out {}, which names `{name}`.",
                        plain.rules_left_out()
                    ));
                }
                fix
            }
        }
    }

    /// `SFR-E0117` for `to_json` or `to_json_numbers` of a value whose
    /// type holds a secret (v0.76): JSON text is plain, and a secret is
    /// never written into it. The fix writes out the struct without the
    /// secret fields when they are a plain struct's own, and names
    /// `reveal` for a file that must send the secret itself.
    fn json_would_show(&mut self, name: &str, arg: &Expr, ty: &Type) {
        let text = expr_text(arg);
        let described = if matches!(ty.referent(), Type::Secret(_)) {
            format!("the secret value `{text}` of type `{ty}`")
        } else {
            format!("`{text}` of type `{ty}`, which holds a secret")
        };
        let reveal = "To send a secret itself, declare `@allow(reveal)` at the top of this file, where a reviewer reads it, and encode a struct whose field holds the plain value, `reveal(...)` of the secret.";
        let plain = match ty.referent() {
            Type::Struct(owner, args) if args.is_empty() => {
                let secret: Vec<&str> = self
                    .structs
                    .get(owner)
                    .map(|fields| {
                        fields
                            .iter()
                            .filter(|(_, ty)| self.holds_secret(ty))
                            .map(|(field, _)| field.as_str())
                            .collect()
                    })
                    .unwrap_or_default();
                self.plain_struct(owner, declared_name(owner), &secret)
                    .map(|plain| (plain, secret.join("`, `")))
            }
            _ => None,
        };
        // The value as the fix reads its fields: a name, or a place to
        // write one.
        let from = if matches!(arg, Expr::Name { .. }) {
            text.clone()
        } else {
            "value".to_string()
        };
        let fix = match plain {
            Some((plain, secret)) => {
                let mut fix = format!("JSON text is plain, so a secret is never written into it. Write the value without `{secret}`: declare `{}` and write `{name}({}({}))` in place of `{name}({text})`.", plain.decl, plain.name, plain.copied(&from));
                if !plain.left_out.is_empty() {
                    fix.push_str(&format!(" `{}` leaves out {}, which reads a secret.", plain.name, plain.rules_left_out()));
                }
                format!("{fix} {reveal}")
            }
            None if matches!(ty.referent(), Type::Secret(_)) => format!("JSON text is plain, so a secret is never written into it. Leave the value out of what is written. To send it, write `{name}(reveal({text}))` in place of `{name}({text})` and declare `@allow(reveal)` at the top of this file, where a reviewer reads it."),
            None => format!("JSON text is plain, so a secret is never written into it. Encode a value of a type that holds no secret: for each struct that holds one, a struct without that field. {reveal}"),
        };
        self.emit(
            ErrorId::SecretShown,
            arg.span(),
            format!("`{name}` would write {described}"),
            Some(fix),
            Some("a value without a secret".into()),
            Some(ty.to_string()),
        );
    }

    /// Whether `expr` is a call of the built-in `from_json`, in either
    /// form: its result type comes from the place it goes to.
    pub(super) fn is_from_json(&self, expr: &Expr) -> bool {
        let Expr::Call { callee, .. } = expr else {
            return false;
        };
        match callee.as_ref() {
            Expr::Name { name, .. } => name == "from_json" && self.is_builtin_name(name),
            Expr::Field { recv, field, .. } => {
                field == "from_json" && self.json_type_named(recv).is_some()
            }
            _ => false,
        }
    }

    /// Whether a call of `name`, a built-in's name, is the built-in: no
    /// type or constant of the program took the name, and no local hides
    /// it (a function cannot take it, `SFR-E0007`).
    pub(super) fn is_builtin_name(&self, name: &str) -> bool {
        !self.functions.contains_key(name)
            && !self.structs.contains_key(name)
            && !self.enums.contains_key(name)
            && !self.consts.contains_key(name)
            && self.lookup(name).is_none()
    }

    /// The struct or enum that `recv` names in `recv.from_json(...)`.
    fn json_type_named(&self, recv: &Expr) -> Option<String> {
        let name = self.type_path(recv)?;
        (self.structs.contains_key(&name) || self.enums.contains_key(&name)).then_some(name)
    }

    /// `T.from_json` named without a call, for a struct or an enum `T`:
    /// `SFR-E0010`, with the closure that calls it. Returns whether
    /// `recv` names such a type.
    pub(super) fn json_type_value(&mut self, recv: &Expr, span: Span) -> bool {
        let Some(name) = self.json_type_named(recv) else {
            return false;
        };
        let shown = expr_text(recv);
        let generic = self
            .type_params
            .get(&name)
            .is_some_and(|params| !params.is_empty());
        let ty = if generic {
            format!("{shown}[<type>]")
        } else {
            shown.clone()
        };
        self.emit(
            ErrorId::NotAFunction,
            span,
            format!("the built-in `{shown}.from_json` cannot be used as a value"),
            Some(format!("Wrap it in a closure, for example `fn(text: string) -> Result[{ty}, string] {{ {shown}.from_json(text) }}`.")),
            None,
            Some("built-in function".into()),
        );
        true
    }

    /// `T.from_json(text)` for a struct or an enum `T`: `from_json` with
    /// the type named in the call. `None` when `callee` is not that.
    pub(super) fn named_from_json(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        span: Span,
        expected: Option<&Type>,
    ) -> Option<Type> {
        let Expr::Field {
            recv,
            field,
            field_span,
            ..
        } = callee
        else {
            return None;
        };
        if field != "from_json" {
            return None;
        }
        let name = self.json_type_named(recv)?;
        if args.len() != 1 {
            self.emit(
                ErrorId::Arity,
                span,
                format!(
                    "`{}.from_json` expects 1 argument(s), found {}",
                    declared_name(&name),
                    args.len()
                ),
                Some(format!(
                    "Pass the JSON text: `{}.from_json(text)`.",
                    expr_text(recv)
                )),
                None,
                None,
            );
            for arg in args {
                let _ = self.check_loose(arg);
            }
            return Some(Type::Error);
        }
        // A generic type takes its type arguments from the place the
        // result goes, as `Option.None` does.
        let params = self.type_params.get(&name).cloned().unwrap_or_default();
        let is_struct = self.structs.contains_key(&name);
        let make = |args: Vec<Type>| {
            if is_struct {
                Type::Struct(name.clone(), args)
            } else {
                Type::Enum(name.clone(), args)
            }
        };
        let target = if params.is_empty() {
            make(Vec::new())
        } else {
            let given = match expected {
                Some(Type::Enum(result, parts)) if result == "Result" && parts.len() == 2 => {
                    match &parts[0] {
                        Type::Struct(n, a) | Type::Enum(n, a)
                            if *n == name && a.len() == params.len() =>
                        {
                            Some(a.clone())
                        }
                        _ => None,
                    }
                }
                _ => None,
            };
            match given {
                Some(given)
                    if !given
                        .iter()
                        .any(|arg| mentions_free_param(arg, &self.type_scope)) =>
                {
                    make(given)
                }
                _ => {
                    let _ = self.check_expr(&args[0], Some(&Type::String));
                    let shown = expr_text(recv);
                    let holes = vec!["<type>"; params.len()].join(", ");
                    self.emit(
                        ErrorId::GenericArgs,
                        span,
                        format!(
                            "cannot infer type parameter(s) {} of `{}`",
                            params.join(", "),
                            declared_name(&name)
                        ),
                        Some(format!(
                            "`{shown}` is generic, and the call does not say what it holds. Give the place the result goes its type: `decoded: Result[{shown}[{holes}], string] := {shown}.from_json({})`.",
                            expr_text(&args[0])
                        )),
                        None,
                        None,
                    );
                    return Some(Type::Error);
                }
            }
        };
        let plain = Expr::Name {
            name: "from_json".into(),
            span: *field_span,
        };
        Some(self.decode_into(target, plain, args, span))
    }

    /// `from_json(text)`: the type comes from `expected`, the type of the
    /// place the result goes.
    pub(super) fn synth_from_json(
        &mut self,
        args: &[Expr],
        span: Span,
        expected: Option<&Type>,
    ) -> Type {
        self.json.remove(&span);
        let text = expr_text(&args[0]);
        let target = match expected {
            Some(Type::Enum(name, parts))
                if name == "Result"
                    && parts.len() == 2
                    && !parts[0].contains_error()
                    && !mentions_free_param(&parts[0], &self.type_scope) =>
            {
                Some(parts[0].clone())
            }
            _ => None,
        };
        // The bare form never decodes a `Result` itself (v0.77 review):
        // in a function that returns `Result[A, string]`, `return
        // from_json(t)?` would read a `Result` out of the document, and
        // let the document choose the error. A `Result` inside a
        // declared type is an enum like any other, and one at the top of
        // a document is named: `Result.from_json(text)`.
        if let Some(Type::Enum(name, parts)) = &target {
            if name == "Result" && parts.len() == 2 {
                let _ = self.check_expr(&args[0], Some(&Type::String));
                let inner = &parts[0];
                self.emit(
                    ErrorId::GenericArgs,
                    span,
                    format!("`from_json` here would decode a `Result[{inner}, {}]` out of the document, not a `{inner}`", parts[1]),
                    Some(format!("`from_json({text})` already is a `Result`. To return it, write `return from_json({text})` without `?`. To go on with the value, bind it: `decoded: {inner} := from_json({text})?`. If the document itself holds a `Result`, name the type in the call: `Result.from_json({text})`.")),
                    Some(format!("Result[{inner}, string]")),
                    Some(format!("Result[Result[{inner}, {}], string]", parts[1])),
                );
                return Type::Error;
            }
        }
        let Some(target) = target else {
            let _ = self.check_expr(&args[0], Some(&Type::String));
            match expected {
                // A diagnostic was reported where the type was written.
                Some(ty) if ty.contains_error() => {}
                Some(ty)
                    if !matches!(ty, Type::Enum(name, _) if name == "Result")
                        && !mentions_free_param(ty, &self.type_scope)
                        && !ty.contains_ref() =>
                {
                    self.emit(
                        ErrorId::GenericArgs,
                        span,
                        format!("`from_json` returns a `Result`, and this place takes a `{ty}`"),
                        Some(format!("The text may not hold a `{ty}`, so `from_json` returns a `Result[{ty}, string]`. Write `from_json({text})?` to pass the error on (in `main`, to stop the program with it), or bind the result, `decoded: Result[{ty}, string] := from_json({text})`, and `match` on it.")),
                        Some(format!("Result[{ty}, string]")),
                        Some(ty.to_string()),
                    );
                }
                _ => {
                    self.emit(
                        ErrorId::GenericArgs,
                        span,
                        "`from_json` does not say what type it decodes into",
                        Some(format!("Name the type the text holds. For a struct or an enum, in the call: `<Type>.from_json({text})`. For any other type, such as a list, on the place the result goes: `decoded: Result[<type>, string] := from_json({text})`, or with `?`, `decoded: <type> := from_json({text})?`.")),
                        None,
                        None,
                    );
                }
            }
            return Type::Error;
        };
        let callee = Expr::Name {
            name: "from_json".into(),
            span: Span::new(span.start, span.start),
        };
        self.decode_into(target, callee, args, span)
    }

    /// Type `callee(args)`, a decode into `target`, and record its codec
    /// and the call the interpreter runs: the text, then the default
    /// values the codec names, each a constant expression that is
    /// computed again for every call, as for a struct literal that leaves
    /// the field out.
    fn decode_into(&mut self, target: Type, callee: Expr, args: &[Expr], span: Span) -> Type {
        self.json.remove(&span);
        let _ = self.check_expr(&args[0], Some(&Type::String));
        let Some((codec, defaults)) = self.json_codec(&target, span, Use::Decode) else {
            return Type::Error;
        };
        self.json.insert(span, codec);
        let mut all = Vec::with_capacity(1 + defaults.len());
        all.push(args[0].clone());
        all.extend(defaults);
        self.rewrites.insert(
            span,
            Expr::Call {
                callee: Box::new(callee),
                args: all,
                span,
            },
        );
        result_of(target)
    }

    /// `to_json(value)` and `to_json_numbers(value)`: the value is read,
    /// and its type decides what is written.
    pub(super) fn synth_to_json(&mut self, which: Builtin, args: &[Expr], span: Span) -> Type {
        self.json.remove(&span);
        self.allow_borrow = true;
        let ty = self.check_expr(&args[0], None);
        self.allow_borrow = false;
        if ty.contains_error() {
            return Type::String;
        }
        if self.holds_secret(&ty) {
            self.json_would_show(which.name(), &args[0], &ty);
            return Type::String;
        }
        if let Some((codec, _)) = self.json_codec(ty.referent(), span, Use::Encode) {
            self.json.insert(span, codec);
        }
        Type::String
    }

    /// Whether `name` is one of the three JSON built-ins, as declared
    /// (a file behind an alias declares `lib.to_json` as `to_json`).
    pub(super) fn is_json_name(name: &str) -> bool {
        Builtin::from_name(declared_name(name)).is_some_and(Builtin::is_json)
    }

    /// `SFR-E0007` for anything else of a program named like a JSON
    /// built-in: a local, a parameter, a closure's parameter, a loop's
    /// name, a name a pattern binds, a constant, a type, a trait, a type
    /// parameter, a variant. A local of the name would answer the call
    /// `from_json(text)` in its function, which is the only form for a
    /// list, a map, or a tuple, with code of the program's own; a variant
    /// would be what `T.from_json` names. The names are new with these
    /// built-ins, so no program had them. `what` is the kind of thing
    /// declared. Returns whether it reported.
    pub(super) fn reserved_json_name(&mut self, name: &str, span: Span, what: &str) -> bool {
        if !Self::is_json_name(name) || crate::prelude::in_prelude(span.start.line) {
            return false;
        }
        let name = declared_name(name);
        self.emit(
            ErrorId::DuplicateDef,
            span,
            format!("`{name}` is a built-in function of JSON, and {what} cannot have that name"),
            Some(format!("`{name}(...)`, `value.to_json()`, and `Type.from_json(text)` always mean the built-in, in every file, so that what reads or writes a document is never code of the program (docs/json.md). Give this another name, for example `{name}_value`, here and wherever it is used.")),
            None,
            None,
        );
        true
    }

    /// `SFR-E0007` for a method, an associated function, or a trait
    /// method named like a JSON built-in (v0.77): `value.to_json()` and
    /// `Type.from_json(text)` are always the built-in, so what a reviewer
    /// reads there is what runs.
    pub(super) fn reserved_json_method(&mut self, owner: &str, name: &str, span: Span) -> bool {
        if !Builtin::from_name(name).is_some_and(Builtin::is_json)
            || crate::prelude::in_prelude(span.start.line)
        {
            return false;
        }
        let owner = declared_name(owner);
        self.emit(
            ErrorId::DuplicateDef,
            span,
            format!("`{name}` is a built-in function of JSON, and `{owner}` cannot declare a method of that name"),
            Some(format!("`value.to_json()` and `Type.from_json(text)` always mean the built-in, which reads and writes a value exactly as its type declares it (docs/json.md). Remove this method and call the built-in, or give yours a name of its own, for example `{name}_of`, here and in every call.")),
            None,
            None,
        );
        true
    }

    /// The same for a field that holds a function: `value.to_json()`
    /// would call the function in the field.
    pub(super) fn reserved_json_field(&mut self, owner: &str, field: &FieldDecl) {
        if !Builtin::from_name(&field.name).is_some_and(Builtin::is_json)
            || !matches!(field.ty, Type::Fn(..))
            || crate::prelude::in_prelude(field.name_span.start.line)
        {
            return;
        }
        let (owner, name) = (declared_name(owner), &field.name);
        self.emit(
            ErrorId::DuplicateDef,
            field.name_span,
            format!("`{name}` is a built-in function of JSON, and a field of `{owner}` that holds a function cannot have that name"),
            Some(format!("`value.{name}(...)` always means the built-in (docs/json.md), and a function in a field of that name would be called in its place. Give the field another name, for example `{name}_with`, here and wherever it is used.")),
            None,
            None,
        );
    }
}
