//! `Map[K, V]` (v0.19). Keys are `int` or `string`. A map value moves like
//! an array. Its methods are built-ins named `Map.name`, which a program
//! cannot write itself; `m.insert(k, v)` becomes `Map.insert(&mut m, k, v)`,
//! so the borrow rules cover the receiver as they do for any call.

use super::generics::Subst;
use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

/// Map methods: name, whether `self` is `&mut`, and arguments after it.
const METHODS: &[(&str, bool, usize)] = &[
    ("insert", true, 2),
    ("remove", true, 1),
    ("get", false, 1),
    ("has", false, 1),
    ("len", false, 0),
    ("keys", false, 0),
    ("values", false, 0),
];

impl Checker {
    /// `int` and `string` keys, and `date` keys since v0.73: they have an
    /// order, so a map can keep its entries sorted and print the same way
    /// every time.
    pub(super) fn check_map_key(&mut self, key: &Type, span: Span) -> bool {
        match key {
            Type::Int | Type::String | Type::Date | Type::Error => true,
            // v0.76: keys are kept in order and listed by `keys()`.
            other if self.holds_secret(other) => {
                self.secret_key(span, other, "a map key");
                false
            }
            other => {
                self.emit(
                    ErrorId::TypeMismatch,
                    span,
                    format!("map keys must be `int`, `string`, or `date`, found `{other}`"),
                    Some("Use an `int`, `string`, or `date` key, for example an id, a name, or a day.".into()),
                    Some("int, string, or date".into()),
                    Some(other.to_string()),
                );
                false
            }
        }
    }

    pub(super) fn synth_map_literal(
        &mut self,
        entries: &[(Expr, Expr)],
        span: Span,
        expected: Option<&Type>,
    ) -> Type {
        // v0.75: a map that is itself joined with another joins its
        // values with the type it is given, which is not a declaration.
        let soft = std::mem::take(&mut self.hint_is_soft);
        let (mut key_ty, mut value_ty) = match expected.map(Type::referent) {
            Some(Type::Map(k, v)) => (Some((**k).clone()), Some((**v).clone())),
            _ => (None, None),
        };
        if entries.is_empty() {
            // The annotation was already reported.
            if expected == Some(&Type::Error) {
                return Type::Error;
            }
            // `{}` where a `Set` is expected is an empty set (v0.38).
            if let Some(Type::Set(elem)) = expected.map(Type::referent) {
                let elem = (**elem).clone();
                self.rewrites.insert(
                    span,
                    Expr::SetLit {
                        elems: Vec::new(),
                        span,
                    },
                );
                return Type::Set(Box::new(elem));
            }
            return match (key_ty, value_ty) {
                (Some(k), Some(v)) => Type::Map(Box::new(k), Box::new(v)),
                _ => {
                    self.emit(
                        ErrorId::GenericArgs,
                        span,
                        "cannot infer the key and value types of the empty map `{}`",
                        Some(
                            "Add a type annotation, for example `m: Map[string, int] := {}`."
                                .into(),
                        ),
                        None,
                        None,
                    );
                    Type::Error
                }
            };
        }
        let joined = soft || value_ty.is_none();
        for (key, value) in entries {
            let k = self.check_expr(key, key_ty.as_ref());
            if key_ty.is_none() && k != Type::Error && self.check_map_key(&k, key.span()) {
                key_ty = Some(k);
            }
            // v0.75: a value after the first is joined with those before
            // it, when no type was asked of the map.
            if let (true, Some(so_far)) = (joined, &value_ty) {
                value_ty = Some(self.check_joined(value, &so_far.clone()));
                continue;
            }
            let v = self.check_expr(value, value_ty.as_ref());
            if value_ty.is_none() && v != Type::Error {
                value_ty = Some(v);
            }
        }
        match (key_ty, value_ty) {
            (Some(k), Some(v)) => Type::Map(Box::new(k), Box::new(v)),
            _ => Type::Error,
        }
    }

    /// `m.name(args)` on a map: the built-in call it stands for, or the type
    /// to use after a diagnostic.
    pub(super) fn map_method(
        &mut self,
        recv: &Expr,
        recv_ty: Type,
        field: &str,
        field_span: Span,
        args: &[Expr],
        span: Span,
    ) -> Result<Expr, Type> {
        let Some(&(_, mutable, arity)) = METHODS.iter().find(|m| m.0 == field) else {
            // A built-in written as a method (v0.72), `m.to_string()`.
            if let Some(ty) = self.builtin_method(recv, &recv_ty, field, field_span, args, span) {
                return Err(ty);
            }
            let names: Vec<&str> = METHODS.iter().map(|m| m.0).collect();
            self.emit(
                ErrorId::NoSuchField,
                field_span,
                format!("a map has no method `{field}`"),
                Some(format!("Map methods: {}.", names.join(", "))),
                None,
                Some(field.to_string()),
            );
            for arg in args {
                let _ = self.check_loose(arg);
            }
            return Err(Type::Error);
        };
        if args.len() != arity {
            self.emit(
                ErrorId::Arity,
                span,
                format!(
                    "map method `{field}` expects {arity} argument(s), found {}",
                    args.len()
                ),
                Some(format!("Call it with {arity} argument(s).")),
                None,
                None,
            );
            for arg in args {
                let _ = self.check_loose(arg);
            }
            return Err(Type::Error);
        }
        let self_ty = if mutable {
            Type::RefMut(Box::new(Type::Error))
        } else {
            Type::Ref(Box::new(Type::Error))
        };
        let key = format!("Map.{field}");
        Ok(self.lowered_call(recv, recv_ty, &self_ty, false, field_span, &key, args, span))
    }

    /// Types of the `Map.*` built-ins. `args[0]` is the lent map.
    pub(super) fn synth_map_builtin(&mut self, which: Builtin, args: &[Expr]) -> Type {
        self.allow_borrow = true;
        let lent = self.check_expr(&args[0], None);
        self.allow_borrow = false;
        let (key, value) = match lent.referent() {
            Type::Map(k, v) => ((**k).clone(), (**v).clone()),
            _ => {
                for arg in &args[1..] {
                    let _ = self.check_loose(arg);
                }
                return Type::Error;
            }
        };
        let option = |ty: Type| Type::Enum("Option".into(), vec![ty]);
        match which {
            Builtin::MapInsert => {
                let _ = self.check_expr(&args[1], Some(&key));
                self.place_hint = Some(super::currency::Place::other(format!(
                    "a value of `{}`",
                    super::currency::lent_text(&args[0])
                )));
                let _ = self.check_expr(&args[2], Some(&value));
                option(value)
            }
            Builtin::MapRemove | Builtin::MapGet => {
                let _ = self.check_expr(&args[1], Some(&key));
                option(value)
            }
            Builtin::MapHas => {
                let _ = self.check_expr(&args[1], Some(&key));
                Type::Bool
            }
            Builtin::MapLen => Type::Int,
            Builtin::MapKeys => Type::Array(Box::new(key)),
            Builtin::MapValues => Type::Array(Box::new(value)),
            _ => Type::Error,
        }
    }
}

/// Learn map type arguments by unification (see `generics::unify`).
pub(super) fn unify_map(
    pattern: (&Type, &Type),
    actual: (&Type, &Type),
    subst: &mut Subst,
) -> bool {
    super::generics::unify(pattern.0, actual.0, subst)
        && super::generics::unify(pattern.1, actual.1, subst)
}
