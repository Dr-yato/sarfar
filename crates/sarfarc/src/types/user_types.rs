//! User-declared types: structs (v0.12) and enums with `match` (v0.13).
//!
//! Registration resolves every written type name, rejects types no value can
//! ever have (`SFR-E0042`), and the checks below type field reads, struct and
//! variant literals, and `match` statements.

use std::collections::{HashMap, HashSet};

use super::generics::{substitute, Subst};
use super::values::ValueCx;
use super::{Checker, Seed};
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
            if name == "Map" || name == "Set" {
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
                    let known: Vec<String> = self.enums[&decl.name]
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
        for field in decls {
            if fields.iter().any(|(name, _)| *name == field.name) {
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
        for variant in &decl.variants {
            if variants.iter().any(|(name, _)| *name == variant.name) {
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
        for field in decls {
            if fields.iter().any(|(name, _)| *name == field.name) {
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
        let fields = self.structs.get(struct_name).cloned().unwrap_or_default();
        match fields.iter().find(|(name, _)| name == field) {
            // A generic struct's field reads as its type with the value's
            // type arguments (v0.16).
            Some((_, ty)) => substitute(ty, &self.args_subst(struct_name, args)),
            None => {
                let names: Vec<&str> = fields.iter().map(|(name, _)| name.as_str()).collect();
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
    pub(super) fn synth_unit_variant(
        &mut self,
        enum_name: &str,
        variant: &str,
        span: Span,
        expected: Option<&Type>,
    ) -> Type {
        let Some(fields) = self.variant_fields(enum_name, variant, span) else {
            return Type::Error;
        };
        if !fields.is_empty() {
            let example = example_fields(&fields);
            self.emit(
                ErrorId::StructLiteral,
                span,
                format!("variant `{enum_name}.{variant}` has fields, so it needs them"),
                Some(format!("Write `{enum_name}.{variant}({example})`.")),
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
            let _ = self.check_expr(arg, None);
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
        let target = match enum_name {
            Some((enum_name, enum_span)) => {
                self.variant_target(enum_name, *enum_span, name, name_span)
            }
            None => self.struct_target(name, name_span, span),
        };
        let Some((label, fields, ty)) = target else {
            for init in inits {
                let _ = self.check_expr(&init.value, None);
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
                Some((_, ty)) => {
                    let ty = ty.clone();
                    let _ = self.check_against(&init.value, &ty, subst);
                }
                None => {
                    let _ = self.check_expr(&init.value, None);
                }
            }
        }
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
            let _ = self.check_expr(arg, None);
        }
        Type::Error
    }

    /// Check a `match`. Returns true when every arm returns and the arms
    /// cover every variant (or there is an `else`).
    pub(super) fn check_match(
        &mut self,
        subject: &Expr,
        arms: &[MatchArm],
        else_arm: &Option<Block>,
        ret: Option<&Type>,
        mut value: Option<&mut ValueCx>,
    ) -> bool {
        let subject_ty = self.check_expr(subject, None);
        let (enum_name, args) = match subject_ty.referent() {
            Type::Enum(name, args) => (Some(name.clone()), args.clone()),
            // Values (v0.27): literal arms, name arms, and guards.
            scalar @ (Type::Int | Type::String | Type::Bool) => {
                let scalar = scalar.clone();
                return self.check_value_match(subject, &scalar, arms, else_arm, ret, value);
            }
            // Tuples (v0.37): tuple arms, name arms, and guards.
            tuple @ Type::Tuple(_) => {
                let tuple = tuple.clone();
                return self.check_tuple_match(subject, &tuple, arms, else_arm, ret, value);
            }
            Type::Error => (None, Vec::new()),
            other => {
                self.emit(
                    ErrorId::MatchPattern,
                    subject.span(),
                    format!(
                        "`match` needs an enum, `int`, `string`, `bool`, or tuple value, found `{other}`"
                    ),
                    Some("For other values, use `if` / `else if`.".into()),
                    Some("enum, int, string, bool, or tuple".into()),
                    Some(other.to_string()),
                );
                (None, Vec::new())
            }
        };
        // Bindings get the field types with the subject's type arguments.
        let subst = enum_name
            .as_ref()
            .map(|name| self.args_subst(name, &args))
            .unwrap_or_default();
        let variants: HashMap<String, Fields> = enum_name
            .as_ref()
            .and_then(|name| self.enums.get(name).cloned())
            .unwrap_or_default()
            .into_iter()
            .map(|(variant, fields)| {
                let fields = fields
                    .into_iter()
                    .map(|(field, ty)| (field, substitute(&ty, &subst)))
                    .collect();
                (variant, fields)
            })
            .collect();
        // Variants with an arm that matches every value of them, and the
        // shape of every unguarded arm, for coverage (v0.31).
        let mut covered: Vec<&str> = Vec::new();
        let mut rows: Vec<super::patterns::Shape> = Vec::new();
        let mut all_return = true;
        for arm in arms {
            let seeds = match &arm.literal {
                // `(a, b) { ... }` on an enum (v0.37).
                None if arm.tuple.is_some() => {
                    if let Some(name) = &enum_name {
                        self.emit(
                            ErrorId::MatchPattern,
                            arm.variant_span,
                            format!("a `match` on `{name}` takes variants, not tuple patterns"),
                            Some("Name a variant, such as `Some(value: (a, b)) { ... }`; tuple patterns match tuples.".into()),
                            Some("variant".into()),
                            None,
                        );
                    }
                    error_seeds(&arm.bindings)
                }
                Some(literal) => {
                    if let Some(name) = &enum_name {
                        self.emit(
                            ErrorId::MatchPattern,
                            literal.span(),
                            format!("a `match` on `{name}` takes variants, not values"),
                            Some("Name a variant, such as `Some(value) { ... }`. Compare values in a guard: `Some(value) if value == 1 { ... }`.".into()),
                            Some("variant".into()),
                            None,
                        );
                    }
                    Vec::new()
                }
                None => {
                    let (seeds, shape) =
                        self.arm_seeds(enum_name.as_deref(), &variants, arm, &covered);
                    // A guarded arm may not run, so it covers nothing (v0.27).
                    if arm.guard.is_none() {
                        if let super::patterns::Shape::Variant(_, fields) = &shape {
                            if fields.iter().all(|(_, s)| s.irrefutable()) {
                                covered.push(&arm.variant);
                            }
                        }
                        rows.push(shape);
                    }
                    seeds
                }
            };
            self.arm_guard = arm.guard.clone();
            all_return &= self.check_branch(&arm.body, ret, seeds, value.as_deref_mut());
        }
        if let Some(block) = else_arm {
            all_return &= self.check_branch(block, ret, Vec::new(), value);
        }
        let Some(enum_name) = enum_name else {
            return false;
        };
        let order = self.enums.get(&enum_name).cloned().unwrap_or_default();
        let row_refs: Vec<&super::patterns::Shape> = rows.iter().collect();
        let missing: Vec<&str> = order
            .iter()
            .map(|(name, _)| name.as_str())
            .filter(|name| !self.covers_variant(&row_refs, &subject_ty, name))
            .collect();
        if else_arm.is_none() && !missing.is_empty() {
            // A variant whose only arms have guards may still fall through.
            let guarded: Vec<&str> = missing
                .iter()
                .copied()
                .filter(|v| arms.iter().any(|a| a.guard.is_some() && a.variant == *v))
                .collect();
            // Arms whose nested patterns only cover part of a variant (v0.31).
            let partial: Vec<&str> = missing
                .iter()
                .copied()
                .filter(|v| arms.iter().any(|a| a.guard.is_none() && a.variant == *v))
                .collect();
            let fix = if !partial.is_empty() {
                format!(
                    "The arms for {} match only some of its values. Add an arm that matches the rest, such as `{}(...)` with names for its fields, or an `else {{ ... }}` arm at the end.",
                    partial.iter().map(|v| format!("`{v}`")).collect::<Vec<_>>().join(", "),
                    partial[0]
                )
            } else if guarded.is_empty() {
                "Add an arm for each missing variant, or an `else { ... }` arm at the end."
                    .to_string()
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
            return false;
        }
        all_return
    }

    /// A `match` on an `int`, `string`, or `bool` (v0.27). Arms are literals
    /// of that type, or a name that binds the value; any arm may have a
    /// guard. It is exhaustive with an `else`, a name arm without a guard,
    /// or, for a `bool`, unguarded `true` and `false` arms.
    fn check_value_match(
        &mut self,
        subject: &Expr,
        scalar: &Type,
        arms: &[MatchArm],
        else_arm: &Option<Block>,
        ret: Option<&Type>,
        mut value: Option<&mut ValueCx>,
    ) -> bool {
        let mut seen: Vec<String> = Vec::new();
        let mut catch_all: Option<(String, Span)> = None;
        let mut all_return = true;
        for arm in arms {
            if let Some((name, at)) = &catch_all {
                self.unreachable_arm(arm.span, name, *at);
            }
            let mut seeds = Vec::new();
            if let Some(literal) = &arm.literal {
                let _ = self.check_expr(literal, Some(scalar));
                if let Some(key) = literal_key(literal) {
                    if seen.contains(&key) {
                        self.emit(
                            ErrorId::MatchPattern,
                            literal.span(),
                            format!("`{}` already has an arm in this `match`", crate::pretty::expr_text(literal)),
                            Some("Remove the second arm; only the first one could ever run. To split a value by a condition, give the first arm a guard.".into()),
                            None,
                            None,
                        );
                    } else if arm.guard.is_none() {
                        seen.push(key);
                    }
                }
            } else if arm.tuple.is_some() {
                // `(a, b) { ... }` on a value (v0.37).
                self.emit(
                    ErrorId::MatchPattern,
                    arm.variant_span,
                    format!("a `match` on `{scalar}` takes values, not tuple patterns"),
                    Some(format!("Write a value such as `0`, a name that binds the `{scalar}`, such as `n`, or `else`.")),
                    None,
                    None,
                );
                seeds = error_seeds(&arm.bindings);
            } else if !arm.bindings.is_empty() {
                self.emit(
                    ErrorId::MatchPattern,
                    arm.variant_span,
                    format!("a `match` on `{scalar}` has no variants to take fields from"),
                    Some(format!("Write a value such as `0`, a name that binds the `{scalar}`, such as `n`, or `else`.")),
                    None,
                    Some(arm.variant.clone()),
                );
            } else {
                // `n { ... }`: the value itself, as an immutable copy. `_`
                // matches it too, but binds nothing (v0.37).
                if arm.variant != "_" {
                    self.types_by_span.insert(arm.variant_span, scalar.clone());
                    seeds.push(seed(&arm.variant, scalar.clone(), arm.variant_span));
                }
                if arm.guard.is_none() {
                    catch_all = Some((arm.variant.clone(), arm.span));
                }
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
        let both_bools = *scalar == Type::Bool
            && seen.iter().any(|k| k == "true")
            && seen.iter().any(|k| k == "false");
        if else_arm.is_none() && catch_all.is_none() && !both_bools {
            let fix = if *scalar == Type::Bool {
                "Add arms for both `true` and `false` without guards, or an `else { ... }` arm at the end."
            } else {
                "Add an `else { ... }` arm at the end, or a name arm without a guard, such as `n { ... }`."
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
        all_return
    }

    pub(super) fn unreachable_arm(&mut self, span: Span, name: &str, at: Span) {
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

    /// Validate one arm's variant and bindings. Returns the locals it binds
    /// and the shape of its pattern, for coverage.
    fn arm_seeds(
        &mut self,
        enum_name: Option<&str>,
        variants: &HashMap<String, Fields>,
        arm: &MatchArm,
        covered: &[&str],
    ) -> (Vec<Seed>, super::patterns::Shape) {
        use super::patterns::Shape;
        let Some(enum_name) = enum_name else {
            return (error_seeds(&arm.bindings), Shape::Bad);
        };
        let Some(fields) = variants.get(&arm.variant) else {
            let mut names: Vec<&str> = variants.keys().map(String::as_str).collect();
            names.sort_unstable();
            self.emit(
                ErrorId::MatchPattern,
                arm.variant_span,
                format!("enum `{enum_name}` has no variant `{}`", arm.variant),
                Some(if arm.variant == "_" {
                    "To match every variant without an arm, end the `match` with `else { ... }`."
                        .to_string()
                } else {
                    format!("Its variants are: {}.", names.join(", "))
                }),
                None,
                Some(arm.variant.clone()),
            );
            return (error_seeds(&arm.bindings), Shape::Bad);
        };
        if covered.contains(&arm.variant.as_str()) {
            self.emit(
                ErrorId::MatchPattern,
                arm.variant_span,
                format!(
                    "variant `{}` already has an arm in this `match` that matches all of it",
                    arm.variant
                ),
                Some("Remove this arm, or move it above the other one; only the first one could ever run.".into()),
                None,
                None,
            );
        }
        let fields = fields.clone();
        let mut seeds = Vec::new();
        let shapes = self.check_field_patterns(&arm.variant, &fields, &arm.bindings, &mut seeds);
        (seeds, Shape::Variant(arm.variant.clone(), shapes))
    }
}

fn seed(name: &str, ty: Type, span: Span) -> Seed {
    Seed {
        name: name.to_string(),
        ty,
        mutable: false,
        span,
    }
}

/// Every name a pattern that did not check binds, typed as an error so its
/// uses report nothing more.
fn error_seeds(bindings: &[PatBinding]) -> Vec<Seed> {
    pattern_binds(bindings)
        .into_iter()
        .map(|(name, span)| seed(name, Type::Error, span))
        .collect()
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

/// A literal pattern's value as text, to find a value listed twice. `None`
/// for a pattern that failed to parse.
fn literal_key(literal: &Expr) -> Option<String> {
    match literal {
        Expr::Int { value, .. } => Some(value.to_string()),
        Expr::Unary {
            op: UnaryOp::Neg,
            expr,
            ..
        } => match expr.as_ref() {
            Expr::Int { value, .. } => Some(format!("-{value}")),
            _ => None,
        },
        Expr::Bool { value, .. } => Some(value.to_string()),
        Expr::Str { parts, .. } => {
            let mut text = String::from("\"");
            for part in parts {
                if let StrPart::Text(t) = part {
                    text.push_str(t);
                }
            }
            Some(text)
        }
        _ => None,
    }
}
