//! Nested patterns (v0.31): checking `field: pattern` inside a `match` arm,
//! and deciding whether a set of arms covers every value. Tuple patterns
//! (v0.37): `match` on a tuple, `(a, b)` after `field:`, and the patterns of
//! `for (a, b) in ...` and `(a, b) := ...`, which must match every value.
//!
//! After `field:` comes a literal, `Name(...)` (a variant of the field's
//! enum, or its struct), a tuple pattern, `_`, or a name. A name binds the
//! field, unless the field's enum has a unit variant of that name: then it
//! is that variant, recorded in `unit_patterns` so later passes see
//! `Pattern::Fields`. The elements of a tuple pattern are checked as fields
//! named `0`, `1`, ....
//!
//! Coverage is checked on [`Shape`]s, a summary of each arm's pattern, with
//! the usual algorithm on rows of patterns: the first column is split by
//! the variants (or `bool` values) its patterns name, and each case is
//! checked with the rows that can match it, so arms may cover a value
//! together through several fields (v0.37). The result is a missing value,
//! written as a pattern, for `SFR-E0044`.

use std::collections::HashSet;

use super::generics::substitute;
use super::user_types::Fields;
use super::values::ValueCx;
use super::{Checker, Seed};
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::pretty::pattern_text;
use crate::span::Span;

/// What one pattern matches, for coverage.
#[derive(Debug, Clone)]
pub(super) enum Shape {
    /// Anything: a binding, or a field left out.
    Any,
    /// One value of an `int`, `string`, or `bool`, as text.
    Lit(String),
    /// One variant, with its field patterns.
    Variant(String, Vec<(String, Shape)>),
    /// A struct, with its field patterns, or a tuple, with its elements as
    /// fields `0`, `1`, ... (v0.37).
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
            // `(a, 0)` (v0.37): each element is checked as a field.
            Pattern::Tuple { elems, span } => {
                let Some(parts) = self.tuple_parts(pattern, elems.len(), *span, ty) else {
                    for (name, span) in pattern_names(pattern) {
                        seeds.push(Seed {
                            name: name.to_string(),
                            ty: Type::Error,
                            mutable: false,
                            span,
                        });
                    }
                    return Shape::Bad;
                };
                let fields: Fields = parts
                    .into_iter()
                    .enumerate()
                    .map(|(i, ty)| (i.to_string(), ty))
                    .collect();
                Shape::Struct(self.check_field_patterns("tuple", &fields, elems, seeds))
            }
            Pattern::Wildcard(_) => Shape::Any,
        }
    }

    /// The element types of `ty` for a tuple pattern of `count` elements
    /// (v0.37). A value that is not a tuple of that many elements is
    /// `SFR-E0008`, and gives `None`, as does a type that is already an
    /// error.
    fn tuple_parts(
        &mut self,
        pattern: &Pattern,
        count: usize,
        span: Span,
        ty: &Type,
    ) -> Option<Vec<Type>> {
        match ty.referent() {
            Type::Tuple(parts) if parts.len() == count => Some(parts.clone()),
            Type::Error => None,
            other => {
                let shape = vec!["_"; count].join(", ");
                self.emit(
                    ErrorId::TypeMismatch,
                    span,
                    format!(
                        "`{}` is a pattern for a tuple of {count} elements, found `{other}`",
                        pattern_text(pattern)
                    ),
                    Some("Write one pattern per element of the tuple.".into()),
                    Some(format!("({shape})")),
                    Some(other.to_string()),
                );
                None
            }
        }
    }

    /// Check the pattern of `for (a, b) in ...` or `(a, b) := ...` (v0.37)
    /// against `ty`, the value it takes apart. It must match every value,
    /// so each element is a name, `_`, or a tuple pattern (`SFR-E0043`
    /// otherwise), and a bare name always binds. Pushes the names it binds
    /// onto `seeds`.
    pub(super) fn check_destructure(
        &mut self,
        pattern: &Pattern,
        ty: &Type,
        mutable: bool,
        seeds: &mut Vec<Seed>,
    ) {
        let Pattern::Tuple { elems, span } = pattern else {
            return;
        };
        let parts = self.tuple_parts(pattern, elems.len(), *span, ty);
        for (i, elem) in elems.iter().enumerate() {
            let ty = parts.as_ref().map_or(Type::Error, |parts| parts[i].clone());
            match &elem.sub {
                None => {
                    // The move checker reads binding types from here.
                    self.types_by_span.insert(elem.name_span, ty.clone());
                    seeds.push(Seed {
                        name: elem.name.clone(),
                        ty,
                        mutable,
                        span: elem.name_span,
                    });
                }
                Some(Pattern::Wildcard(_)) => {}
                Some(sub @ Pattern::Tuple { .. }) => {
                    self.check_destructure(sub, &ty, mutable, seeds)
                }
                Some(sub) => {
                    let text = pattern_text(sub);
                    self.emit(
                        ErrorId::MatchPattern,
                        sub.span(),
                        format!("a pattern in `for` or `:=` must match every value, and `{text}` does not"),
                        Some("Each element here is a name, `_`, or a tuple pattern. To test values, use `match`, or bind a name and compare it with `if`.".into()),
                        Some("a name, `_`, or a tuple pattern".into()),
                        Some(text),
                    );
                    for (name, span) in pattern_names(sub) {
                        seeds.push(Seed {
                            name: name.to_string(),
                            ty: Type::Error,
                            mutable,
                            span,
                        });
                    }
                }
            }
        }
    }

    /// A `match` on a tuple (v0.37). Arms are tuple patterns, or a name that
    /// binds the whole tuple (`_` binds nothing); any arm may have a guard.
    /// It is exhaustive with an `else`, a name arm without a guard, or
    /// unguarded tuple arms that together cover every value.
    pub(super) fn check_tuple_match(
        &mut self,
        subject: &Expr,
        subject_ty: &Type,
        arms: &[MatchArm],
        else_arm: &Option<Block>,
        ret: Option<&Type>,
        mut value: Option<&mut ValueCx>,
    ) -> bool {
        let mut rows: Vec<Shape> = Vec::new();
        let mut catch_all: Option<(String, Span)> = None;
        let mut all_return = true;
        for arm in arms {
            if let Some((name, at)) = &catch_all {
                self.unreachable_arm(arm.span, name, *at);
            }
            let mut seeds = Vec::new();
            if let Some(span) = arm.tuple {
                let pattern = Pattern::Tuple {
                    elems: arm.bindings.clone(),
                    span,
                };
                let shape = self.check_sub_pattern(&pattern, subject_ty, &mut seeds);
                // A guarded arm may not run, so it covers nothing.
                if arm.guard.is_none() {
                    if shape.irrefutable() {
                        catch_all = Some((pattern_text(&pattern), arm.span));
                    }
                    rows.push(shape);
                }
            } else if let Some(literal) = &arm.literal {
                self.emit(
                    ErrorId::MatchPattern,
                    literal.span(),
                    format!("a `match` on `{subject_ty}` takes tuple patterns, not single values"),
                    Some("Write a tuple pattern with a value in each place, such as `(0, y) { ... }`.".into()),
                    Some("tuple pattern".into()),
                    None,
                );
            } else if !arm.bindings.is_empty() {
                self.emit(
                    ErrorId::MatchPattern,
                    arm.variant_span,
                    format!("a `match` on `{subject_ty}` has no variants to take fields from"),
                    Some("Write a tuple pattern, such as `(a, b) { ... }`, a name that binds the whole tuple, or `else`.".into()),
                    Some("tuple pattern".into()),
                    Some(arm.variant.clone()),
                );
                for (name, span) in pattern_binds(&arm.bindings) {
                    seeds.push(Seed {
                        name: name.to_string(),
                        ty: Type::Error,
                        mutable: false,
                        span,
                    });
                }
            } else {
                // `t { ... }`: the whole tuple, as an immutable copy.
                if arm.variant != "_" {
                    self.types_by_span
                        .insert(arm.variant_span, subject_ty.clone());
                    seeds.push(Seed {
                        name: arm.variant.clone(),
                        ty: subject_ty.clone(),
                        mutable: false,
                        span: arm.variant_span,
                    });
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
        if else_arm.is_some() || catch_all.is_some() {
            return all_return;
        }
        let refs: Vec<&Shape> = rows.iter().collect();
        let Some(missing) = self.missing(&refs, subject_ty) else {
            return all_return;
        };
        self.emit(
            ErrorId::MatchNotExhaustive,
            subject.span(),
            format!("`match` on `{subject_ty}` does not cover: {missing}"),
            Some(format!("Add an arm for `{missing}`, an arm that binds every element, such as `({})`, or an `else {{ ... }}` arm at the end.", tuple_names(subject_ty))),
            None,
            Some(missing),
        );
        false
    }

    /// A value of `ty` that none of `pats` matches, written as a pattern
    /// such as `(false, _)`, or `None` when they cover every value (v0.37).
    fn missing(&self, pats: &[&Shape], ty: &Type) -> Option<String> {
        let rows: Vec<Vec<Shape>> = pats.iter().map(|p| vec![(*p).clone()]).collect();
        self.missing_rows(&rows, std::slice::from_ref(ty))
            .and_then(|mut values| values.pop())
    }

    /// Whether the patterns for `variant` among `pats` cover all its values.
    pub(super) fn covers_variant(&self, pats: &[&Shape], ty: &Type, variant: &str) -> bool {
        let fields = self.pattern_variant_fields(ty, variant).unwrap_or_default();
        let rows: Vec<Vec<Shape>> = pats
            .iter()
            .filter_map(|p| match p {
                Shape::Variant(v, shapes) if v == variant => Some(expand(shapes, &fields)),
                Shape::Any => Some(vec![Shape::Any; fields.len()]),
                _ => None,
            })
            .collect();
        let types: Vec<Type> = fields.into_iter().map(|(_, ty)| ty).collect();
        self.missing_rows(&rows, &types).is_none()
    }

    /// Rows of patterns, one column per type in `types`. Returns one value
    /// per column, written as patterns, that no row matches, or `None` when
    /// the rows cover every combination of values (v0.37).
    ///
    /// The first column is split by what its patterns name: each value of a
    /// `bool`, each variant of an enum (its fields become columns), or the
    /// fields of a struct or tuple. Each case keeps the rows that can match
    /// it. An `int` or `string` has too many values to list, so only the
    /// rows that match anything there go on. A column of names alone is
    /// dropped, which bounds the work by the size of the patterns.
    fn missing_rows(&self, rows: &[Vec<Shape>], types: &[Type]) -> Option<Vec<String>> {
        let Some((ty, rest)) = types.split_first() else {
            return rows.is_empty().then(Vec::new);
        };
        if rows.is_empty() {
            return Some(vec!["_".to_string(); types.len()]);
        }
        if rows.iter().any(|row| row.iter().all(Shape::irrefutable)) {
            return None;
        }
        // Rows whose first pattern matches anything, without it.
        let rest_of = |keep: &dyn Fn(&Shape) -> bool| -> Vec<Vec<Shape>> {
            rows.iter()
                .filter(|row| keep(&row[0]))
                .map(|row| row[1..].to_vec())
                .collect()
        };
        if rows.iter().all(|row| matches!(row[0], Shape::Any)) {
            return self
                .missing_rows(&rest_of(&|_| true), rest)
                .map(|values| prepend("_", values));
        }
        match ty.referent() {
            Type::Bool => ["true", "false"].into_iter().find_map(|value| {
                let rows = rest_of(&|shape| match shape {
                    Shape::Any => true,
                    Shape::Lit(lit) => lit == value,
                    _ => false,
                });
                self.missing_rows(&rows, rest)
                    .map(|values| prepend(value, values))
            }),
            Type::Enum(name, _) => {
                let variants: Vec<String> = self
                    .enums
                    .get(name)
                    .map(|vs| vs.iter().map(|(v, _)| v.clone()).collect())
                    .unwrap_or_default();
                variants.iter().find_map(|variant| {
                    let fields = self.pattern_variant_fields(ty, variant).unwrap_or_default();
                    let split = split_rows(rows, &fields, |shape| match shape {
                        Shape::Variant(v, shapes) if v == variant => Some(shapes),
                        _ => None,
                    });
                    self.missing_split(&split, &fields, rest, |values| {
                        if values.is_empty() {
                            variant.clone()
                        } else {
                            format!("{variant}({})", named(&fields, values))
                        }
                    })
                })
            }
            Type::Struct(..) | Type::Tuple(..) => {
                let (name, fields) = match ty.referent() {
                    Type::Tuple(parts) => (
                        None,
                        parts
                            .iter()
                            .enumerate()
                            .map(|(i, ty)| (i.to_string(), ty.clone()))
                            .collect(),
                    ),
                    _ => match self.pattern_struct_fields(ty) {
                        Some((name, fields)) => (Some(name), fields),
                        None => (None, Vec::new()),
                    },
                };
                let split = split_rows(rows, &fields, |shape| match shape {
                    Shape::Struct(shapes) => Some(shapes),
                    _ => None,
                });
                self.missing_split(&split, &fields, rest, |values| match &name {
                    Some(name) => format!("{name}({})", named(&fields, values)),
                    None => format!("({})", values.join(", ")),
                })
            }
            _ => {
                let value = unlisted(ty, rows.iter().map(|row| &row[0]));
                self.missing_rows(&rest_of(&|shape| matches!(shape, Shape::Any)), rest)
                    .map(|values| prepend(&value, values))
            }
        }
    }

    /// [`Checker::missing_rows`] for rows whose first column was replaced by
    /// `fields`, with `write` turning the values found for those fields back
    /// into one pattern.
    fn missing_split(
        &self,
        rows: &[Vec<Shape>],
        fields: &Fields,
        rest: &[Type],
        write: impl Fn(&[String]) -> String,
    ) -> Option<Vec<String>> {
        let types: Vec<Type> = fields
            .iter()
            .map(|(_, ty)| ty.clone())
            .chain(rest.iter().cloned())
            .collect();
        let mut values = self.missing_rows(rows, &types)?;
        let outer = values.split_off(fields.len());
        Some(prepend(&write(&values), outer))
    }
}

/// Field patterns in the order of `fields`, a field left out matching anything.
fn expand(shapes: &[(String, Shape)], fields: &Fields) -> Vec<Shape> {
    fields
        .iter()
        .map(|(field, _)| {
            shapes
                .iter()
                .find(|(name, _)| name == field)
                .map_or(Shape::Any, |(_, shape)| shape.clone())
        })
        .collect()
}

/// The rows that can match one variant, struct, or tuple, with its fields
/// in place of their first column. `fields_of` gives the field patterns of
/// a first pattern that names it; a name stands for one name per field.
fn split_rows<'a>(
    rows: &'a [Vec<Shape>],
    fields: &Fields,
    fields_of: impl Fn(&'a Shape) -> Option<&'a Vec<(String, Shape)>>,
) -> Vec<Vec<Shape>> {
    rows.iter()
        .filter_map(|row| {
            let head = match &row[0] {
                Shape::Any => vec![Shape::Any; fields.len()],
                other => expand(fields_of(other)?, fields),
            };
            Some(head.into_iter().chain(row[1..].iter().cloned()).collect())
        })
        .collect()
}

/// A value no literal pattern in `column` lists, for a missing case: the
/// smallest such `int` from 0, or a short `string`. `_` for other types.
fn unlisted<'a>(ty: &Type, column: impl Iterator<Item = &'a Shape>) -> String {
    let listed: HashSet<&str> = column
        .filter_map(|shape| match shape {
            Shape::Lit(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let found = match ty.referent() {
        Type::Int => (0..=i64::from(u16::MAX))
            .map(|n| n.to_string())
            .find(|text| !listed.contains(text.as_str())),
        // `literal_text` writes a string as `"` and its contents.
        Type::String => std::iter::once(String::new())
            .chain(('a'..='z').map(String::from))
            .find(|text| !listed.contains(format!("\"{text}").as_str()))
            .map(|text| format!("\"{text}\"")),
        _ => None,
    };
    found.unwrap_or_else(|| "_".to_string())
}

fn prepend(first: &str, mut rest: Vec<String>) -> Vec<String> {
    rest.insert(0, first.to_string());
    rest
}

/// `field: value, ...`, leaving out fields that may be anything.
fn named(fields: &Fields, values: &[String]) -> String {
    let shown: Vec<String> = fields
        .iter()
        .zip(values)
        .filter(|(_, value)| *value != "_")
        .map(|((field, _), value)| format!("{field}: {value}"))
        .collect();
    if shown.is_empty() {
        let (field, _) = &fields[0];
        return format!("{field}: _");
    }
    shown.join(", ")
}

/// `a, b, c`: one name per element of a tuple type, for a suggestion.
fn tuple_names(ty: &Type) -> String {
    let count = match ty.referent() {
        Type::Tuple(parts) => parts.len(),
        _ => 2,
    };
    (0..count)
        .map(|i| char::from(b'a' + (i % 26) as u8).to_string())
        .collect::<Vec<_>>()
        .join(", ")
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
