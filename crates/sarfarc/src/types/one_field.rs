//! `Some(d)` (v0.81): in a pattern of a variant that has exactly one
//! field, a name alone, or `_`, stands for that field, so `Some(d)` is
//! `Some(value: d)`. A variant with two or more fields, and a struct, still
//! take the names of their fields: which of several fields a name means
//! would be a guess.
//!
//! `Some(None)` therefore tests for the variant `None`, as
//! `Some(value: None)` does. Before v0.81 every name that was not
//! the field's was an error (`SFR-E0043`), and five sorts still are,
//! because the name would match every value while reading as something else:
//!
//! - one that a local, a parameter, or a constant in scope has already
//!   (`Some(approved)`): it reads as a test for that value, and it is not
//!   known which of the two was meant, so the fix writes both;
//! - one letter away from the field's own name, in an arm that never uses
//!   it and does use the field's name for something declared outside: a
//!   typing mistake (`Circle(raduis) { radius * 2 }`), which would quietly
//!   compute with the other `radius` (where nothing else has the name,
//!   using it is `SFR-E0006`);
//! - one letter away from a variant of the field's enum;
//! - one that starts with a capital letter, as types, variants, and
//!   constants do, and is no variant without fields of the field's enum;
//! - one that is a variant with fields of any enum.

use super::user_types::Fields;
use super::{Checker, Type};
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

/// How many variants of an enum a name is compared with letter by letter,
/// so that checking stays linear in the size of a program.
const MAX_COMPARED: usize = 256;

/// What a lone name in a variant's pattern is.
pub(super) enum Lone {
    /// Not this form: check the fields as they are named.
    No,
    /// The one field, matched against the pattern (the name, or `_`).
    Field(String, Type),
    /// Refused and reported. The field's name, and whether the name was
    /// most likely meant to bind, so the variant counts as covered.
    Refused(String, bool),
}

/// A lone name one letter away from its field's name, while something else
/// of the field's name is in scope.
pub(super) struct NearField {
    variant: String,
    field: String,
    name: String,
    span: Span,
}

/// The pattern to write for `variant` with the one field `field`, when
/// what is written inside it names no field: `Some(d: x)` is
/// `Some(value: x)`, and `Some(a, b)` of a pair `Some(value: (a, b))`.
/// Several names for a value that is not a tuple of as many have no such
/// reading.
pub(super) fn one_field_fix(
    variant: &str,
    field: &str,
    ty: &Type,
    bindings: &[PatBinding],
) -> String {
    let inside = |b: &PatBinding| crate::pretty::pattern_text(&b.pattern);
    let pattern = match (bindings, ty.referent()) {
        ([binding], _) => inside(binding),
        (_, Type::Tuple(parts))
            if parts.len() == bindings.len() && bindings.iter().all(PatBinding::stands_alone) =>
        {
            let names: Vec<String> = bindings.iter().map(inside).collect();
            format!("({})", names.join(", "))
        }
        _ => {
            return format!(
                "`{variant}` has one field, `{field}`. Write one name for it: `{variant}({field})`."
            )
        }
    };
    format!("`{variant}` has one field, `{field}`. Write `{variant}({field}: {pattern})`.")
}

impl Checker {
    /// Collect the names of every constant and every variant, as declared,
    /// once they are registered.
    pub(super) fn note_names_that_test(&mut self) {
        let consts = self.consts.keys().map(|c| declared_name(c).to_string());
        self.const_names = consts.collect();
        let variants = self.enums.values().flatten().map(|(v, _)| v.clone());
        self.variant_names = variants.collect();
    }

    /// Whether `bindings`, the inside of a pattern of `variant` whose
    /// fields are `fields`, is a lone name or `_` for its one field.
    /// Records it for the later passes. `arm`: in a `match`, whose arms are
    /// looked at by [`Self::mistyped_fields`]; the names of a `for` or a
    /// `:=` pattern are judged here.
    pub(super) fn lone_name(
        &mut self,
        variant: &str,
        fields: &Fields,
        bindings: &[PatBinding],
        arm: bool,
    ) -> Lone {
        let ([(field, ty)], [binding]) = (&fields[..], bindings) else {
            return Lone::No;
        };
        if !binding.stands_alone() || binding.field == *field {
            return Lone::No;
        }
        // A closure is checked again once its types are known.
        self.one_field.remove(&binding.field_span);
        let (field, ty) = (field.clone(), ty.clone());
        let name = &binding.field;
        let near = binding.is_shorthand()
            && one_edit_apart(&field, name)
            && (self.lookup_quiet(&field).is_some() || self.consts.contains_key(&field));
        let refused = if !binding.is_shorthand() || self.unit_variant(&ty, name) {
            None
        } else if near && !arm {
            let (message, fix) = mistyped(variant, &field, name);
            Some((message, fix, true))
        } else {
            self.name_in_scope(variant, &field, &ty, name, arm)
                .or_else(|| self.misleading_name(variant, &field, &ty, name))
        };
        if near && arm && refused.is_none() {
            self.near_fields.push(NearField {
                variant: variant.to_string(),
                field: field.clone(),
                name: name.clone(),
                span: binding.field_span,
            });
        }
        if let Some((message, fix, binds)) = refused {
            self.emit(
                ErrorId::MatchPattern,
                binding.field_span,
                message,
                Some(fix),
                Some(field.clone()),
                Some(name.clone()),
            );
            return Lone::Refused(field, binds);
        }
        self.one_field.insert(binding.field_span, field.clone());
        Lone::Field(field, ty)
    }

    /// `SFR-E0043` for a name noted by [`Self::lone_name`] in the pattern of
    /// `arm` that the arm never uses, while it uses the field's own name.
    pub(super) fn mistyped_fields(&mut self, arm: &MatchArm) {
        let noted = std::mem::take(&mut self.near_fields);
        if noted.is_empty() {
            return;
        }
        let used = crate::contracts::names_in_arm(arm);
        for near in noted {
            if used.contains(&near.name) || !used.contains(&near.field) {
                continue;
            }
            let (message, fix) = mistyped(&near.variant, &near.field, &near.name);
            self.emit(
                ErrorId::MatchPattern,
                near.span,
                message,
                Some(fix),
                Some(near.field),
                Some(near.name),
            );
        }
    }

    /// Why `name` may not stand alone when something in scope has that
    /// name (v0.81): `Some(approved)` beside a parameter `approved` binds
    /// every value and reads as a test for one. The fix writes both: the
    /// test, where the two compare, and the binding.
    fn name_in_scope(
        &self,
        variant: &str,
        field: &str,
        ty: &Type,
        name: &str,
        arm: bool,
    ) -> Option<(String, String, bool)> {
        let other = self.lookup_quiet(name).map(|binding| binding.ty.referent());
        // Also a constant of a file reached through an import alias, which
        // is kept as `alias.name`.
        let constant = other.is_none() && self.const_names.contains(name);
        if other.is_none() && !constant {
            return None;
        }
        let what = if constant {
            "constant"
        } else {
            "name in scope"
        };
        let bind = format!("`{variant}({field}: {name})`");
        let other = other.or_else(|| self.consts.get(name));
        let compares = other.is_none_or(|other| {
            *other == Type::Error || other.without_currency() == ty.referent().without_currency()
        }) && !matches!(ty.referent(), Type::Fn(..) | Type::Dyn(_));
        // The guard's name must not hide one the arm may read.
        let (pattern, bound) = if self.lookup_quiet(field).is_some()
            || self.consts.contains_key(field)
            || field == name
        {
            let fresh = self.fresh_name(field);
            (format!("{variant}({field}: {fresh})"), fresh)
        } else {
            (format!("{variant}({field})"), field.to_string())
        };
        let fix = if arm && compares {
            format!("To test for the value of `{name}`, compare it in the arm's guard: `{pattern} if {bound} == {name}`. To bind the field under this name on purpose, hiding the other one: {bind}.")
        } else {
            format!("To bind the field under this name on purpose, hiding the other one, write {bind}; or give it a name of its own, `{variant}({field}: {})`.", self.fresh_name(name))
        };
        Some((
            format!("`{name}` is a {what} already: alone inside `{variant}(...)` it would bind any value, not test for the value of `{name}`"),
            fix,
            false,
        ))
    }

    /// Why `name` may not stand alone for `field` of `variant`: the
    /// message, the fix, and whether the name was meant to bind.
    fn misleading_name(
        &self,
        variant: &str,
        field: &str,
        ty: &Type,
        name: &str,
    ) -> Option<(String, String, bool)> {
        let variants: &[(String, Fields)] = match ty.referent() {
            Type::Enum(enum_name, _) => self.enums.get(enum_name).map_or(&[], |v| v),
            _ => &[],
        };
        // A variant of the field's enum that has fields.
        if let Some((_, inner)) = variants.iter().find(|(v, _)| v == name) {
            let names: Vec<&str> = inner.iter().map(|(f, _)| f.as_str()).collect();
            return Some((
                format!("`{name}` is a variant with fields, and a name alone inside `{variant}(...)` would bind every value"),
                format!("Test for the variant with its fields: `{variant}({field}: {name}({}))`.", names.join(", ")),
                false,
            ));
        }
        if let Some((near, inner)) = variants
            .iter()
            .take(MAX_COMPARED)
            .find(|(v, _)| one_edit_apart(v, name))
        {
            let pattern = if inner.is_empty() {
                near.clone()
            } else {
                let names: Vec<&str> = inner.iter().map(|(f, _)| f.as_str()).collect();
                format!("{near}({})", names.join(", "))
            };
            return Some((
                format!("`{}` has no variant `{name}`", ty.referent()),
                if reads_as_type(name) {
                    format!("Write the variant's name: `{variant}({field}: {pattern})`.")
                } else {
                    format!("Write the variant's name, `{variant}({field}: {pattern})`. If the name `{name}` is meant to bind the field, say so: `{variant}({field}: {name})`.")
                },
                false,
            ));
        }
        if self.variant_names.contains(name) || reads_as_type(name) {
            let listed: Vec<&str> = variants
                .iter()
                .take(MAX_COMPARED)
                .map(|(v, _)| v.as_str())
                .collect();
            let known = if listed.is_empty() {
                format!(
                    "The field `{field}` has the type `{}`, which has no variants.",
                    ty.referent()
                )
            } else {
                format!("The variants of `{field}` are: {}.", listed.join(", "))
            };
            return Some((
                format!("`{name}` is not a variant of the field `{field}` of `{variant}`, and reads as one"),
                format!("{known} To bind the field, write `{variant}({field})`, or a name that starts with a small letter."),
                false,
            ));
        }
        None
    }
}

/// Types, variants, and constants start with a capital letter.
fn reads_as_type(name: &str) -> bool {
    name.starts_with(|c: char| c.is_uppercase())
}

/// The message and the fix for `name` in place of the field's own name.
fn mistyped(variant: &str, field: &str, name: &str) -> (String, String) {
    (
        format!("`{variant}` has no field `{name}`; its one field is `{field}`, and `{field}` here is another one, declared outside this pattern"),
        format!("Write the field's name, `{variant}({field})`. If the name `{name}` is meant, say so: `{variant}({field}: {name})`."),
    )
}

/// Whether two names of at least four characters differ by one letter put
/// in, left out, or changed, or by two neighbors swapped.
fn one_edit_apart(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().min(b.len()) < 4 || a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[start..], &b[start..]);
    let end = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (a, b) = (&a[..a.len() - end], &b[..b.len() - end]);
    match (a, b) {
        ([_], [] | [_]) | ([], [_]) => true,
        ([x, y], [z, w]) => x == w && y == z,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::one_edit_apart;

    #[test]
    fn one_letter_or_one_swap_is_a_typing_mistake() {
        for (a, b) in [
            ("radius", "raduis"),
            ("radius", "radus"),
            ("radius", "radiuss"),
            ("value", "valve"),
            ("rate", "date"),
            ("Pending", "Pendng"),
        ] {
            assert!(one_edit_apart(a, b), "{a} {b}");
            assert!(one_edit_apart(b, a), "{b} {a}");
        }
        for (a, b) in [
            ("value", "value"),
            ("value", "val"),
            ("value", "v"),
            ("error", "err"),
            ("n", "m"),
            ("day", "days"),
            ("radius", "suidar"),
            ("abcd", "badc"),
        ] {
            assert!(!one_edit_apart(a, b), "{a} {b}");
        }
    }
}
