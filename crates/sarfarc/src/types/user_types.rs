//! User-declared types: structs (v0.12) and enums with `match` (v0.13).
//!
//! Registration resolves every written type name, rejects types no value can
//! ever have (`SFR-E0042`), and the checks below type field reads, struct and
//! variant literals, and `match` statements.

use std::collections::{HashMap, HashSet};

use super::generics::{substitute, Subst};
use super::patterns::{tuple_names, Place, Seen, Shape};
use super::values::ValueCx;
use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

/// Field names and types, in declaration order.
pub(super) type Fields = Vec<(String, Type)>;

impl Checker {
    /// Record every struct and enum, resolve their field types, and reject a
    /// type no value can ever have.
    pub(super) fn register_user_types(&mut self, program: &Program) {
        // Name -> span of the declaration that owns it. A later duplicate is
        // reported once and then ignored, so it cannot replace the first
        // (which may be the prelude's) and cause follow-on errors.
        let mut taken: HashMap<String, Span> = HashMap::new();
        for item in &program.items {
            let (name, span) = match item {
                Item::Struct(decl) => (&decl.name, decl.name_span),
                Item::Enum(decl) => (&decl.name, decl.name_span),
                _ => continue,
            };
            if super::generics::is_builtin_type_name(name) {
                self.emit(
                    ErrorId::DuplicateDef,
                    span,
                    format!("`{name}` is a built-in type and cannot be declared again"),
                    Some("Give your type another name.".into()),
                    None,
                    None,
                );
                continue;
            }
            if super::generics::is_secret_builtin_name(name) {
                self.secret_name_taken(name, span);
                continue;
            }
            if self.reserved_json_name(name, span, "a type") {
                continue;
            }
            if let Some(first) = taken.get(name) {
                let (message, fix) = if crate::prelude::in_prelude(first.start.line) {
                    (
                        format!("`{name}` is part of the prelude and cannot be declared again"),
                        format!("Use the prelude's `{name}`, or give your type another name. You may add methods with `impl {name} {{ ... }}`."),
                    )
                } else {
                    (
                        format!("type `{name}` is already defined"),
                        "Structs and enums share one namespace. Rename one of them.".to_string(),
                    )
                };
                self.emit(ErrorId::DuplicateDef, span, message, Some(fix), None, None);
                continue;
            }
            taken.insert(name.clone(), span);
            match item {
                Item::Struct(decl) => {
                    // A function in a field named like a JSON built-in
                    // would be called in its place (v0.77).
                    for field in &decl.fields {
                        self.reserved_json_field(&decl.name, field);
                    }
                    let rules = decl.invariants.iter().map(Contract::text).collect();
                    self.struct_rules.insert(decl.name.clone(), rules);
                    let params = self.declare_type_params(&decl.type_params);
                    self.type_params.insert(decl.name.clone(), params);
                    let fields = self.unique_fields(&decl.fields, &decl.name);
                    self.structs.insert(decl.name.clone(), fields);
                }
                Item::Enum(decl) => {
                    let params = self.declare_type_params(&decl.type_params);
                    self.type_params.insert(decl.name.clone(), params);
                    let variants = self.unique_variants(decl);
                    self.enums.insert(decl.name.clone(), variants);
                }
                _ => {}
            }
        }
        // Field types may name types declared later, so resolve them now that
        // every name is known.
        let owns = |name: &str, span: Span| taken.get(name) == Some(&span);
        for item in &program.items {
            match item {
                Item::Struct(decl) if owns(&decl.name, decl.name_span) => {
                    let params = self.type_params[&decl.name].clone();
                    let resolved =
                        self.with_type_scope(&params, |cx| cx.resolve_fields(&decl.fields));
                    self.structs.insert(decl.name.clone(), resolved);
                }
                Item::Enum(decl) if owns(&decl.name, decl.name_span) => {
                    let params = self.type_params[&decl.name].clone();
                    let mut variants = Vec::new();
                    for variant in &decl.variants {
                        let fields =
                            self.with_type_scope(&params, |cx| cx.resolve_fields(&variant.fields));
                        variants.push((variant.name.clone(), fields));
                    }
                    let known: HashSet<String> = self.enums[&decl.name]
                        .iter()
                        .map(|(name, _)| name.clone())
                        .collect();
                    variants.retain(|(name, _)| known.contains(name));
                    variants.dedup_by(|a, b| a.0 == b.0);
                    self.enums.insert(decl.name.clone(), variants);
                }
                _ => {}
            }
        }
        self.reject_unbuildable(program);
    }

    fn unique_fields(&mut self, decls: &[FieldDecl], owner: &str) -> Fields {
        let mut fields: Fields = Vec::new();
        // Names seen in a set (limits: a struct of 88,902 fields took 14 s).
        let mut seen: HashSet<&str> = HashSet::new();
        for field in decls {
            if !seen.insert(field.name.as_str()) {
                self.emit(
                    ErrorId::DuplicateDef,
                    field.name_span,
                    format!("field `{}` is already declared in `{owner}`", field.name),
                    Some("Rename one of the fields, or remove the duplicate.".into()),
                    None,
                    None,
                );
                continue;
            }
            fields.push((field.name.clone(), field.ty.clone()));
        }
        fields
    }

    fn unique_variants(&mut self, decl: &EnumDecl) -> Vec<(String, Fields)> {
        let mut variants: Vec<(String, Fields)> = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        for variant in &decl.variants {
            // `T.from_json` names the built-in, never a variant (v0.77).
            let _ = self.reserved_json_name(&variant.name, variant.name_span, "a variant");
            if !seen.insert(variant.name.as_str()) {
                self.emit(
                    ErrorId::DuplicateDef,
                    variant.name_span,
                    format!(
                        "variant `{}` is already declared in `{}`",
                        variant.name, decl.name
                    ),
                    Some("Rename one of the variants, or remove the duplicate.".into()),
                    None,
                    None,
                );
                continue;
            }
            let owner = variant_key(&decl.name, &variant.name);
            let fields = self.unique_fields(&variant.fields, &owner);
            variants.push((variant.name.clone(), fields));
        }
        variants
    }

    /// Resolve each field's type. A borrow inside a field is `SFR-E0031`.
    fn resolve_fields(&mut self, decls: &[FieldDecl]) -> Fields {
        let mut fields: Fields = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        for field in decls {
            if !seen.insert(field.name.as_str()) {
                continue;
            }
            if field.ty.contains_ref() {
                self.ref_outside_param(field.span, &field.ty, "inside a struct or variant field");
            }
            let ty = self.resolve_type(&field.ty, field.span);
            fields.push((field.name.clone(), ty));
        }
        fields
    }

    /// A struct is buildable when all its fields are; an enum when some
    /// variant's fields all are. Arrays are always buildable (they may be
    /// empty). Anything left unbuildable is `SFR-E0042`.
    fn reject_unbuildable(&mut self, program: &Program) {
        let mut built: HashSet<String> = HashSet::new();
        loop {
            let before = built.len();
            for (name, fields) in &self.structs {
                if fields.iter().all(|(_, ty)| buildable(ty, &built)) {
                    built.insert(name.clone());
                }
            }
            for (name, variants) in &self.enums {
                let some = variants
                    .iter()
                    .any(|(_, fields)| fields.iter().all(|(_, ty)| buildable(ty, &built)));
                if some {
                    built.insert(name.clone());
                }
            }
            if built.len() == before {
                break;
            }
        }
        for item in &program.items {
            let (name, span, kind) = match item {
                Item::Struct(decl) => (&decl.name, decl.name_span, "struct"),
                Item::Enum(decl) => (&decl.name, decl.name_span, "enum"),
                _ => continue,
            };
            let declared = self.structs.contains_key(name) || self.enums.contains_key(name);
            if declared && !built.contains(name) {
                self.emit(
                    ErrorId::RecursiveStruct,
                    span,
                    format!("{kind} `{name}` contains itself, so no value of it can be built"),
                    Some("Put the inner value in an array, for example `kids: [Tree]`, or give the enum a variant that does not contain it, such as `Nil`.".into()),
                    None,
                    None,
                );
            }
        }
    }

    /// Type of `field` on a value of type `recv` (already a referent).
    /// A missing field, or a value that is not a struct, is `SFR-E0040`.
    pub(super) fn field_type(&mut self, recv: &Type, field: &str, span: Span) -> Type {
        let (struct_name, args) = match recv {
            Type::Error => return Type::Error,
            // `t.0` (v0.32).
            Type::Tuple(elems) => {
                return match field.parse::<usize>().ok().and_then(|i| elems.get(i)) {
                    Some(ty) => ty.clone(),
                    None => {
                        self.emit(
                            ErrorId::NoSuchField,
                            span,
                            format!("the tuple `{recv}` has no element `.{field}`"),
                            Some(format!(
                                "Its elements are `.0` to `.{}`.",
                                elems.len().saturating_sub(1)
                            )),
                            None,
                            Some(field.to_string()),
                        );
                        Type::Error
                    }
                };
            }
            Type::Struct(name, args) => (name, args),
            // A `dyn` (v0.56) has the methods of its traits, and no fields.
            Type::Dyn(traits) => {
                let methods = self.dyn_methods(traits);
                self.emit(
                    ErrorId::NoSuchField,
                    span,
                    format!("`{recv}` has no fields, so `.{field}` does not exist"),
                    Some(format!(
                        "A `{recv}` has only the methods of its traits: {}. Add a method that returns `{field}` to the trait, and call it.",
                        methods.join(", ")
                    )),
                    Some("struct".into()),
                    Some(recv.to_string()),
                );
                return Type::Error;
            }
            // `r.start`, `r.end`, and `r.step` (v0.58).
            Type::Range => {
                if RANGE_FIELDS.contains(&field) {
                    return Type::Int;
                }
                self.emit(
                    ErrorId::NoSuchField,
                    span,
                    format!("a range has no field `{field}`"),
                    Some("A range has `start`, `end`, and `step`, all `int`s. Its length is `len(r)`, and its numbers `to_array(r)`.".into()),
                    None,
                    Some(field.to_string()),
                );
                return Type::Error;
            }
            Type::Enum(name, _) => {
                self.emit(
                    ErrorId::NoSuchField,
                    span,
                    format!("an enum value has no fields to read; `.{field}` on `{name}` is not allowed"),
                    Some("Read a variant's fields with `match`, for example `match v { Variant(field) { ... } }`.".into()),
                    Some("struct".into()),
                    Some(name.clone()),
                );
                return Type::Error;
            }
            other => {
                self.emit(
                    ErrorId::NoSuchField,
                    span,
                    format!("type `{other}` has no fields, so `.{field}` does not exist"),
                    Some("Only struct values have fields. Index an array with `[i]`.".into()),
                    Some("struct".into()),
                    Some(other.to_string()),
                );
                return Type::Error;
            }
        };
        // The field's type, not a copy of every field (limits: copying
        // them all at each access was the square of a struct's size).
        let found = self.structs.get(struct_name).and_then(|fields| {
            fields
                .iter()
                .find(|(name, _)| name == field)
                .map(|(_, ty)| ty.clone())
        });
        match found {
            // A generic struct's field reads as its type with the value's
            // type arguments (v0.16).
            Some(ty) => substitute(&ty, &self.args_subst(struct_name, args)),
            None => {
                let names: Vec<String> = self
                    .structs
                    .get(struct_name)
                    .map(|fields| fields.iter().map(|(name, _)| name.clone()).collect())
                    .unwrap_or_default();
                self.emit(
                    ErrorId::NoSuchField,
                    span,
                    format!("struct `{struct_name}` has no field `{field}`"),
                    Some(format!("Its fields are: {}.", names.join(", "))),
                    None,
                    Some(field.to_string()),
                );
                Type::Error
            }
        }
    }

    /// The enum named by `expr` when it is a bare enum name that no local
    /// shadows, as in `Shape.Empty` or `Shape.Circle(...)`.
    pub(super) fn enum_path(&self, expr: &Expr) -> Option<String> {
        match expr {
            Expr::Name { name, .. }
                if self.enums.contains_key(name) && self.lookup(name).is_none() =>
            {
                Some(name.clone())
            }
            _ => None,
        }
    }

    /// Fields of `Enum.Variant`, or `SFR-E0040` when the enum has no such
    /// variant.
    fn variant_fields(&mut self, enum_name: &str, variant: &str, span: Span) -> Option<Fields> {
        let variants = self.enums.get(enum_name).cloned().unwrap_or_default();
        match variants.iter().find(|(name, _)| name == variant) {
            Some((_, fields)) => Some(fields.clone()),
            None => {
                let names: Vec<&str> = variants.iter().map(|(name, _)| name.as_str()).collect();
                self.emit(
                    ErrorId::NoSuchField,
                    span,
                    format!("enum `{enum_name}` has no variant `{variant}`"),
                    Some(format!("Its variants are: {}.", names.join(", "))),
                    None,
                    Some(variant.to_string()),
                );
                None
            }
        }
    }

    /// `Enum.Variant` without parentheses: only for a variant with no fields.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn synth_unit_variant(
        &mut self,
        enum_name: &str,
        recv_span: Span,
        variant: &str,
        span: Span,
        whole: Span,
        expected: Option<&Type>,
    ) -> Type {
        let Some(fields) = self.variant_fields(enum_name, variant, span) else {
            return Type::Error;
        };
        if !fields.is_empty() {
            // Where a function, or nothing in particular, is expected, a
            // variant with fields is the function that builds it (v0.65).
            let not_fn = matches!(
                expected.map(Type::referent),
                Some(ty) if !matches!(ty, Type::Fn(..) | Type::Error)
            );
            if !not_fn {
                return self.variant_value(
                    enum_name, recv_span, variant, &fields, span, whole, expected,
                );
            }
            let example = example_fields(&fields);
            self.emit(
                ErrorId::StructLiteral,
                span,
                format!("variant `{enum_name}.{variant}` has fields, so it needs them"),
                Some(format!(
                    "Write `{enum_name}.{variant}({example})`. Without its fields, `{enum_name}.{variant}` is the function that builds one, not a value of the enum."
                )),
                None,
                None,
            );
        }
        // No fields to learn type arguments from: they come from the
        // expected type, as in `x: Option[int] := Option.None` (v0.16).
        self.enum_type(
            enum_name,
            &format!("`{enum_name}.{variant}`"),
            expected,
            span,
        )
    }

    /// The type of a value of `enum_name` whose type arguments only the
    /// expected type can give.
    fn enum_type(
        &mut self,
        enum_name: &str,
        what: &str,
        expected: Option<&Type>,
        span: Span,
    ) -> Type {
        let params = self.type_params.get(enum_name).cloned().unwrap_or_default();
        if params.is_empty() {
            return Type::Enum(enum_name.to_string(), Vec::new());
        }
        match expected.map(Type::referent) {
            Some(Type::Enum(name, args)) if name == enum_name => {
                Type::Enum(name.clone(), args.clone())
            }
            _ => {
                self.cannot_infer(what, &params, span);
                Type::Error
            }
        }
    }

    /// `Enum.Variant(...)` written like a call: positional arguments, or `()`
    /// on a variant without fields.
    pub(super) fn positional_variant(
        &mut self,
        enum_name: &str,
        variant: &str,
        args: &[Expr],
        span: Span,
    ) -> Type {
        if let Some(fields) = self.variant_fields(enum_name, variant, span) {
            let fix = if fields.is_empty() {
                format!("`{enum_name}.{variant}` has no fields. Write it without parentheses.")
            } else {
                format!(
                    "Write `{enum_name}.{variant}({})`.",
                    example_fields(&fields)
                )
            };
            self.emit(
                ErrorId::StructLiteral,
                span,
                format!("variant `{enum_name}.{variant}` is built with named fields"),
                Some(fix),
                None,
                None,
            );
        }
        for arg in args {
            let _ = self.check_loose(arg);
        }
        Type::Error
    }

    /// `Name(field: value, ...)` for a struct, or `Enum.Variant(field: value,
    /// ...)`: every declared field named exactly once.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn synth_struct_literal(
        &mut self,
        enum_name: Option<&(String, Span)>,
        name: &str,
        name_span: Span,
        inits: &[FieldInit],
        base: Option<&Expr>,
        span: Span,
        expected: Option<&Type>,
    ) -> Type {
        // `len(..5)` parses as `..base` (v0.41); for a function it can only
        // be an open range, which is not a value (v0.58).
        if let (None, true, Some(base)) = (enum_name, inits.is_empty(), base) {
            let callable = self.lookup(name).is_some()
                || self.functions.contains_key(name)
                || Builtin::from_name(name).is_some();
            if callable && !self.structs.contains_key(name) {
                let bound = crate::pretty::expr_text(base);
                self.emit(
                    ErrorId::InvalidRange,
                    base.span(),
                    format!("an open range `..{bound}` is not a value"),
                    Some(format!("A range value has both ends, as in `0..{bound}`. An open range is only a `match` pattern, as in `..{bound} {{ ... }}`.")),
                    None,
                    None,
                );
                let _ = self.check_expr(base, None);
                return Type::Error;
            }
        }
        let target = match enum_name {
            Some((enum_name, enum_span)) => {
                self.variant_target(enum_name, *enum_span, name, name_span)
            }
            None => self.struct_target(name, name_span, span),
        };
        let Some((label, fields, ty)) = target else {
            for init in inits {
                let _ = self.check_loose(&init.value);
            }
            if let Some(base) = base {
                let _ = self.check_expr(base, None);
            }
            return Type::Error;
        };
        // Type arguments (v0.16): start from the expected type, then learn
        // the rest from the fields in the order written.
        let (type_name, is_enum) = match &ty {
            Type::Enum(name, _) => (name.clone(), true),
            Type::Struct(name, _) => (name.clone(), false),
            _ => return Type::Error,
        };
        let mut subst = match expected.map(Type::referent) {
            Some(Type::Struct(name, args) | Type::Enum(name, args)) if *name == type_name => {
                self.args_subst(&type_name, args)
            }
            _ => Subst::new(),
        };
        // Fields a literal may leave out: every one with `..base`, and those
        // with a default value (v0.41).
        let defaults = if is_enum {
            Vec::new()
        } else {
            self.defaults.get(&type_name).cloned().unwrap_or_default()
        };
        let optional: Vec<&str> = if base.is_some() {
            fields.iter().map(|(f, _)| f.as_str()).collect()
        } else {
            defaults.iter().map(|(f, _)| f.as_str()).collect()
        };
        // A closure's partly known result (v0.45) leaves the arguments it
        // does not know to the fields.
        subst.retain(|_, ty| !ty.contains_error());
        self.check_field_inits(&label, &fields, inits, span, &mut subst, &optional);
        let params = self
            .type_params
            .get(&type_name)
            .cloned()
            .unwrap_or_default();
        if let Some(base) = base {
            self.check_base(&label, &type_name, is_enum, &params, base, &mut subst);
            if is_enum {
                return Type::Error;
            }
        } else if !is_enum {
            self.fill_defaults(&label, enum_name, name, name_span, inits, &defaults, span);
        }
        let missing: Vec<String> = params
            .iter()
            .filter(|p| !subst.contains_key(*p))
            .cloned()
            .collect();
        if !missing.is_empty() {
            self.cannot_infer(&format!("`{label}`"), &missing, span);
            return Type::Error;
        }
        let args = params.iter().map(|p| subst[p].clone()).collect();
        if is_enum {
            Type::Enum(type_name, args)
        } else {
            Type::Struct(type_name, args)
        }
    }

    fn struct_target(
        &mut self,
        name: &str,
        name_span: Span,
        span: Span,
    ) -> Option<(String, Fields, Type)> {
        if let Some(binding) = self.lookup(name) {
            self.emit(
                ErrorId::StructLiteral,
                name_span,
                format!(
                    "`{name}` is a local of type `{}` here, so it cannot build a struct",
                    binding.ty
                ),
                Some(format!(
                    "Rename the local. It hides the struct `{name}` for the rest of its block."
                )),
                None,
                Some(binding.ty.to_string()),
            );
            return None;
        }
        if let Some(fields) = self.structs.get(name).cloned() {
            return Some((
                name.to_string(),
                fields,
                Type::Struct(name.to_string(), Vec::new()),
            ));
        }
        if self.functions.contains_key(name) {
            self.emit(
                ErrorId::StructLiteral,
                span,
                format!("named fields are only for structs and enum variants, and `{name}` is a function"),
                Some(format!(
                    "`{name}` is a function. Pass its arguments by position: `{name}(a, b)`."
                )),
                None,
                None,
            );
        } else {
            self.undefined(name, name_span);
        }
        None
    }

    fn variant_target(
        &mut self,
        enum_name: &str,
        enum_span: Span,
        variant: &str,
        variant_span: Span,
    ) -> Option<(String, Fields, Type)> {
        let probe = Expr::Name {
            name: enum_name.to_string(),
            span: enum_span,
        };
        if self.enum_path(&probe).is_none() {
            self.emit(
                ErrorId::StructLiteral,
                enum_span,
                format!("`{enum_name}.{variant}(...)` needs `{enum_name}` to be an enum"),
                Some("Named fields build a struct, `Name(field: value)`, or an enum variant, `Enum.Variant(field: value)`.".into()),
                None,
                None,
            );
            return None;
        }
        let fields = self.variant_fields(enum_name, variant, variant_span)?;
        Some((
            variant_key(enum_name, variant),
            fields,
            Type::Enum(enum_name.to_string(), Vec::new()),
        ))
    }

    fn check_field_inits(
        &mut self,
        label: &str,
        fields: &Fields,
        inits: &[FieldInit],
        span: Span,
        subst: &mut Subst,
        optional: &[&str],
    ) {
        let mut seen: Vec<&str> = Vec::new();
        // As for call arguments, a closure that needs a type parameter no
        // field before it has fixed waits for the others (v0.45).
        let mut waiting: Vec<(&Expr, Type)> = Vec::new();
        // v0.75: the types of the fields checked so far, for a type
        // parameter that gives way to a function value (see
        // `Checker::widening`).
        let mut checked: Vec<Type> = Vec::new();
        let fixed: std::collections::HashSet<String> = if std::mem::take(&mut self.hint_is_soft) {
            Default::default()
        } else {
            subst.keys().cloned().collect()
        };
        for init in inits {
            let declared = fields.iter().find(|(field, _)| *field == init.name);
            if seen.contains(&init.name.as_str()) {
                self.emit(
                    ErrorId::StructLiteral,
                    init.name_span,
                    format!("field `{}` is given twice", init.name),
                    Some("Name each field once.".into()),
                    None,
                    None,
                );
            } else if declared.is_none() {
                let names = fields.iter().map(|(f, _)| f.as_str()).collect::<Vec<_>>();
                let fix = if names.is_empty() {
                    format!("`{label}` has no fields. Write it without parentheses.")
                } else {
                    format!("Its fields are: {}.", names.join(", "))
                };
                self.emit(
                    ErrorId::StructLiteral,
                    init.name_span,
                    format!("`{label}` has no field `{}`", init.name),
                    Some(fix),
                    None,
                    None,
                );
            }
            seen.push(&init.name);
            match declared {
                Some((_, ty)) if self.lambda_waits(&init.value, ty, subst) => {
                    waiting.push((&init.value, ty.clone()));
                }
                Some((_, ty)) => {
                    let ty = ty.clone();
                    // v0.75: the place a diagnostic about currencies names.
                    self.place_hint = Some(super::currency::Place::new(
                        format!("field `{}` of `{label}`", init.name),
                        super::currency::Declared::Named(init.name.clone()),
                    ));
                    self.widening = Some(super::Widening {
                        earlier: checked.clone(),
                        fixed: fixed.clone(),
                    });
                    let _ = self.check_against(&init.value, &ty, subst);
                    self.widening = None;
                    self.place_hint = None;
                    checked.push(ty);
                }
                None => {
                    let _ = self.check_loose(&init.value);
                }
            }
        }
        self.check_waiting(waiting, subst);
        let missing: Vec<&str> = fields
            .iter()
            .map(|(field, _)| field.as_str())
            .filter(|field| !seen.contains(field) && !optional.contains(field))
            .collect();
        if !missing.is_empty() {
            self.emit(
                ErrorId::StructLiteral,
                span,
                format!("missing field(s) in `{label}`: {}", missing.join(", ")),
                Some("Give every field a value, declare a default in the struct (`field: type := value`), or take the rest from another value with `..base`.".into()),
                None,
                None,
            );
        }
    }

    /// `..base` (v0.41): a value of the same struct, whose type arguments
    /// must agree with those the written fields gave.
    fn check_base(
        &mut self,
        label: &str,
        type_name: &str,
        is_enum: bool,
        params: &[String],
        base: &Expr,
        subst: &mut Subst,
    ) {
        // Once the written fields fix every type argument, the base is
        // expected to be that struct, so `..panic("...")` (v0.35) has its type.
        let known: Option<Vec<Type>> = params.iter().map(|p| subst.get(p).cloned()).collect();
        let expected = known
            .filter(|args| !is_enum && !args.contains(&Type::Error))
            .map(|args| Type::Struct(type_name.to_string(), args));
        let base_ty = self.check_expr(base, expected.as_ref());
        if is_enum {
            self.emit(
                ErrorId::StructLiteral,
                base.span(),
                format!("`{label}` is a variant, and only a struct literal takes `..base`"),
                Some("Write every field of the variant.".into()),
                None,
                None,
            );
            return;
        }
        let args = match &base_ty {
            Type::Error => return,
            Type::Struct(name, args) if name == type_name => args.clone(),
            other => {
                self.type_mismatch_text(base.span(), label.to_string(), other.to_string());
                return;
            }
        };
        for (param, arg) in params.iter().zip(args) {
            match subst.get(param) {
                Some(known) if *known != arg && *known != Type::Error && arg != Type::Error => {
                    let known = known.clone();
                    self.emit(
                        ErrorId::TypeMismatch,
                        base.span(),
                        format!("`..base` has `{param}` = `{arg}`, but the fields written give `{known}`"),
                        Some("Use a base whose type arguments match the fields written.".into()),
                        Some(known.to_string()),
                        Some(arg.to_string()),
                    );
                }
                Some(_) => {}
                None => {
                    subst.insert(param.clone(), arg);
                }
            }
        }
    }

    /// A struct literal that leaves out fields with defaults (v0.41) stands
    /// for one with their default values written in. Inside a default value
    /// a literal must name every field, so that defaults never expand
    /// without end.
    #[allow(clippy::too_many_arguments)]
    fn fill_defaults(
        &mut self,
        label: &str,
        enum_name: Option<&(String, Span)>,
        name: &str,
        name_span: Span,
        inits: &[FieldInit],
        defaults: &[(String, Expr)],
        span: Span,
    ) {
        let left_out: Vec<&(String, Expr)> = defaults
            .iter()
            .filter(|(field, _)| !inits.iter().any(|i| i.name == *field))
            .collect();
        if left_out.is_empty() {
            return;
        }
        if self.in_default {
            self.emit(
                ErrorId::StructLiteral,
                span,
                format!("a struct literal inside a default value names every field, but this `{label}` leaves some out"),
                Some("Write every field here; defaults are not used inside another default.".into()),
                None,
                None,
            );
            return;
        }
        let mut fields = inits.to_vec();
        for (field, value) in left_out {
            fields.push(FieldInit {
                name: field.clone(),
                name_span,
                value: value.clone(),
            });
        }
        self.rewrites.insert(
            span,
            Expr::Struct {
                enum_name: enum_name.cloned(),
                name: name.to_string(),
                name_span,
                fields,
                base: None,
                span,
            },
        );
    }

    /// Check the default values of a struct's fields (v0.41): constant
    /// expressions of the field's type that do not mention a type parameter.
    pub(super) fn check_struct_defaults(&mut self, decl: &StructDecl) {
        let Some(fields) = self.structs.get(&decl.name).cloned() else {
            return;
        };
        for field in &decl.fields {
            let Some(default) = &field.default else {
                continue;
            };
            let ty = fields
                .iter()
                .find(|(name, _)| *name == field.name)
                .map(|(_, ty)| ty.clone())
                .unwrap_or(Type::Error);
            if !super::generics::vars_of(&ty).is_empty() {
                self.emit(
                    ErrorId::StructLiteral,
                    default.span(),
                    format!("field `{}` has type `{ty}`, which depends on a type parameter, so it cannot have a default", field.name),
                    Some("Give defaults only to fields whose type is the same for every use of the struct.".into()),
                    None,
                    None,
                );
                continue;
            }
            // The rule for a constant's value (v0.36), so a default may name
            // constants but not call anything, `panic` included.
            if let Some((at, why)) = self.default_problem(default) {
                self.emit(
                    ErrorId::StructLiteral,
                    at,
                    format!("the default of `{}` is not a constant: {why}", field.name),
                    Some("Build a default like a constant: from literals, constants, operators, and array, tuple, map, set, struct, or variant literals. Pass anything computed in the literal instead.".into()),
                    None,
                    None,
                );
                continue;
            }
            let outer = std::mem::replace(&mut self.in_default, true);
            let _ = self.check_expr(default, Some(&ty));
            self.in_default = outer;
        }
    }

    /// `Name(a, b)` where `Name` is a struct: fields must be named.
    pub(super) fn positional_struct(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
        expected: Option<&Type>,
    ) -> Type {
        let fields = self.structs.get(name).cloned().unwrap_or_default();
        // `Name()` for a struct whose every field has a default (v0.41).
        let defaulted = self.defaults.get(name).map_or(0, Vec::len);
        if args.is_empty() && !fields.is_empty() && defaulted == fields.len() {
            return self.synth_struct_literal(None, name, span, &[], None, span, expected);
        }
        self.emit(
            ErrorId::StructLiteral,
            span,
            format!("struct `{name}` is built with named fields"),
            Some(format!("Write `{name}({})`.", example_fields(&fields))),
            None,
            None,
        );
        for arg in args {
            let _ = self.check_loose(arg);
        }
        Type::Error
    }

    /// Check a `match`. Returns true when every arm returns and the arms
    /// cover every value (or there is an `else`).
    pub(super) fn check_match(
        &mut self,
        subject: &Expr,
        arms: &[MatchArm],
        else_arm: &Option<Block>,
        ret: Option<&Type>,
        mut value: Option<&mut ValueCx>,
    ) -> bool {
        let subject_ty = self.check_expr(subject, None);
        let (place, ty) = match subject_ty.referent() {
            ty @ Type::Enum(..) => (Place::TopEnum, ty.clone()),
            // Values (v0.27): literal arms, name arms, and guards.
            ty @ (Type::Int | Type::String | Type::Bool) => (Place::TopValue, ty.clone()),
            // Tuples (v0.37): tuple arms, name arms, and guards.
            ty @ Type::Tuple(_) => (Place::TopValue, ty.clone()),
            // Structs (v0.66): struct arms, name arms, and guards.
            ty @ Type::Struct(..) => (Place::TopValue, ty.clone()),
            Type::Error => (Place::TopValue, Type::Error),
            // A `dyn` (v0.56): its type is only known when the program runs.
            ty @ Type::Dyn(_) => {
                let ty = ty.clone();
                self.match_on_dyn(subject.span(), &ty);
                (Place::TopValue, Type::Error)
            }
            other => {
                self.emit(
                    ErrorId::MatchPattern,
                    subject.span(),
                    format!(
                        "`match` needs an enum, struct, `int`, `string`, `bool`, or tuple value, found `{other}`"
                    ),
                    Some("For other values, use `if` / `else if`.".into()),
                    Some("enum, struct, int, string, bool, or tuple".into()),
                    Some(other.to_string()),
                );
                (Place::TopValue, Type::Error)
            }
        };
        let ints = ty == Type::Int;
        // On an enum: variants with an arm that matches every value of them,
        // the shape of every unguarded alternative, and the variants each arm
        // names, for coverage (v0.31). On a value: the values matched so far,
        // and the first arm that matches every value. On a tuple (v0.37):
        // the shapes, and that first arm.
        let mut covered: HashSet<String> = HashSet::new();
        let mut rows: Vec<Shape> = Vec::new();
        let mut named: Vec<(bool, Vec<String>)> = Vec::new();
        let mut seen = Seen::default();
        let mut catch_all: Option<(String, Span)> = None;
        let mut all_return = true;
        // A pattern with an error of its own covers nothing, and what is
        // left uncovered because of it says nothing new (v0.81).
        let mut wrong_pattern = false;
        for arm in arms {
            if let Some((name, at)) = &catch_all {
                self.unreachable_arm(arm.span, name, *at);
            }
            let mut seeds = Vec::new();
            let known = self.diagnostics.len();
            let shape = self.check_pattern(&arm.pattern, &ty, place, &mut seeds);
            self.mistyped_fields(arm);
            wrong_pattern |= self.diagnostics.len() > known;
            // An or-pattern counts as each of its alternatives (v0.42), and
            // one may repeat what an earlier one matched.
            let guarded = arm.guard.is_some();
            let alts = arm.pattern.alternatives();
            // What the arm adds counts for later arms only when it has no
            // guard; only then is it added in place, without a copy
            // (limits: a copy per arm made a `match` of 110,000 arms take
            // minutes to check).
            let (mut arm_covered, mut arm_seen) = if guarded {
                (covered.clone(), seen.clone())
            } else {
                (std::mem::take(&mut covered), std::mem::take(&mut seen))
            };
            let mut variants = Vec::new();
            for (alt, shape) in alts.iter().zip(shape.alternatives()) {
                match &shape {
                    Shape::Variant(variant, fields) => {
                        if arm_covered.contains(variant) {
                            self.emit(
                                ErrorId::MatchPattern,
                                alt.span(),
                                format!("variant `{variant}` already has an arm in this `match` that matches all of it"),
                                Some("Remove this pattern, or move it above the other one; only the first one could ever run.".into()),
                                None,
                                None,
                            );
                        }
                        if fields.iter().all(|(_, s)| s.irrefutable()) {
                            arm_covered.insert(variant.clone());
                        }
                        variants.push(variant.clone());
                    }
                    shape if shape.irrefutable() && !guarded && catch_all.is_none() => {
                        let text = crate::pretty::pattern_text(&arm.pattern);
                        catch_all = Some((text, arm.span));
                    }
                    other => match arm_seen.already(other, ints) {
                        Some(true) => self.emit(
                            ErrorId::MatchPattern,
                            alt.span(),
                            format!("`{}` already has an arm in this `match`", crate::pretty::pattern_text(alt)),
                            Some("Remove the second arm; only the first one could ever run. To split a value by a condition, give the first arm a guard.".into()),
                            None,
                            None,
                        ),
                        Some(false) => self.emit(
                            ErrorId::MatchPattern,
                            alt.span(),
                            format!("`{}` never matches: earlier patterns in this `match` already match every value of it", crate::pretty::pattern_text(alt)),
                            Some("Remove this pattern, or move it above the patterns that cover it.".into()),
                            None,
                            None,
                        ),
                        None => arm_seen.add(other, ints),
                    },
                }
                if !guarded {
                    rows.push(shape);
                }
            }
            named.push((guarded, variants));
            // A guarded arm may not run, so it covers nothing (v0.27).
            if !guarded {
                covered = arm_covered;
                seen = arm_seen;
            }
            self.arm_guard = arm.guard.clone();
            all_return &= self.check_branch(&arm.body, ret, seeds, value.as_deref_mut());
        }
        if let Some(block) = else_arm {
            if let Some((name, at)) = &catch_all {
                self.unreachable_arm(block.span, name, *at);
            }
            all_return &= self.check_branch(block, ret, Vec::new(), value);
        }
        if wrong_pattern && ty != Type::Error {
            return all_return;
        }
        if else_arm.is_some() || ty == Type::Error {
            return all_return && ty != Type::Error;
        }
        match &ty {
            Type::Enum(enum_name, _) => {
                let enum_name = enum_name.clone();
                if !self.match_covers_enum(subject, &subject_ty, &enum_name, &rows, &named) {
                    return false;
                }
            }
            // Tuples (v0.37): arms may cover them together, element by
            // element; the error names one value that none matches.
            // Structs (v0.66) the same way, field by field.
            whole @ (Type::Tuple(_) | Type::Struct(..)) if catch_all.is_none() => {
                let refs: Vec<&Shape> = rows.iter().collect();
                let missing = self.missing(&refs, whole);
                if self.match_too_large(subject.span()) {
                    return false;
                }
                if let Some(missing) = missing {
                    let every = match whole {
                        Type::Struct(name, _) => {
                            let fields = self
                                .structs
                                .get(name)
                                .map(|fs| {
                                    fs.iter()
                                        .map(|(f, _)| f.as_str())
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                })
                                .unwrap_or_default();
                            format!(
                                "an arm that binds every field, such as `{}({fields})`",
                                crate::ast::declared_name(name)
                            )
                        }
                        _ => format!(
                            "an arm that binds every element, such as `({})`",
                            tuple_names(whole)
                        ),
                    };
                    self.emit(
                        ErrorId::MatchNotExhaustive,
                        subject.span(),
                        format!("`match` on `{whole}` does not cover: {missing}"),
                        Some(format!("Add an arm for `{missing}`, {every}, or an `else {{ ... }}` arm at the end.")),
                        None,
                        Some(missing.clone()),
                    );
                    // Labelled `missing case:` (v0.64); `actual_type` keeps
                    // it for JSON consumers.
                    if let Some(diag) = self.diagnostics.last_mut() {
                        if diag.id == ErrorId::MatchNotExhaustive.code() {
                            diag.missing_case = Some(missing);
                        }
                    }
                    return false;
                }
            }
            Type::Tuple(_) | Type::Struct(..) => {}
            scalar => {
                let both_bools = *scalar == Type::Bool && seen.has("true") && seen.has("false");
                if catch_all.is_none() && !both_bools {
                    let fix = if *scalar == Type::Bool {
                        "Add arms for both `true` and `false` without guards, or an `else { ... }` arm at the end."
                    } else {
                        "Add an `else { ... }` arm at the end, or a name arm without a guard, such as `n { ... }`. Literals and ranges never cover every value, even when together they span all of them."
                    };
                    self.emit(
                        ErrorId::MatchNotExhaustive,
                        subject.span(),
                        format!("`match` on `{scalar}` does not cover every value"),
                        Some(fix.into()),
                        None,
                        None,
                    );
                    return false;
                }
            }
        }
        all_return
    }

    /// Report the variants of `enum_name` that unguarded arms of a `match`
    /// without `else` leave out (`SFR-E0044`). True when there are none.
    fn match_covers_enum(
        &mut self,
        subject: &Expr,
        subject_ty: &Type,
        enum_name: &str,
        rows: &[Shape],
        named: &[(bool, Vec<String>)],
    ) -> bool {
        let order = self.enums.get(enum_name).cloned().unwrap_or_default();
        // The arms of each variant, found once (limits: looking through
        // every arm for every variant was the square of an enum's size),
        // with the arms that match any variant in each.
        let mut by_variant: HashMap<&str, Vec<&Shape>> = HashMap::new();
        let mut any: Vec<&Shape> = Vec::new();
        for row in rows {
            for alt in row.flatten() {
                match alt {
                    Shape::Variant(v, _) => {
                        let arms = by_variant.entry(v.as_str()).or_default();
                        if !arms.last().is_some_and(|last| std::ptr::eq(*last, row)) {
                            arms.push(row);
                        }
                    }
                    Shape::Any if !any.last().is_some_and(|last| std::ptr::eq(*last, row)) => {
                        any.push(row);
                    }
                    _ => {}
                }
            }
        }
        let missing: Vec<&str> = order
            .iter()
            .map(|(name, _)| name.as_str())
            .filter(|name| {
                let mut arms = by_variant.get(name).cloned().unwrap_or_default();
                arms.extend(any.iter().copied());
                !self.covers_variant(&arms, subject_ty, name)
            })
            .collect();
        if self.match_too_large(subject.span()) {
            return false;
        }
        if missing.is_empty() {
            return true;
        }
        let names = |guarded: bool, v: &str| {
            named
                .iter()
                .any(|(g, vs)| *g == guarded && vs.iter().any(|n| n == v))
        };
        // A variant whose only arms have guards may still fall through.
        let guarded: Vec<&str> = missing.iter().copied().filter(|v| names(true, v)).collect();
        // Arms whose nested patterns only cover part of a variant (v0.31).
        let partial: Vec<&str> = missing
            .iter()
            .copied()
            .filter(|v| names(false, v))
            .collect();
        let fix = if !partial.is_empty() {
            format!(
                "The arms for {} match only some of its values. Add an arm that matches the rest, such as `{}(...)` with names for its fields, or an `else {{ ... }}` arm at the end.",
                partial.iter().map(|v| format!("`{v}`")).collect::<Vec<_>>().join(", "),
                partial[0]
            )
        } else if guarded.is_empty() {
            "Add an arm for each missing variant, or an `else { ... }` arm at the end.".to_string()
        } else {
            format!(
                "{} only has arms with guards, which may not run. Add an arm for it without a guard, or an `else {{ ... }}` arm at the end.",
                guarded.iter().map(|v| format!("`{v}`")).collect::<Vec<_>>().join(", ")
            )
        };
        self.emit(
            ErrorId::MatchNotExhaustive,
            subject.span(),
            format!(
                "`match` on `{enum_name}` does not cover: {}",
                missing.join(", ")
            ),
            Some(fix),
            None,
            Some(missing.join(", ")),
        );
        false
    }

    fn unreachable_arm(&mut self, span: Span, name: &str, at: Span) {
        let line = crate::sources::local_line(at.start.line);
        self.emit(
            ErrorId::MatchPattern,
            span,
            format!(
                "this arm never runs: the arm `{name}` on line {line} matches every value first"
            ),
            Some(format!(
                "Move this arm above `{name}`, give `{name}` a guard, or remove this arm."
            )),
            None,
            None,
        );
    }
}

fn buildable(ty: &Type, built: &HashSet<String>) -> bool {
    match ty {
        Type::Struct(name, _) | Type::Enum(name, _) => built.contains(name),
        // A tuple holds its elements directly (v0.32).
        Type::Tuple(elems) => elems.iter().all(|t| buildable(t, built)),
        _ => true,
    }
}

fn example_fields(fields: &Fields) -> String {
    fields
        .iter()
        .map(|(field, _)| format!("{field}: ..."))
        .collect::<Vec<_>>()
        .join(", ")
}
