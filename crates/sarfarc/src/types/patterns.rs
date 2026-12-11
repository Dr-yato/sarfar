//! Nested patterns (v0.31): checking `field: pattern` inside a `match` arm,
//! and deciding whether a set of arms covers every value.
//!
//! After `field:` comes a literal, `Name(...)` (a variant of the field's
//! enum, or its struct), or a name. A name binds the field, unless the
//! field's enum has a unit variant of that name: then it is that variant,
//! recorded in `unit_patterns` so later passes see `Pattern::Fields`.
//!
//! Coverage is checked on [`Shape`]s, a summary of each arm's pattern. A
//! set of patterns covers a type when one of them matches anything, or the
//! type is an enum and every variant is covered by the patterns for it, or
//! a `bool` and both values appear. For a variant's fields it looks at one
//! refutable field at a time; arms that only cover together through two
//! fields at once need an `else`.

use super::generics::substitute;
use super::user_types::Fields;
use super::{Checker, Seed};
use crate::ast::*;
use crate::diagnostics::ErrorId;

/// What one pattern matches, for coverage.
#[derive(Debug, Clone)]
pub(super) enum Shape {
    /// Anything: a binding, or a field left out.
    Any,
    /// One value of an `int`, `string`, or `bool`, as text.
    Lit(String),
    /// One variant, with its field patterns.
    Variant(String, Vec<(String, Shape)>),
    /// A struct, with its field patterns.
    Struct(Vec<(String, Shape)>),
    /// A pattern with an error; covers nothing.
    Bad,
}

impl Shape {
    /// Matches every value of its type.
    pub(super) fn irrefutable(&self) -> bool {
        match self {
            Shape::Any => true,
            Shape::Struct(fields) => fields.iter().all(|(_, s)| s.irrefutable()),
            _ => false,
        }
    }
}

impl Checker {
    /// Check the field patterns of a variant or struct whose fields (with
    /// type arguments substituted) are `fields`. Pushes the locals they bind
    /// onto `seeds` and returns their shapes.
    pub(super) fn check_field_patterns(
        &mut self,
        owner: &str,
        fields: &Fields,
        bindings: &[PatBinding],
        seeds: &mut Vec<Seed>,
    ) -> Vec<(String, Shape)> {
        let mut shapes = Vec::new();
        for binding in bindings {
            let ty = match fields.iter().find(|(name, _)| *name == binding.field) {
                Some((_, ty)) => ty.clone(),
                None => {
                    let names: Vec<&str> = fields.iter().map(|(name, _)| name.as_str()).collect();
                    let fix = if names.is_empty() {
                        format!("`{owner}` has no fields. Write the pattern as `{owner}`.")
                    } else {
                        format!(
                            "Its fields are: {}. Rename with `field: name`.",
                            names.join(", ")
                        )
                    };
                    self.emit(
                        ErrorId::MatchPattern,
                        binding.field_span,
                        format!("`{owner}` has no field `{}`", binding.field),
                        Some(fix),
                        None,
                        Some(binding.field.clone()),
                    );
                    Type::Error
                }
            };
            let shape = match &binding.sub {
                Some(pattern) => self.check_sub_pattern(pattern, &ty, seeds),
                None if binding.name_span != binding.field_span
                    && self.unit_variant(&ty, &binding.name) =>
                {
                    // `value: None`: the variant, not a new name.
                    self.unit_patterns.insert(binding.name_span);
                    self.types_by_span.insert(binding.name_span, ty.clone());
                    Shape::Variant(binding.name.clone(), Vec::new())
                }
                None => {
                    // The move checker reads binding types from here.
                    self.types_by_span.insert(binding.name_span, ty.clone());
                    seeds.push(Seed {
                        name: binding.name.clone(),
                        ty,
                        mutable: false,
                        span: binding.name_span,
                    });
                    Shape::Any
                }
            };
            shapes.push((binding.field.clone(), shape));
        }
        shapes
    }

    /// True when `ty` is an enum with a variant `name` that has no fields.
    fn unit_variant(&self, ty: &Type, name: &str) -> bool {
        match ty.referent() {
            Type::Enum(enum_name, _) => self.enums.get(enum_name).is_some_and(|variants| {
                variants
                    .iter()
                    .any(|(variant, fields)| variant == name && fields.is_empty())
            }),
            _ => false,
        }
    }

    /// The fields of the variant `variant` of enum type `ty`, with its type
    /// arguments substituted.
    fn pattern_variant_fields(&self, ty: &Type, variant: &str) -> Option<Fields> {
        let Type::Enum(name, args) = ty.referent() else {
            return None;
        };
        let subst = self.args_subst(name, args);
        let (_, fields) = self.enums.get(name)?.iter().find(|(v, _)| v == variant)?;
        Some(
            fields
                .iter()
                .map(|(field, ty)| (field.clone(), substitute(ty, &subst)))
                .collect(),
        )
    }

    fn pattern_struct_fields(&self, ty: &Type) -> Option<(String, Fields)> {
        let Type::Struct(name, args) = ty.referent() else {
            return None;
        };
        let subst = self.args_subst(name, args);
        let fields = self.structs.get(name)?;
        Some((
            name.clone(),
            fields
                .iter()
                .map(|(field, ty)| (field.clone(), substitute(ty, &subst)))
                .collect(),
        ))
    }

    fn check_sub_pattern(&mut self, pattern: &Pattern, ty: &Type, seeds: &mut Vec<Seed>) -> Shape {
        match pattern {
            Pattern::Literal(literal) => {
                let ty = ty.referent().clone();
                if !matches!(ty, Type::Int | Type::String | Type::Bool | Type::Error) {
                    self.emit(
                        ErrorId::MatchPattern,
                        literal.span(),
                        format!("a field of type `{ty}` cannot be matched against a value"),
                        Some("Literal patterns are `int`s, `string`s, and `bool`s. Bind the field and compare it in a guard.".into()),
                        Some(ty.to_string()),
                        None,
                    );
                    return Shape::Bad;
                }
                if self.check_expr(literal, Some(&ty)) == Type::Error {
                    return Shape::Bad;
                }
                literal_text(literal).map_or(Shape::Bad, Shape::Lit)
            }
            Pattern::Fields { name, span, fields } => {
                if *ty == Type::Error {
                    return Shape::Bad;
                }
                self.types_by_span.insert(*span, ty.referent().clone());
                if let Some(variant_fields) = self.pattern_variant_fields(ty, name) {
                    let shapes = self.check_field_patterns(name, &variant_fields, fields, seeds);
                    return Shape::Variant(name.clone(), shapes);
                }
                if let Some((struct_name, struct_fields)) = self.pattern_struct_fields(ty) {
                    if struct_name == *name {
                        let shapes = self.check_field_patterns(name, &struct_fields, fields, seeds);
                        return Shape::Struct(shapes);
                    }
                }
                let what = match ty.referent() {
                    Type::Enum(enum_name, _) => {
                        format!("enum `{enum_name}` has no variant `{name}`")
                    }
                    other => format!(
                        "a field of type `{other}` does not match the pattern `{name}(...)`"
                    ),
                };
                self.emit(
                    ErrorId::MatchPattern,
                    *span,
                    what,
                    Some("Use a variant of the field's enum, or its struct's name, or bind the field with a name.".into()),
                    Some(ty.to_string()),
                    Some(name.clone()),
                );
                Shape::Bad
            }
        }
    }

    /// Whether `pats` together match every value of `ty`.
    pub(super) fn covers(&self, pats: &[&Shape], ty: &Type) -> bool {
        if pats.iter().any(|p| p.irrefutable()) {
            return true;
        }
        match ty.referent() {
            Type::Bool => {
                let has = |v: &str| pats.iter().any(|p| matches!(p, Shape::Lit(t) if t == v));
                has("true") && has("false")
            }
            Type::Enum(name, _) => {
                let variants: Vec<String> = self
                    .enums
                    .get(name)
                    .map(|vs| vs.iter().map(|(v, _)| v.clone()).collect())
                    .unwrap_or_default();
                variants
                    .iter()
                    .all(|variant| self.covers_variant(pats, ty, variant))
            }
            Type::Struct(..) => {
                let rows: Vec<&[(String, Shape)]> = pats
                    .iter()
                    .filter_map(|p| match p {
                        Shape::Struct(fields) => Some(fields.as_slice()),
                        _ => None,
                    })
                    .collect();
                let fields = self
                    .pattern_struct_fields(ty)
                    .map(|(_, f)| f)
                    .unwrap_or_default();
                self.covers_fields(&rows, &fields)
            }
            _ => false,
        }
    }

    /// Whether the patterns for `variant` among `pats` cover all its values.
    pub(super) fn covers_variant(&self, pats: &[&Shape], ty: &Type, variant: &str) -> bool {
        let rows: Vec<&[(String, Shape)]> = pats
            .iter()
            .filter_map(|p| match p {
                Shape::Variant(v, fields) if v == variant => Some(fields.as_slice()),
                _ => None,
            })
            .collect();
        let fields = self.pattern_variant_fields(ty, variant).unwrap_or_default();
        self.covers_fields(&rows, &fields)
    }

    /// Rows of field patterns cover a set of fields when one row matches
    /// anything, or, for some field, the rows that match anything in every
    /// other field cover that field's type.
    fn covers_fields(&self, rows: &[&[(String, Shape)]], fields: &Fields) -> bool {
        if rows.is_empty() {
            return false;
        }
        let at = |row: &[(String, Shape)], field: &str| -> Shape {
            row.iter()
                .find(|(name, _)| name == field)
                .map_or(Shape::Any, |(_, s)| s.clone())
        };
        let free_except = |row: &[(String, Shape)], except: &str| {
            row.iter()
                .all(|(name, shape)| name == except || shape.irrefutable())
        };
        if rows
            .iter()
            .any(|row| row.iter().all(|(_, shape)| shape.irrefutable()))
        {
            return true;
        }
        fields.iter().any(|(field, ty)| {
            let candidates: Vec<Shape> = rows
                .iter()
                .filter(|row| free_except(row, field))
                .map(|row| at(row, field))
                .collect();
            let refs: Vec<&Shape> = candidates.iter().collect();
            !refs.is_empty() && self.covers(&refs, ty)
        })
    }
}

/// A literal pattern's value as text: `0`, `-1`, `"a`, `true`.
pub(super) fn literal_text(literal: &Expr) -> Option<String> {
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
