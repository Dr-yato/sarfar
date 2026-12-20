//! `Set[T]` (v0.38). Values are `int` or `string`, like map keys, so a set
//! keeps them sorted and prints the same way every time. A set moves like
//! a map. Its methods are built-ins named `Set.name`; `s.insert(x)` becomes
//! `Set.insert(&mut s, x)`, so the borrow rules cover the receiver.

use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

/// Set methods: name, whether `self` is `&mut`, and arguments after it.
const METHODS: &[(&str, bool, usize)] = &[
    ("insert", true, 1),
    ("remove", true, 1),
    ("has", false, 1),
    ("len", false, 0),
    ("values", false, 0),
    ("union", false, 1),
    ("intersection", false, 1),
    ("difference", false, 1),
];

impl Checker {
    /// `int` and `string` values, and `date` values since v0.73: they have
    /// an order.
    pub(super) fn check_set_elem(&mut self, elem: &Type, span: Span) -> bool {
        match elem {
            Type::Int | Type::String | Type::Date | Type::Error => true,
            // v0.76: a set keeps its values in order.
            other if self.holds_secret(other) => {
                self.secret_key(span, other, "a set value");
                false
            }
            other => {
                self.emit(
                    ErrorId::TypeMismatch,
                    span,
                    format!("set values must be `int`, `string`, or `date`, found `{other}`"),
                    Some(
                        "Use `int`, `string`, or `date` values, for example ids, names, or days."
                            .into(),
                    ),
                    Some("int, string, or date".into()),
                    Some(other.to_string()),
                );
                false
            }
        }
    }

    /// `{a, b, ...}`: every value of one type, the expected one if known.
    pub(super) fn synth_set_literal(
        &mut self,
        elems: &[Expr],
        span: Span,
        expected: Option<&Type>,
    ) -> Type {
        let mut elem_ty = match expected.map(Type::referent) {
            Some(Type::Set(elem)) => Some((**elem).clone()),
            _ => None,
        };
        let mut ok = true;
        for elem in elems {
            let ty = self.check_expr(elem, elem_ty.as_ref());
            if ty == Type::Error {
                ok = false;
                continue;
            }
            // The first value decides the type; a bad one is reported once.
            if elem_ty.is_none() && ok {
                if self.check_set_elem(&ty, elem.span()) {
                    elem_ty = Some(ty);
                } else {
                    ok = false;
                }
            }
        }
        match elem_ty {
            Some(elem) if ok => Type::Set(Box::new(elem)),
            Some(_) => Type::Error,
            None => {
                if elems.is_empty() {
                    self.emit(
                        ErrorId::GenericArgs,
                        span,
                        "cannot infer the value type of an empty set",
                        Some("Add a type annotation, for example `s: Set[int] := {}`.".into()),
                        None,
                        None,
                    );
                }
                Type::Error
            }
        }
    }

    /// `s.name(args)` on a set: the built-in call it stands for, or the type
    /// to use after a diagnostic.
    pub(super) fn set_method(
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
                format!("a set has no method `{field}`"),
                Some(format!("Set methods: {}.", names.join(", "))),
                None,
                Some(field.to_string()),
            );
            for arg in args {
                let _ = self.check_expr(arg, None);
            }
            return Err(Type::Error);
        };
        if args.len() != arity {
            self.emit(
                ErrorId::Arity,
                span,
                format!(
                    "set method `{field}` expects {arity} argument(s), found {}",
                    args.len()
                ),
                Some(format!("Call it with {arity} argument(s).")),
                None,
                None,
            );
            for arg in args {
                let _ = self.check_expr(arg, None);
            }
            return Err(Type::Error);
        }
        let self_ty = if mutable {
            Type::RefMut(Box::new(Type::Error))
        } else {
            Type::Ref(Box::new(Type::Error))
        };
        let key = format!("Set.{field}");
        Ok(self.lowered_call(recv, recv_ty, &self_ty, false, field_span, &key, args, span))
    }

    /// Types of the `Set.*` built-ins. `args[0]` is the lent set.
    pub(super) fn synth_set_builtin(&mut self, which: Builtin, args: &[Expr]) -> Type {
        self.allow_borrow = true;
        let lent = self.check_expr(&args[0], None);
        self.allow_borrow = false;
        let elem = match lent.referent() {
            Type::Set(elem) => (**elem).clone(),
            _ => {
                for arg in &args[1..] {
                    let _ = self.check_expr(arg, None);
                }
                return Type::Error;
            }
        };
        let set = Type::Set(Box::new(elem.clone()));
        match which {
            Builtin::SetInsert | Builtin::SetRemove | Builtin::SetHas => {
                let _ = self.check_expr(&args[1], Some(&elem));
                Type::Bool
            }
            Builtin::SetLen => Type::Int,
            Builtin::SetValues => Type::Array(Box::new(elem)),
            // The other set is borrowed: `a.union(&b)`.
            Builtin::SetUnion | Builtin::SetIntersection | Builtin::SetDifference => {
                self.allow_borrow = true;
                let _ = self.check_expr(&args[1], Some(&Type::Ref(Box::new(set.clone()))));
                self.allow_borrow = false;
                set
            }
            _ => Type::Error,
        }
    }
}
