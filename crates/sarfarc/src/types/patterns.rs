//! Patterns: checking them, and deciding whether a set of `match` arms
//! covers every value.
//!
//! At the top of an arm on an enum, a pattern names variants (v0.13); on an
//! `int`, `string`, or `bool` it is a literal or a name (v0.27); on a tuple
//! it is a tuple pattern or a name (v0.37). After `field:`, and as an
//! element of a tuple pattern, comes a literal, `Name(...)` (a variant of
//! the field's enum, or its struct), a tuple pattern, `_`, or a name. A name
//! binds the value, unless it stands for a variant: at the top of an arm on
//! an enum, or after `field:` when the field's enum has a unit variant of
//! that name. Those are recorded in `unit_patterns` so later passes see
//! `Pattern::Fields`. Since v0.42 a pattern may also be a range of `int`s,
//! `a | b` alternatives that bind the same names, or `name @ pattern`.
//!
//! The tuple patterns of `for (a, b) in ...` and `(a, b) := ...` must match
//! every value, so they hold only names, `_`, and tuple patterns
//! ([`Checker::check_destructure`]).
//!
//! Coverage is checked on [`Shape`]s, a summary of each arm's pattern, with
//! the usual algorithm on rows of patterns (v0.37): the first column is
//! split by the variants (or `bool` values) its patterns name, and each case
//! is checked with the rows that can match it, so arms may cover a value
//! together through several fields. An or-pattern in the first column
//! stands for one row per alternative (v0.42). Literals and ranges never
//! cover all of an `int` or a `string`. The result is a missing value,
//! written as a pattern, for `SFR-E0044`.

use super::generics::substitute;
use super::one_field::Lone;
use super::user_types::Fields;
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
    /// The `int`s from the first to the second, both included (v0.42).
    Range(i128, i128),
    /// One variant, with its field patterns.
    Variant(String, Vec<(String, Shape)>),
    /// A struct, with its field patterns, or a tuple, with its elements as
    /// fields `0`, `1`, ... (v0.37).
    Struct(Vec<(String, Shape)>),
    /// Alternatives (v0.42): matches what any of them matches.
    Or(Vec<Shape>),
    /// A pattern with an error; covers nothing.
    Bad,
}

impl Shape {
    /// Matches every value of its type.
    pub(super) fn irrefutable(&self) -> bool {
        match self {
            Shape::Any => true,
            Shape::Struct(fields) => fields.iter().all(|(_, s)| s.irrefutable()),
            Shape::Or(alts) => alts.iter().any(Shape::irrefutable),
            _ => false,
        }
    }

    /// The alternatives of an or-pattern, or the shape itself.
    pub(super) fn alternatives(self) -> Vec<Shape> {
        match self {
            Shape::Or(alts) => alts,
            other => vec![other],
        }
    }

    /// The alternatives of an or-pattern, nested ones included, or the
    /// shape itself.
    pub(super) fn flatten(&self) -> Vec<&Shape> {
        match self {
            Shape::Or(alts) => alts.iter().flat_map(Shape::flatten).collect(),
            other => vec![other],
        }
    }
}

/// Where a pattern stands, which decides what a name means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// The top of an arm on an enum: a name is a variant.
    TopEnum,
    /// The top of an arm on an `int`, `string`, `bool`, or tuple (v0.37):
    /// a name binds.
    TopValue,
    /// After `field:`, or in a tuple pattern: a name is a unit variant of
    /// the field's enum, if it has one, and binds otherwise.
    Field,
}

impl Checker {
    /// Check `pattern` against a value of type `ty`. Pushes the locals it
    /// binds onto `seeds`, with their types, and returns its shape.
    pub(super) fn check_pattern(
        &mut self,
        pattern: &Pattern,
        ty: &Type,
        place: Place,
        seeds: &mut Vec<Seed>,
    ) -> Shape {
        if *ty == Type::Error {
            return self.bind_errors(pattern, seeds);
        }
        // Only a name or `_` may stand for a `dyn` (v0.56): any other
        // pattern would look inside it, at a type known only at run time.
        if matches!(ty.referent(), Type::Dyn(_))
            && matches!(
                pattern,
                Pattern::Literal(_)
                    | Pattern::Range { .. }
                    | Pattern::Fields { .. }
                    | Pattern::Tuple { .. }
            )
        {
            self.match_on_dyn(pattern.span(), ty);
            return self.bind_errors(pattern, seeds);
        }
        match pattern {
            Pattern::Name { name, span } => match place {
                Place::TopEnum => self.top_variant(name, *span, None, ty, seeds),
                // The struct's own name at the top of an arm on it (v0.66),
                // as `Point()`: like a variant named alone on an enum.
                Place::TopValue if self.names_subject_struct(ty, name) => {
                    self.unit_patterns.insert(*span);
                    self.types_by_span.insert(*span, ty.referent().clone());
                    Shape::Struct(Vec::new())
                }
                Place::Field if self.unit_variant(ty, name) => {
                    // `value: None`: the variant, not a new name.
                    self.unit_patterns.insert(*span);
                    self.types_by_span.insert(*span, ty.referent().clone());
                    Shape::Variant(name.clone(), Vec::new())
                }
                _ => {
                    self.bind_pattern_name(name, *span, ty.referent().clone(), seeds);
                    Shape::Any
                }
            },
            Pattern::Literal(_) | Pattern::Range { .. } if self.whole_only(place, ty) => {
                self.values_on_whole(pattern.span(), ty);
                Shape::Bad
            }
            Pattern::Literal(literal) => self.check_literal_pattern(literal, ty),
            Pattern::Range {
                start, end, span, ..
            } => self.check_range_pattern(pattern, start, end, *span, ty, place),
            Pattern::Fields { name, span, fields } => match place {
                Place::TopEnum => self.top_variant(name, *span, Some(fields), ty, seeds),
                // A struct (v0.66): its own pattern, `Point(x: 0, y)`.
                Place::TopValue if matches!(ty.referent(), Type::Struct(..)) => {
                    self.top_struct(name, *span, fields, ty, seeds)
                }
                Place::TopValue => {
                    let subject = ty.referent().clone();
                    let (fix, expected) = if matches!(subject, Type::Tuple(_)) {
                        ("Write a tuple pattern, such as `(a, b) { ... }`, a name that binds the whole tuple, or `else`.".to_string(), Some("tuple pattern".to_string()))
                    } else {
                        (format!("Write a value such as `0`, a name that binds the `{subject}`, such as `n`, or `else`."), None)
                    };
                    self.emit(
                        ErrorId::MatchPattern,
                        *span,
                        format!("a `match` on `{subject}` has no variants to take fields from"),
                        Some(fix),
                        expected,
                        Some(name.clone()),
                    );
                    self.bind_errors(pattern, seeds)
                }
                Place::Field => self.check_fields_pattern(name, *span, fields, ty, seeds),
            },
            Pattern::Tuple { elems, span } => match ty.referent() {
                Type::Enum(enum_name, _) if place == Place::TopEnum => {
                    self.emit(
                        ErrorId::MatchPattern,
                        *span,
                        format!("a `match` on `{enum_name}` takes variants, not tuple patterns"),
                        Some("Name a variant, such as `Some(value: (a, b)) { ... }`; tuple patterns match tuples.".into()),
                        Some("variant".into()),
                        None,
                    );
                    self.bind_errors(pattern, seeds)
                }
                scalar @ (Type::Int | Type::String | Type::Bool) if place == Place::TopValue => {
                    self.emit(
                        ErrorId::MatchPattern,
                        *span,
                        format!("a `match` on `{scalar}` takes values, not tuple patterns"),
                        Some(format!("Write a value such as `0`, a name that binds the `{scalar}`, such as `n`, or `else`.")),
                        None,
                        None,
                    );
                    self.bind_errors(pattern, seeds)
                }
                _ => self.check_tuple_pattern(pattern, elems, *span, ty, seeds),
            },
            // `_` (v0.37) matches anything; on an enum, `else` does that.
            Pattern::Wildcard(span) => {
                if let (Place::TopEnum, Type::Enum(enum_name, _)) = (place, ty.referent()) {
                    self.emit(
                        ErrorId::MatchPattern,
                        *span,
                        format!("enum `{enum_name}` has no variant `_`"),
                        Some("To match every variant without an arm, end the `match` with `else { ... }`.".into()),
                        None,
                        Some("_".into()),
                    );
                    return Shape::Bad;
                }
                Shape::Any
            }
            Pattern::Or { alts, .. } => Shape::Or(self.check_alternatives(alts, ty, place, seeds)),
            Pattern::At {
                name,
                name_span,
                pattern,
                ..
            } => {
                // `name @ pattern` (v0.42): a copy of the whole value.
                self.bind_pattern_name(name, *name_span, ty.referent().clone(), seeds);
                self.check_pattern(pattern, ty, place, seeds)
            }
        }
    }

    /// The names of a pattern that did not check, typed as errors so their
    /// uses report nothing more.
    fn bind_errors(&mut self, pattern: &Pattern, seeds: &mut Vec<Seed>) -> Shape {
        for (name, span) in pattern.binds() {
            self.bind_pattern_name(name, span, Type::Error, seeds);
        }
        Shape::Bad
    }

    /// A name a pattern binds: an immutable copy of the value there.
    fn bind_pattern_name(&mut self, name: &str, span: Span, ty: Type, seeds: &mut Vec<Seed>) {
        // The move checker reads binding types from here.
        self.types_by_span.insert(span, ty.clone());
        seeds.push(Seed {
            name: name.to_string(),
            ty,
            mutable: false,
            span,
        });
    }

    /// A variant at the top of an arm on an enum: `Empty`, `Circle(r)`.
    fn top_variant(
        &mut self,
        name: &str,
        span: Span,
        fields: Option<&Vec<PatBinding>>,
        ty: &Type,
        seeds: &mut Vec<Seed>,
    ) -> Shape {
        let Type::Enum(enum_name, _) = ty.referent() else {
            return Shape::Bad;
        };
        let Some(variant_fields) = self.pattern_variant_fields(ty, name) else {
            let mut names: Vec<&str> = self
                .enums
                .get(enum_name)
                .map(|vs| vs.iter().map(|(v, _)| v.as_str()).collect())
                .unwrap_or_default();
            names.sort_unstable();
            self.emit(
                ErrorId::MatchPattern,
                span,
                format!("enum `{enum_name}` has no variant `{name}`"),
                Some(format!("Its variants are: {}.", names.join(", "))),
                None,
                Some(name.to_string()),
            );
            let bindings = fields.map(|f| pattern_binds(f)).unwrap_or_default();
            for (name, span) in bindings {
                self.bind_pattern_name(name, span, Type::Error, seeds);
            }
            return Shape::Bad;
        };
        // Later passes test the variant by the type at its name.
        self.types_by_span.insert(span, ty.referent().clone());
        let shapes = match fields {
            Some(fields) => self.check_variant_fields(name, &variant_fields, fields, seeds),
            None => {
                self.unit_patterns.insert(span);
                Vec::new()
            }
        };
        Shape::Variant(name.to_string(), shapes)
    }

    /// Whether a pattern at `place` on a `ty` must take the whole value
    /// apart: the top of an arm on an enum or a tuple, which take no
    /// literals or ranges.
    fn whole_only(&self, place: Place, ty: &Type) -> bool {
        place != Place::Field
            && matches!(
                ty.referent(),
                Type::Enum(..) | Type::Tuple(_) | Type::Struct(..)
            )
    }

    /// A literal or range at the top of an arm on an enum or a tuple.
    fn values_on_whole(&mut self, span: Span, ty: &Type) {
        let (message, fix, expected) = match ty.referent() {
            Type::Enum(name, _) => (
                format!("a `match` on `{name}` takes variants, not values"),
                "Name a variant, such as `Some(value) { ... }`. Compare values in a guard: `Some(value) if value == 1 { ... }`.".to_string(),
                "variant",
            ),
            Type::Struct(name, _) => (
                format!("a `match` on `{name}` takes struct patterns, not single values"),
                format!(
                    "Write a pattern of the struct with a value for a field, such as `{}(...) {{ ... }}`, or a name that binds the whole value.",
                    declared_name(name)
                ),
                "struct pattern",
            ),
            other => (
                format!("a `match` on `{other}` takes tuple patterns, not single values"),
                "Write a tuple pattern with a value in each place, such as `(0, y) { ... }`.".to_string(),
                "tuple pattern",
            ),
        };
        self.emit(
            ErrorId::MatchPattern,
            span,
            message,
            Some(fix),
            Some(expected.into()),
            None,
        );
    }

    /// [`Self::check_field_patterns`] for a variant, where a lone name or
    /// `_` stands for the one field of a variant that has one (v0.81
    ///, `one_field.rs`).
    fn check_variant_fields(
        &mut self,
        owner: &str,
        fields: &Fields,
        bindings: &[PatBinding],
        seeds: &mut Vec<Seed>,
    ) -> Vec<(String, Shape)> {
        match self.lone_name(owner, fields, bindings, true) {
            Lone::No => self.check_field_patterns(owner, fields, bindings, seeds),
            Lone::Field(field, ty) => {
                let shape = self.check_pattern(&bindings[0].pattern, &ty, Place::Field, seeds);
                vec![(field, shape)]
            }
            Lone::Refused(field, binds) => {
                let shape = self.bind_errors(&bindings[0].pattern, seeds);
                vec![(field, if binds { Shape::Any } else { shape })]
            }
        }
    }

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
        self.fields_once(owner, bindings);
        for binding in bindings {
            let ty = match fields.iter().find(|(name, _)| *name == binding.field) {
                Some((_, ty)) => ty.clone(),
                None => {
                    let names: Vec<&str> = fields.iter().map(|(name, _)| name.as_str()).collect();
                    let fix = if names.is_empty() {
                        format!("`{owner}` has no fields. Write the pattern as `{owner}`.")
                    } else if let [(field, ty)] = &fields[..] {
                        super::one_field::one_field_fix(owner, field, ty, bindings)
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
            // `field` alone always binds, even beside a unit variant of
            // that name.
            let shape = if binding.is_shorthand() {
                self.bind_pattern_name(&binding.field, binding.field_span, ty, seeds);
                Shape::Any
            } else {
                self.check_pattern(&binding.pattern, &ty, Place::Field, seeds)
            };
            shapes.push((binding.field.clone(), shape));
        }
        shapes
    }

    /// Check each alternative of an or-pattern (v0.42). Every one must bind
    /// the same names at the same types (`SFR-E0065`); the locals of the
    /// first go onto `seeds` for the arm.
    fn check_alternatives(
        &mut self,
        alts: &[Pattern],
        ty: &Type,
        place: Place,
        seeds: &mut Vec<Seed>,
    ) -> Vec<Shape> {
        let mut shapes = Vec::new();
        let mut first: Option<Vec<Seed>> = None;
        let mut unclear: Vec<Seed> = Vec::new();
        for alt in alts {
            let mut own = Vec::new();
            shapes.push(self.check_pattern(alt, ty, place, &mut own));
            match &first {
                None => first = Some(own),
                Some(first) => {
                    self.same_bindings(first, &own, alt.span());
                    // What the alternatives do not agree on was reported;
                    // in the arm its type is unknown, so the uses of the
                    // name report nothing more.
                    for seed in own {
                        match first.iter().find(|f| f.name == seed.name) {
                            Some(f) if f.ty == seed.ty => {}
                            _ if unclear.iter().any(|u| u.name == seed.name) => {}
                            _ => unclear.push(Seed {
                                ty: Type::Error,
                                ..seed
                            }),
                        }
                    }
                }
            }
        }
        let mut agreed = first.unwrap_or_default();
        for seed in unclear {
            match agreed.iter_mut().find(|f| f.name == seed.name) {
                Some(f) => f.ty = Type::Error,
                None => agreed.push(seed),
            }
        }
        seeds.extend(agreed);
        shapes
    }

    /// Compare the names one alternative binds with the first's.
    fn same_bindings(&mut self, first: &[Seed], other: &[Seed], alt_span: Span) {
        // A name twice in the first alternative is reported when the arm's
        // names are declared; the other alternatives are checked here.
        for (i, seed) in other.iter().enumerate() {
            if other[..i].iter().any(|s| s.name == seed.name) {
                self.emit(
                    ErrorId::DuplicateDef,
                    seed.span,
                    format!("`{}` is bound twice in this pattern", seed.name),
                    Some("Bind each name once per alternative; rename one of them.".into()),
                    None,
                    None,
                );
            }
        }
        let fix = "Each alternative of an or-pattern must bind the same names, so the arm can use them whichever alternative matched. Bind the name in every alternative, or split the or-pattern into separate arms.";
        for (i, seed) in first.iter().enumerate() {
            let repeated = first[..i].iter().any(|s| s.name == seed.name);
            if !repeated && !other.iter().any(|s| s.name == seed.name) {
                self.emit(
                    ErrorId::OrPatternBindings,
                    alt_span,
                    format!(
                        "`{}` is bound in the first alternative of this or-pattern but not in this one",
                        seed.name
                    ),
                    Some(fix.into()),
                    None,
                    None,
                );
            }
        }
        for seed in other {
            match first.iter().find(|s| s.name == seed.name) {
                None => self.emit(
                    ErrorId::OrPatternBindings,
                    seed.span,
                    format!(
                        "`{}` is bound here but not in the first alternative of this or-pattern",
                        seed.name
                    ),
                    Some(fix.into()),
                    None,
                    None,
                ),
                Some(f) if f.ty != seed.ty && f.ty != Type::Error && seed.ty != Type::Error => {
                    self.emit(
                        ErrorId::OrPatternBindings,
                        seed.span,
                        format!(
                            "`{}` is a `{}` in the first alternative of this or-pattern but a `{}` here",
                            seed.name, f.ty, seed.ty
                        ),
                        Some("Bind fields of one type to the name in every alternative, or split the or-pattern into separate arms.".into()),
                        Some(f.ty.to_string()),
                        Some(seed.ty.to_string()),
                    )
                }
                Some(_) => {}
            }
        }
    }

    /// `0`, `-1`, `"quit"`, `true`: a value of an `int`, `string`, or `bool`.
    fn check_literal_pattern(&mut self, literal: &Expr, ty: &Type) -> Shape {
        let ty = ty.referent().clone();
        if !matches!(ty, Type::Int | Type::String | Type::Bool) {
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

    /// `1..=9`, `0..10`, `10..`, `..0`, `..=0` (v0.42): only on an `int`,
    /// with `int` literal bounds, and never empty.
    fn check_range_pattern(
        &mut self,
        pattern: &Pattern,
        start: &Option<Expr>,
        end: &Option<Expr>,
        span: Span,
        ty: &Type,
        place: Place,
    ) -> Shape {
        let text = pattern_text(pattern);
        let ty = ty.referent().clone();
        if ty != Type::Int {
            let what = if place == Place::Field {
                format!("a field of type `{ty}` cannot be matched against the range `{text}`")
            } else {
                format!("a `match` on `{ty}` cannot take the range `{text}`")
            };
            self.emit(
                ErrorId::MatchPattern,
                span,
                what,
                Some("Range patterns match `int`s. Match other values one by one, `\"a\" | \"b\"`, or test them in a guard.".into()),
                Some("int".into()),
                Some(ty.to_string()),
            );
            return Shape::Bad;
        }
        let mut bounds = [None, None];
        for (slot, bound) in bounds.iter_mut().zip([start, end]) {
            let Some(bound) = bound else { continue };
            match int_pattern_value(bound) {
                Some(value) => {
                    let _ = self.check_expr(bound, Some(&Type::Int));
                    *slot = Some(i128::from(value));
                }
                None => {
                    if !matches!(bound, Expr::Error { .. }) {
                        self.emit(
                            ErrorId::MatchPattern,
                            bound.span(),
                            format!("a bound of the range `{text}` is not an `int`"),
                            Some("Write `int` bounds, such as `1..=9` or `-5..0`.".into()),
                            Some("int".into()),
                            None,
                        );
                    }
                    return Shape::Bad;
                }
            }
        }
        let inclusive = matches!(
            pattern,
            Pattern::Range {
                inclusive: true,
                ..
            }
        );
        let lo = bounds[0].unwrap_or(i128::from(i64::MIN));
        let hi = match bounds[1] {
            Some(end) if inclusive => end,
            Some(end) => end - 1,
            None => i128::from(i64::MAX),
        };
        if lo > hi {
            let why = if bounds[0].is_some() && bounds[1].is_some() {
                if inclusive {
                    "its start is after its end"
                } else {
                    "its end is not after its start, and `..` leaves the end out"
                }
            } else {
                "no `int` is below its end"
            };
            self.emit(
                ErrorId::MatchPattern,
                span,
                format!("the range `{text}` matches no value: {why}"),
                Some(
                    "Write the smaller bound first, and use `..=` to include the end: `1..=5`."
                        .into(),
                ),
                None,
                None,
            );
            return Shape::Bad;
        }
        Shape::Range(lo, hi)
    }

    /// `Variant(field: pattern, ...)` or `Struct(...)` after `field:`.
    fn check_fields_pattern(
        &mut self,
        name: &str,
        span: Span,
        fields: &[PatBinding],
        ty: &Type,
        seeds: &mut Vec<Seed>,
    ) -> Shape {
        self.types_by_span.insert(span, ty.referent().clone());
        if let Some(variant_fields) = self.pattern_variant_fields(ty, name) {
            let shapes = self.check_variant_fields(name, &variant_fields, fields, seeds);
            return Shape::Variant(name.to_string(), shapes);
        }
        if let Some((struct_name, struct_fields)) = self.pattern_struct_fields(ty) {
            // The field's type says which struct it is, so a struct of a
            // file reached through an import alias (v0.53) is named as it
            // was declared, like a variant.
            if struct_name == name || declared_name(&struct_name) == name {
                let shapes = self.check_field_patterns(name, &struct_fields, fields, seeds);
                return Shape::Struct(shapes);
            }
        }
        let what = match ty.referent() {
            Type::Enum(enum_name, _) => {
                format!("enum `{enum_name}` has no variant `{name}`")
            }
            other => format!("a field of type `{other}` does not match the pattern `{name}(...)`"),
        };
        self.emit(
            ErrorId::MatchPattern,
            span,
            what,
            Some("Use a variant of the field's enum, or its struct's name, or bind the field with a name.".into()),
            Some(ty.to_string()),
            Some(name.to_string()),
        );
        for (name, span) in pattern_binds(fields) {
            self.bind_pattern_name(name, span, Type::Error, seeds);
        }
        Shape::Bad
    }

    /// `Point(x: 0, y)` at the top of an arm on a struct (v0.66). The
    /// pattern names the subject's struct, as declared.
    fn top_struct(
        &mut self,
        name: &str,
        span: Span,
        fields: &[PatBinding],
        ty: &Type,
        seeds: &mut Vec<Seed>,
    ) -> Shape {
        if let Some((struct_name, struct_fields)) = self.pattern_struct_fields(ty) {
            let declared = declared_name(&struct_name);
            if struct_name == name || declared == name {
                self.types_by_span.insert(span, ty.referent().clone());
                let shapes = self.check_field_patterns(name, &struct_fields, fields, seeds);
                return Shape::Struct(shapes);
            }
            let example = struct_fields
                .first()
                .map(|(field, _)| field.as_str())
                .unwrap_or("");
            self.emit(
                ErrorId::MatchPattern,
                span,
                format!("a `match` on `{struct_name}` takes `{declared}(...)` patterns, not `{name}(...)`"),
                Some(format!("Write `{declared}({example})` to bind fields, `{declared}({example}: 0)` to test one, or a name that binds the whole value.")),
                Some(declared.to_string()),
                Some(name.to_string()),
            );
        }
        for (name, span) in pattern_binds(fields) {
            self.bind_pattern_name(name, span, Type::Error, seeds);
        }
        Shape::Bad
    }

    /// Whether `name` is the struct `ty` is, as declared (v0.66).
    fn names_subject_struct(&self, ty: &Type, name: &str) -> bool {
        match ty.referent() {
            Type::Struct(struct_name, _) => {
                struct_name == name || declared_name(struct_name) == name
            }
            _ => false,
        }
    }

    /// `(a, 0)` (v0.37): one pattern per element of a tuple.
    fn check_tuple_pattern(
        &mut self,
        pattern: &Pattern,
        elems: &[Pattern],
        span: Span,
        ty: &Type,
        seeds: &mut Vec<Seed>,
    ) -> Shape {
        let Some(parts) = self.tuple_parts(pattern, elems.len(), span, ty) else {
            return self.bind_errors(pattern, seeds);
        };
        let shapes = elems
            .iter()
            .zip(parts)
            .enumerate()
            .map(|(i, (elem, ty))| {
                let shape = self.check_pattern(elem, &ty, Place::Field, seeds);
                (i.to_string(), shape)
            })
            .collect();
        Shape::Struct(shapes)
    }

    /// True when `ty` is an enum with a variant `name` that has no fields.
    pub(super) fn unit_variant(&self, ty: &Type, name: &str) -> bool {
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

    /// Check the pattern of `for (a, b) in ...` or `(a, b) := ...` (v0.37),
    /// or of `for Point(x, y) in ...` and `Point(x, y) := ...` (v0.66),
    /// against `ty`, the value it takes apart. It must match every value, so
    /// its parts are names, `_`, tuple patterns, and struct patterns, or the
    /// pattern of a variant of an enum that has no other; a literal, a
    /// range, or a variant of an enum with others is `SFR-E0092`, and an
    /// or-pattern or `name @` is `SFR-E0043`. A bare name always binds.
    /// Pushes the names it binds onto `seeds`.
    pub(super) fn check_destructure(
        &mut self,
        pattern: &Pattern,
        ty: &Type,
        mutable: bool,
        seeds: &mut Vec<Seed>,
    ) {
        match pattern {
            Pattern::Tuple { elems, span } => {
                let parts = self.tuple_parts(pattern, elems.len(), *span, ty);
                for (i, elem) in elems.iter().enumerate() {
                    let ty = parts.as_ref().map_or(Type::Error, |parts| parts[i].clone());
                    self.destructure_part(elem, &ty, mutable, seeds);
                }
            }
            Pattern::Fields { name, span, fields } => {
                self.destructure_fields(pattern, name, *span, fields, ty, mutable, seeds)
            }
            _ => {}
        }
    }

    /// One part of a pattern in `for` or `:=`, a value of type `ty`.
    fn destructure_part(
        &mut self,
        part: &Pattern,
        ty: &Type,
        mutable: bool,
        seeds: &mut Vec<Seed>,
    ) {
        match part {
            Pattern::Name { name, span } => {
                // The move checker reads binding types from here.
                self.types_by_span.insert(*span, ty.clone());
                seeds.push(Seed {
                    name: name.clone(),
                    ty: ty.clone(),
                    mutable,
                    span: *span,
                });
            }
            Pattern::Wildcard(_) => {}
            Pattern::Tuple { .. } | Pattern::Fields { .. } => {
                self.check_destructure(part, ty, mutable, seeds)
            }
            Pattern::Literal(_) | Pattern::Range { .. } => {
                let text = pattern_text(part);
                self.emit(
                    ErrorId::RefutablePattern,
                    part.span(),
                    format!("a pattern in `for` or `:=` must match every value, and `{text}` does not"),
                    Some("Bind a name here and compare it with `if`, or use `match`, with an arm for this pattern and one for the other values.".into()),
                    Some("a pattern that matches every value".into()),
                    Some(text),
                );
                self.destructure_errors(part, mutable, seeds);
            }
            other => {
                let text = pattern_text(other);
                let message = match other {
                    // `a | b` and `name @ p` (v0.42) stay in `match`,
                    // where every name is a copy.
                    Pattern::Or { .. } => {
                        format!("`for` and `:=` take no or-patterns, such as `{text}`")
                    }
                    _ => match other {
                        Pattern::At { name, .. } => {
                            format!("`for` and `:=` take no `@` bindings, such as `{name} @ ...`")
                        }
                        _ => format!("`{text}` cannot be taken apart in `for` or `:=`"),
                    },
                };
                let fix = match other {
                    Pattern::Or { .. } => "Each part here is a name, `_`, a tuple pattern, or a struct pattern. To try alternatives, use `match`.",
                    _ => "Each part here is a name, `_`, a tuple pattern, or a struct pattern. Name the parts; to keep a part whole as well, bind it with a name and take it apart with another `:=`.",
                };
                self.emit(
                    ErrorId::MatchPattern,
                    other.span(),
                    message,
                    Some(fix.into()),
                    Some("a name, `_`, a tuple pattern, or a struct pattern".into()),
                    Some(text),
                );
                self.destructure_errors(other, mutable, seeds);
            }
        }
    }

    /// The names of a part of a `for` or `:=` pattern that did not check.
    fn destructure_errors(&mut self, part: &Pattern, mutable: bool, seeds: &mut Vec<Seed>) {
        for (name, span) in part.binds() {
            seeds.push(Seed {
                name: name.to_string(),
                ty: Type::Error,
                mutable,
                span,
            });
        }
    }

    /// `Point(x, y)` in `for` or `:=` (v0.66): a struct, or a variant of an
    /// enum that has no other variant, taken apart field by field.
    #[allow(clippy::too_many_arguments)]
    fn destructure_fields(
        &mut self,
        pattern: &Pattern,
        name: &str,
        span: Span,
        fields: &[PatBinding],
        ty: &Type,
        mutable: bool,
        seeds: &mut Vec<Seed>,
    ) {
        let mut lone = Lone::No;
        let found = match ty.referent() {
            Type::Error => None,
            Type::Dyn(_) => {
                self.match_on_dyn(span, ty);
                None
            }
            Type::Struct(..) => match self.pattern_struct_fields(ty) {
                Some((struct_name, struct_fields))
                    if struct_name == name || declared_name(&struct_name) == name =>
                {
                    Some(struct_fields)
                }
                _ => {
                    self.not_this_pattern(pattern, span, ty);
                    None
                }
            },
            Type::Enum(enum_name, _) => {
                let enum_name = enum_name.clone();
                match self.pattern_variant_fields(ty, name) {
                    None => {
                        self.not_this_pattern(pattern, span, ty);
                        None
                    }
                    Some(variant_fields) => {
                        let others: Vec<String> = self
                            .enums
                            .get(&enum_name)
                            .map(|vs| {
                                vs.iter()
                                    .filter(|(v, _)| v != name)
                                    .map(|(v, _)| format!("`{v}`"))
                                    .collect()
                            })
                            .unwrap_or_default();
                        if others.is_empty() {
                            lone = self.lone_name(name, &variant_fields, fields, false);
                            Some(variant_fields)
                        } else {
                            let text = pattern_text(pattern);
                            self.emit(
                                ErrorId::RefutablePattern,
                                span,
                                format!("`{text}` matches only the variant `{name}` of `{enum_name}`, and a pattern in `for` or `:=` must match every value"),
                                Some(format!("Use `match`, with an arm for `{name}` and one for {}, or `else`.", others.join(", "))),
                                Some("a pattern that matches every value".into()),
                                Some(text),
                            );
                            None
                        }
                    }
                }
            }
            _ => {
                self.not_this_pattern(pattern, span, ty);
                None
            }
        };
        let Some(owner_fields) = found else {
            self.destructure_errors(pattern, mutable, seeds);
            return;
        };
        // Later passes tell a struct from a variant by the type at its name.
        self.types_by_span.insert(span, ty.referent().clone());
        match lone {
            Lone::No => {}
            // A bare name in `for` and `:=` always binds.
            Lone::Field(_, ty) => {
                let part = &fields[0].pattern;
                // `Box(None) := b` tests for a variant.
                if fields[0].is_shorthand() && self.unit_variant(&ty, &fields[0].field) {
                    let text = pattern_text(part);
                    self.emit(
                        ErrorId::RefutablePattern,
                        part.span(),
                        format!("a pattern in `for` or `:=` must match every value, and `{text}` is one variant of `{}`", ty.referent()),
                        Some("Bind a name here, or use `match`, with an arm for this pattern and one for the other values.".into()),
                        Some("a pattern that matches every value".into()),
                        Some(text),
                    );
                    return self.destructure_errors(pattern, mutable, seeds);
                }
                return self.destructure_part(part, &ty, mutable, seeds);
            }
            Lone::Refused(..) => return self.destructure_errors(pattern, mutable, seeds),
        }
        // Each field is taken out once.
        self.fields_once(name, fields);
        for binding in fields {
            let ty = match owner_fields.iter().find(|(f, _)| *f == binding.field) {
                Some((_, ty)) => ty.clone(),
                None => {
                    let names: Vec<&str> = owner_fields.iter().map(|(f, _)| f.as_str()).collect();
                    let fix = if names.is_empty() {
                        format!("`{name}` has no fields. Write the pattern as `{name}()`.")
                    } else {
                        format!(
                            "Its fields are: {}. Rename with `field: name`.",
                            names.join(", ")
                        )
                    };
                    self.emit(
                        ErrorId::MatchPattern,
                        binding.field_span,
                        format!("`{name}` has no field `{}`", binding.field),
                        Some(fix),
                        None,
                        Some(binding.field.clone()),
                    );
                    Type::Error
                }
            };
            self.destructure_part(&binding.pattern, &ty, mutable, seeds);
        }
    }

    /// A field named twice in one struct or variant pattern is
    /// `SFR-E0007` (v0.66).
    fn fields_once(&mut self, owner: &str, bindings: &[PatBinding]) {
        for (i, binding) in bindings.iter().enumerate() {
            if bindings[..i].iter().any(|b| b.field == binding.field) {
                self.emit(
                    ErrorId::DuplicateDef,
                    binding.field_span,
                    format!("field `{}` is named twice in this `{owner}` pattern", binding.field),
                    Some("Name each field once; to test a field and bind it too, write `field: name @ pattern`.".into()),
                    None,
                    Some(binding.field.clone()),
                );
            }
        }
    }

    /// `Name(...)` in `for` or `:=` for a value it cannot be (v0.66).
    fn not_this_pattern(&mut self, pattern: &Pattern, span: Span, ty: &Type) {
        let text = pattern_text(pattern);
        let ty = ty.referent().clone();
        let fix = match &ty {
            Type::Struct(struct_name, _) => format!(
                "Name the value's struct: `{}(...)`.",
                declared_name(struct_name)
            ),
            Type::Enum(..) => "Name a variant of the value's enum.".to_string(),
            _ => "Struct and variant patterns take structs and enum values apart; bind this value with a name.".to_string(),
        };
        self.emit(
            ErrorId::MatchPattern,
            span,
            format!("a value of type `{ty}` does not match the pattern `{text}`"),
            Some(fix),
            Some(ty.to_string()),
            Some(text),
        );
    }

    /// A value of `ty` that none of `pats` matches, written as a pattern
    /// such as `(false, _)`, or `None` when they cover every value (v0.37).
    pub(super) fn missing(&self, pats: &[&Shape], ty: &Type) -> Option<String> {
        self.pattern_work.set(0);
        let rows: Vec<Vec<Shape>> = pats.iter().map(|p| vec![(*p).clone()]).collect();
        self.missing_rows(&rows, std::slice::from_ref(ty))
            .and_then(|mut values| values.pop())
    }

    /// Whether the patterns for `variant` among `pats` cover all its values.
    pub(super) fn covers_variant(&self, pats: &[&Shape], ty: &Type, variant: &str) -> bool {
        self.pattern_work.set(0);
        let fields = self.pattern_variant_fields(ty, variant).unwrap_or_default();
        let rows: Vec<Vec<Shape>> = pats
            .iter()
            .flat_map(|p| p.flatten())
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
    /// rows that match anything there go on: literals and ranges (v0.42)
    /// never cover them. A column of names alone is dropped, which bounds
    /// the work by the size of the patterns.
    fn missing_rows(&self, rows: &[Vec<Shape>], types: &[Type]) -> Option<Vec<String>> {
        // A budget of work per `match` (limits): the split can double at
        // each column, and a `match` on a tuple of 30 `bool`s never ended.
        // Past it the match counts as not covered, and the caller reports
        // `SFR-E0046` instead of a missing case.
        let work = self.pattern_work.get() + rows.len() as u64 + 1;
        self.pattern_work.set(work);
        if work > MAX_PATTERN_WORK {
            self.pattern_work_out.set(true);
            return Some(vec!["_".to_string(); types.len()]);
        }
        let Some((ty, rest)) = types.split_first() else {
            return rows.is_empty().then(Vec::new);
        };
        // An or-pattern stands for one row per alternative (v0.42).
        if rows.iter().any(|row| matches!(row[0], Shape::Or(_))) {
            let rows: Vec<Vec<Shape>> = rows
                .iter()
                .flat_map(|row| {
                    row[0].flatten().into_iter().map(move |alt| {
                        let mut row = row.clone();
                        row[0] = alt.clone();
                        row
                    })
                })
                .collect();
            return self.missing_rows(&rows, types);
        }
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
                    // A struct without fields (v0.66).
                    Some(name) if values.is_empty() => format!("{name}()"),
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

/// A value no literal or range pattern in `column` matches, for a missing
/// case: the smallest `int` from 0 up, or else the largest below 0, or a short
/// `string`. `_` for other types, and when there is none.
fn unlisted<'a>(ty: &Type, column: impl Iterator<Item = &'a Shape>) -> String {
    let column: Vec<&Shape> = column.collect();
    let found = match ty.referent() {
        Type::Int => {
            let mut taken: Vec<(i128, i128)> = column
                .iter()
                .filter_map(|shape| match shape {
                    Shape::Lit(text) => text.parse().ok().map(|n| (n, n)),
                    Shape::Range(lo, hi) => Some((*lo, *hi)),
                    _ => None,
                })
                .collect();
            taken.sort_unstable();
            let mut up = 0;
            for (lo, hi) in &taken {
                if *lo > up {
                    break;
                }
                up = up.max(hi + 1);
            }
            taken.sort_unstable_by_key(|(_, hi)| std::cmp::Reverse(*hi));
            let mut down = -1;
            for (lo, hi) in &taken {
                if *hi < down {
                    break;
                }
                down = down.min(lo - 1);
            }
            if up <= i128::from(i64::MAX) {
                Some(up.to_string())
            } else {
                (down >= i128::from(i64::MIN)).then(|| down.to_string())
            }
        }
        // `literal_text` writes a string as `"` and its contents.
        Type::String => {
            let listed: Vec<&str> = column
                .iter()
                .filter_map(|shape| match shape {
                    Shape::Lit(text) => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            std::iter::once(String::new())
                .chain(('a'..='z').map(String::from))
                .find(|text| !listed.contains(&format!("\"{text}").as_str()))
                .map(|text| format!("\"{text}\""))
        }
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
pub(super) fn tuple_names(ty: &Type) -> String {
    let count = match ty.referent() {
        Type::Tuple(parts) => parts.len(),
        _ => 2,
    };
    (0..count)
        .map(|i| char::from(b'a' + (i % 26) as u8).to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Every name a list of field patterns binds, nested ones included.
fn pattern_binds(bindings: &[PatBinding]) -> Vec<(&str, Span)> {
    bindings.iter().flat_map(|b| b.pattern.binds()).collect()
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

/// Values earlier patterns of a `match` on an `int`, `string`, or `bool`
/// already match, to find a pattern that never could (`SFR-E0043`).
#[derive(Debug, Clone, Default)]
pub(super) struct Seen {
    /// Literals, as [`literal_text`] writes them (a set since the limits
    /// work: a `match` of 110,000 arms searched a list at every arm).
    keys: std::collections::HashSet<String>,
    /// `int` literals and ranges, both ends included (v0.42), merged into
    /// disjoint runs by their first value, two runs that touch made one,
    /// so whether a range is covered is one lookup.
    ints: std::collections::BTreeMap<i128, i128>,
}

impl Seen {
    /// Whether every value of `shape` is already matched: `Some(true)` for
    /// a literal written before, `Some(false)` for values covered by
    /// earlier literals and ranges together, `None` when some value is new.
    pub(super) fn already(&self, shape: &Shape, ints: bool) -> Option<bool> {
        match shape {
            Shape::Lit(key) if self.keys.contains(key) => Some(true),
            Shape::Lit(key) if ints => {
                let value = key.parse::<i128>().ok()?;
                self.covers(value, value).then_some(false)
            }
            Shape::Range(lo, hi) => self.covers(*lo, *hi).then_some(false),
            _ => None,
        }
    }

    pub(super) fn add(&mut self, shape: &Shape, ints: bool) {
        match shape {
            Shape::Lit(key) => {
                if ints {
                    if let Ok(value) = key.parse::<i128>() {
                        self.add_run(value, value);
                    }
                }
                self.keys.insert(key.clone());
            }
            Shape::Range(lo, hi) => self.add_run(*lo, *hi),
            _ => {}
        }
    }

    /// Add the run `lo..=hi`, merged with the runs it touches.
    fn add_run(&mut self, mut lo: i128, mut hi: i128) {
        if lo > hi {
            return;
        }
        // A run that starts before `lo` and reaches it.
        if let Some((&start, &end)) = self.ints.range(..=lo).next_back() {
            if end.saturating_add(1) >= lo {
                lo = start;
                hi = hi.max(end);
                self.ints.remove(&start);
            }
        }
        // Runs that start inside `lo..=hi + 1`.
        let touching: Vec<(i128, i128)> = self
            .ints
            .range(lo..=hi.saturating_add(1))
            .map(|(&s, &e)| (s, e))
            .collect();
        for (start, end) in touching {
            hi = hi.max(end);
            self.ints.remove(&start);
        }
        self.ints.insert(lo, hi);
    }

    pub(super) fn has(&self, key: &str) -> bool {
        self.keys.contains(key)
    }

    /// Whether the runs seen so far cover every `int` from `lo` to `hi`.
    fn covers(&self, lo: i128, hi: i128) -> bool {
        match self.ints.range(..=lo).next_back() {
            Some((_, &end)) => end >= hi,
            None => false,
        }
    }
}

/// The work, in rows looked at, that checking one `match` for missing
/// cases may take (limits). Past it the `match` is `SFR-E0046`.
pub(crate) const MAX_PATTERN_WORK: u64 = 1_000_000;
