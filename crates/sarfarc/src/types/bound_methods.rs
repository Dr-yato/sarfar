//! Bound methods and variant constructors as values (v0.65).
//!
//! `p.norm` without a call, where `norm` is a method of `p`'s type, is the
//! closure `fn(args) { p.norm(args) }`: the method's parameters after
//! `self`, with the receiver held by the value. The checker builds that
//! closure and checks it as any closure, so captures, the move checker, and
//! the interpreter need almost nothing new. How the receiver is held
//! follows `self`:
//!
//! - `self: &T`: a deep copy of the receiver's local, taken when the value
//!   is made ([`Capture::copied`]). The local is read, not moved, and may
//!   itself be a borrow. The method cannot change its receiver, so a copy
//!   behaves as a loan would while the value is made, and unlike a loan it
//!   may outlive the local: the value can be bound, returned, and stored.
//! - `self: T`: the local moves in, or is copied for a copy type, as any
//!   closure's capture. A borrow cannot be moved in (`SFR-E0060`).
//! - `self: &mut T`: the closure changes the local, so it holds a `&mut`
//!   loan of it under the rules of v0.62: the local must be `mut`
//!   (`SFR-E0033`), and the value may only be written straight as an
//!   argument for a call-only parameter (`SFR-E0088`).
//!
//! The receiver must be a local, or fields of one (`game.player.norm`), so
//! that what the value holds is decided when it is made; anything else,
//! such as `make().norm` or `points[0].norm`, is `SFR-E0091`, whose fix
//! binds it to a local first. The local the path starts from is what the
//! closure captures.
//!
//! Where the expected function type takes a parameter by value and the
//! method borrows it, the value takes it by value and lends it for the
//! call, as `Point.norm` does in `map` (v0.50).
//!
//! A variant with fields, `Shape.Circle`, is likewise the closure
//! `fn(r) { Shape.Circle(r: r) }`: a function of the fields in their
//! declared order. A generic enum's variant takes its type arguments from
//! the expected function type (`map(&xs, Option.Some)`), and is
//! `SFR-E0010` where nothing fixes them.
//!
//! The closure's parts that do not come from the source get spans that no
//! other expression has (the method's name, or a zero-width span after
//! it), since rewrites are keyed by span.

use super::closures::{infers, LambdaWant};
use super::generics::{substitute, vars_of, Subst};
use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

/// The receiver of the bound method being checked, handed to
/// `synth_lambda`, which marks its capture.
pub(super) struct BoundCapture {
    pub(super) root: String,
    pub(super) copied: bool,
    pub(super) text: String,
    /// The call it stands for, `c.bump()`, for messages.
    pub(super) call: String,
}

/// The local a place starts from: `p` in `p`, `p.a.b`.
fn place_root(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Name { name, .. } => Some(name),
        Expr::Field { recv, .. } => place_root(recv),
        _ => None,
    }
}

/// A closure parameter's name. `$` cannot start a SARFAR name, so it never
/// meets a local of the program.
fn hidden(name: &str) -> String {
    format!("${name}")
}

/// A method found for a bound value: its whole type (receiver first),
/// with the receiver's type arguments, and its parameter names.
struct Found {
    key: String,
    own: Type,
    names: Vec<String>,
}

impl Checker {
    /// The method `field` of a value of type `recv_ty`, when it has one
    /// that can be bound: a method (not an associated function) of a
    /// struct, an enum, a built-in type's trait, a `dyn`'s trait, or a type
    /// parameter's bound. A struct field of that name wins, as before.
    fn bindable(&self, recv_ty: &Type, field: &str) -> Option<Found> {
        let ty = recv_ty.referent();
        let owner = match ty {
            Type::Struct(name, _) => {
                let is_field = self
                    .structs
                    .get(name)
                    .is_some_and(|fields| fields.iter().any(|(f, _)| f == field));
                if is_field {
                    return None;
                }
                name.clone()
            }
            Type::Enum(name, _) => name.clone(),
            Type::Param(param) => {
                let (trait_name, sig) = self
                    .bounds_scope
                    .iter()
                    .filter(|(p, _)| p == param)
                    .find_map(|(_, t)| {
                        let info = self.traits.get(t)?;
                        let (_, sig) = info.methods.iter().find(|(m, _)| m == field)?;
                        Some((t.clone(), sig.clone()))
                    })?;
                let mut subst = Subst::new();
                subst.insert("Self".to_string(), ty.clone());
                return Some(Found {
                    key: format!("{trait_name}.{field}"),
                    own: substitute(&Type::Fn(sig.params, Box::new(sig.ret)), &subst),
                    names: self.trait_param_names(&trait_name, field),
                });
            }
            Type::Dyn(traits) => {
                let (trait_name, own, names) = self.trait_method_of(traits, field, ty)?;
                return Some(Found {
                    key: format!("{trait_name}.{field}"),
                    own,
                    names,
                });
            }
            Type::Map(..) | Type::Set(..) => return None,
            other => super::traits::builtin_impl_name(other)?.to_string(),
        };
        let key = method_key(&owner, field);
        if !self.self_methods.contains(&key) {
            return None;
        }
        let sig = self.functions.get(&key)?;
        let subst: Subst = match ty {
            Type::Struct(name, args) | Type::Enum(name, args) => self.args_subst(name, args),
            _ => Subst::new(),
        };
        let own = substitute(
            &Type::Fn(sig.params.clone(), Box::new(sig.ret.clone())),
            &subst,
        );
        Some(Found {
            names: self.param_names.get(&key).cloned().unwrap_or_default(),
            key,
            own,
        })
    }

    /// The type of a place, `p` or `p.a.b`, from the bindings in scope,
    /// without checking it; `None` when it is not a place of a local.
    fn place_type(&self, expr: &Expr) -> Option<Type> {
        match expr {
            Expr::Name { name, .. } => Some(self.lookup(name)?.ty),
            Expr::Field { recv, field, .. } => match self.place_type(recv)?.referent() {
                Type::Struct(name, args) => {
                    let fields = self.structs.get(name)?;
                    let (_, ty) = fields.iter().find(|(f, _)| f == field)?;
                    Some(substitute(ty, &self.args_subst(name, args)))
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// True when `value`, an argument of a generic call, is a bound method
    /// of a local's place: checked by [`Self::check_bound_against`].
    pub(super) fn names_bound_method(&self, value: &Expr) -> bool {
        let Expr::Field { recv, field, .. } = value else {
            return false;
        };
        if self.type_path(recv).is_some()
            || self.trait_path(recv).is_some()
            || self.enum_path(recv).is_some()
        {
            return false;
        }
        self.place_type(recv)
            .is_some_and(|ty| self.bindable(&ty, field).is_some())
    }

    /// The closure a bound method stands for, with the receiver's capture,
    /// where `want` is expected (an unknown part of it `Error`). `None`
    /// when `field` is no method that can be bound; `Some(Err(()))` after
    /// reporting `SFR-E0091`, or `SFR-E0101` for a method that returns
    /// nothing (v0.72).
    #[allow(clippy::type_complexity)]
    fn bound_lambda(
        &mut self,
        recv: &Expr,
        recv_ty: &Type,
        field: &str,
        field_span: Span,
        span: Span,
        want: Option<&Type>,
    ) -> Option<Result<(Expr, BoundCapture), ()>> {
        let found = self.bindable(recv_ty, field)?;
        let Type::Fn(params, ret) = &found.own else {
            return None;
        };
        let text = crate::pretty::expr_text(recv);
        // A method that returns nothing (v0.72) is not a value: every
        // function value has a result (`SFR-E0101`).
        if ret.is_nothing() {
            let fix = self.returns_nothing_fix(Some(&found.key));
            self.emit(
                ErrorId::NoValue,
                span,
                format!("`{text}.{field}` returns nothing, so it cannot be used as a value"),
                Some(format!("A function value always has a result, so only a method with a `-> type` can be bound. Call it where it is needed, `{text}.{field}(...)`. {fix}")),
                Some("a method with a result".into()),
                Some("nothing".into()),
            );
            return Some(Err(()));
        }
        let Some(root) = place_root(recv) else {
            // An element is copied out, never moved out of its array; an
            // element of a copied type, a `string` since v0.68, is copied
            // without `clone`.
            let lent = match recv {
                Expr::Index { .. } if !recv_ty.referent().is_copy() => {
                    format!("r := clone({text})")
                }
                _ => format!("r := {text}"),
            };
            self.emit(
                ErrorId::BoundReceiver,
                span,
                format!("`{text}.{field}` binds the method `{}` to `{text}`, which is not a local or a field of one", found.key),
                Some(format!(
                    "A bound method holds its receiver from when it is made, so the receiver is named by a local. Bind it first: `{lent}`, then use `r.{field}`."
                )),
                Some("local or field of a local".into()),
                None,
            );
            return Some(Err(()));
        };
        let wants: Option<&Vec<Type>> = match want.map(Type::referent) {
            Some(Type::Fn(wants, _)) if wants.len() + 1 == params.len() => Some(wants),
            _ => None,
        };
        let at = Span::new(field_span.end, field_span.end);
        let mut closure_params = Vec::new();
        let mut args = Vec::new();
        for (i, ty) in params.iter().enumerate().skip(1) {
            let base = found
                .names
                .get(i)
                .cloned()
                .unwrap_or_else(|| format!("a{i}"));
            let name = hidden(&base);
            let lent = wants
                .and_then(|w| w.get(i - 1))
                .is_some_and(|w| !w.is_ref());
            let written = if !vars_of(ty).is_empty() {
                None
            } else {
                match ty {
                    Type::Ref(inner) if lent => Some((**inner).clone()),
                    other => Some(other.clone()),
                }
            };
            closure_params.push(ClosureParam {
                name: name.clone(),
                name_span: at,
                ty: written,
                span: at,
            });
            let arg = Expr::Name { name, span: at };
            args.push(match ty {
                Type::Ref(_) | Type::RefMut(_) => Expr::Borrow {
                    mutable: matches!(ty, Type::RefMut(_)),
                    expr: Box::new(arg),
                    span: at,
                },
                _ => arg,
            });
        }
        let shown_args: Vec<String> = found
            .names
            .iter()
            .enumerate()
            .skip(1)
            .map(|(i, n)| match params.get(i) {
                Some(Type::Ref(_)) => format!("&{n}"),
                Some(Type::RefMut(_)) => format!("&mut {n}"),
                _ => n.clone(),
            })
            .collect();
        // A generic method's own type parameters come from the expected
        // function type, as for `Point.norm`-style values (v0.50).
        if wants.is_none() && closure_params.iter().any(|p| p.ty.is_none()) {
            let mut missing: Vec<String> = params.iter().skip(1).flat_map(vars_of).collect();
            missing.sort();
            missing.dedup();
            self.emit(
                ErrorId::NotAFunction,
                span,
                format!(
                    "the generic method `{}` cannot be bound here: nothing fixes its type parameter(s) {}",
                    found.key,
                    missing.join(", ")
                ),
                Some(format!(
                    "Bind it where a function type fixes them, as in `f: fn(...) -> ... := {text}.{field}` with the types you mean, or call it where it is needed: `{text}.{field}(...)`."
                )),
                None,
                Some("generic method".into()),
            );
            return Some(Err(()));
        }
        let ret = vars_of(ret).is_empty().then(|| (**ret).clone());
        let call = Expr::Call {
            callee: Box::new(Expr::Field {
                recv: Box::new(recv.clone()),
                field: field.to_string(),
                field_span,
                span: Span::new(recv.span().start, field_span.start),
            }),
            args,
            // Not `field_span`: the plain call's callee has that span.
            span: Span::new(field_span.start, field_span.start),
        };
        let lambda = Expr::Lambda {
            params: closure_params,
            ret,
            body: Block {
                stmts: vec![Stmt::Expr {
                    expr: call,
                    span: field_span,
                }],
                span,
            },
            captures: Vec::new(),
            span,
        };
        let bound = BoundCapture {
            root: root.to_string(),
            copied: matches!(params.first(), Some(Type::Ref(_))),
            text: format!("{text}.{field}"),
            call: format!("{text}.{field}({})", shown_args.join(", ")),
        };
        Some(Ok((lambda, bound)))
    }

    /// `recv.field` without a call, for `recv` of type `recv_ty` (checked
    /// already), where `expected` is expected. `None` when `field` is no
    /// method that can be bound, for the field rules and `SFR-E0073`.
    pub(super) fn bind_method(
        &mut self,
        recv: &Expr,
        recv_ty: &Type,
        field: &str,
        field_span: Span,
        span: Span,
        expected: Option<&Type>,
    ) -> Option<Type> {
        if let Some(name) = self.const_init.clone() {
            self.bindable(recv_ty, field)?;
            let text = crate::pretty::expr_text(recv);
            self.not_constant(
                span,
                &name,
                &format!("`{text}.{field}` is a bound method, which is a function"),
            );
            return Some(Type::Error);
        }
        let (lambda, bound) =
            match self.bound_lambda(recv, recv_ty, field, field_span, span, expected)? {
                Ok(built) => built,
                Err(()) => return Some(Type::Error),
            };
        let ty = self.synth_built(&lambda, Some(bound), expected);
        self.fn_value_types.insert(field_span, ty.clone());
        Some(ty)
    }

    /// A bound method as an argument of a generic call, against `pattern`,
    /// as [`Self::check_fn_value_against`] does for a method named through
    /// its type.
    pub(super) fn check_bound_against(
        &mut self,
        value: &Expr,
        pattern: &Type,
        subst: &mut Subst,
    ) -> bool {
        let Expr::Field {
            recv,
            field,
            field_span,
            span,
        } = value
        else {
            return false;
        };
        let recv_ty = self.check_expr(recv, None);
        if recv_ty == Type::Error {
            self.record_type(value, &Type::Error);
            return true;
        }
        let mut holes = subst.clone();
        for var in vars_of(pattern) {
            holes.entry(var).or_insert(Type::Error);
        }
        let want = substitute(pattern, &holes);
        match self.bound_lambda(recv, &recv_ty, field, *field_span, *span, Some(&want)) {
            Some(Ok((lambda, bound))) => {
                self.bound_capture = Some(bound);
                self.lambda_written = true;
                let ok = self.check_lambda_against(&lambda, pattern, subst);
                self.lambda_written = false;
                if let Some(ty) = self.types_by_span.get(span).cloned() {
                    self.fn_value_types.insert(*field_span, ty);
                }
                ok
            }
            Some(Err(())) => {
                self.record_type(value, &Type::Error);
                true
            }
            None => {
                // Not a method after all: check it as a field.
                let ty = self.field_type(recv_ty.referent(), field, *field_span);
                self.record_type(value, &ty);
                true
            }
        }
    }

    /// Check a built closure where `expected` is expected, with the
    /// receiver's capture if it binds a method.
    fn synth_built(
        &mut self,
        lambda: &Expr,
        bound: Option<BoundCapture>,
        expected: Option<&Type>,
    ) -> Type {
        let Expr::Lambda {
            params,
            ret,
            body,
            span,
            ..
        } = lambda
        else {
            return Type::Error;
        };
        let want = if infers(lambda) {
            self.lambda_want(expected, *span)
        } else {
            LambdaWant::Nothing
        };
        self.bound_capture = bound;
        // A closure the checker writes keeps its body in its rewrite: no
        // source holds it (limits; see `synth_lambda`).
        self.lambda_written = true;
        let ty = self.synth_lambda(params, ret, body, *span, want);
        self.lambda_written = false;
        self.bound_capture = None;
        ty
    }

    /// The closure that builds the variant `enum_name.variant` from its
    /// `fields`, in their declared order.
    fn variant_lambda(
        &self,
        enum_name: &str,
        recv_span: Span,
        variant: &str,
        fields: &[(String, Type)],
        field_span: Span,
        span: Span,
    ) -> Expr {
        let generic = !self
            .type_params
            .get(enum_name)
            .is_none_or(|params| params.is_empty());
        let at = Span::new(field_span.end, field_span.end);
        let params = fields
            .iter()
            .map(|(name, ty)| ClosureParam {
                name: hidden(name),
                name_span: at,
                ty: vars_of(ty).is_empty().then(|| ty.clone()),
                span: at,
            })
            .collect();
        let inits = fields
            .iter()
            .map(|(name, _)| FieldInit {
                name: name.clone(),
                name_span: at,
                value: Expr::Name {
                    name: hidden(name),
                    span: at,
                },
            })
            .collect();
        let literal = Expr::Struct {
            enum_name: Some((enum_name.to_string(), recv_span)),
            name: variant.to_string(),
            name_span: field_span,
            fields: inits,
            base: None,
            span: field_span,
        };
        Expr::Lambda {
            params,
            ret: (!generic).then(|| Type::Enum(enum_name.to_string(), Vec::new())),
            body: Block {
                stmts: vec![Stmt::Expr {
                    expr: literal,
                    span: field_span,
                }],
                span,
            },
            captures: Vec::new(),
            span,
        }
    }

    /// A generic variant's fields are taken by value, so a function type
    /// that lends one of them (`fn(&C) -> Option[C]`) is a type mismatch,
    /// said here rather than through the closure built for it, whose
    /// parameters have hidden names (added at integration).
    #[allow(clippy::too_many_arguments)]
    fn lends_a_field(
        &mut self,
        enum_name: &str,
        variant: &str,
        fields: &[(String, Type)],
        field_span: Span,
        wanted: &Type,
    ) -> bool {
        let generic = !self
            .type_params
            .get(enum_name)
            .is_none_or(|params| params.is_empty());
        let Type::Fn(params, ret) = wanted.referent() else {
            return false;
        };
        let lent = params
            .iter()
            .take(fields.len())
            .any(|p| matches!(p, Type::Ref(_) | Type::RefMut(_)));
        if !generic || !lent {
            return false;
        }
        let names: Vec<String> = fields.iter().map(|(n, _)| n.clone()).collect();
        let args: Vec<String> = names.iter().map(|n| format!("{n}: clone(x)")).collect();
        self.emit(
            ErrorId::TypeMismatch,
            field_span,
            format!("type mismatch: `{enum_name}.{variant}` takes its fields by value, but `{wanted}` lends them"),
            Some(if names.len() == 1 {
                format!(
                    "Build the variant from a copy in a closure: `fn(x) {{ {enum_name}.{variant}({}) }}`.",
                    args[0]
                )
            } else {
                format!("Write a closure that builds `{enum_name}.{variant}` from copies of the borrowed values.")
            }),
            Some(wanted.to_string()),
            Some(
                Type::Fn(
                    params.iter().map(|p| p.referent().clone()).collect(),
                    ret.clone(),
                )
                .to_string(),
            ),
        );
        true
    }

    /// `Shape.Circle` without its fields where a function, or nothing in
    /// particular, is expected: the function that builds it (v0.65).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn variant_value(
        &mut self,
        enum_name: &str,
        recv_span: Span,
        variant: &str,
        fields: &[(String, Type)],
        field_span: Span,
        span: Span,
        expected: Option<&Type>,
    ) -> Type {
        let params = self.type_params.get(enum_name).cloned().unwrap_or_default();
        if !params.is_empty() && !matches!(expected.map(Type::referent), Some(Type::Fn(..))) {
            let names: Vec<&str> = fields.iter().map(|(n, _)| n.as_str()).collect();
            let what = if params.len() == 1 {
                format!("its type parameter {}", params[0])
            } else {
                format!("its type parameters {}", params.join(", "))
            };
            self.emit(
                ErrorId::NotAFunction,
                field_span,
                format!("the variant `{enum_name}.{variant}` of a generic enum cannot be used as a value here: nothing fixes {what}"),
                Some(format!(
                    "Use it where a function type fixes {}, as in `f: fn({}) -> {enum_name}[...] := {enum_name}.{variant}` with the types you mean, or write the variant with its fields: `{enum_name}.{variant}({})`.",
                    params.join(", "),
                    fields.iter().map(|(_, t)| t.to_string()).collect::<Vec<_>>().join(", "),
                    names.iter().map(|n| format!("{n}: ...")).collect::<Vec<_>>().join(", ")
                )),
                None,
                Some("generic variant".into()),
            );
            return Type::Error;
        }
        if let Some(wanted) = expected {
            if self.lends_a_field(enum_name, variant, fields, field_span, wanted) {
                return Type::Error;
            }
        }
        if let Some(name) = self.const_init.clone() {
            self.not_constant(
                span,
                &name,
                &format!("`{enum_name}.{variant}` without its fields is a function that builds the variant"),
            );
            return Type::Error;
        }
        let lambda = self.variant_lambda(enum_name, recv_span, variant, fields, field_span, span);
        let ty = self.synth_built(&lambda, None, expected);
        self.fn_value_types.insert(field_span, ty.clone());
        ty
    }

    /// A variant with fields as an argument of a generic call, against
    /// `pattern` (v0.65).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_variant_against(
        &mut self,
        enum_name: &str,
        recv_span: Span,
        variant: &str,
        fields: &[(String, Type)],
        field_span: Span,
        span: Span,
        pattern: &Type,
        subst: &mut Subst,
    ) -> bool {
        if self.lends_a_field(enum_name, variant, fields, field_span, pattern) {
            return true;
        }
        let lambda = self.variant_lambda(enum_name, recv_span, variant, fields, field_span, span);
        self.lambda_written = true;
        let ok = self.check_lambda_against(&lambda, pattern, subst);
        self.lambda_written = false;
        if let Some(ty) = self.types_by_span.get(&span).cloned() {
            self.fn_value_types.insert(field_span, ty);
        }
        ok
    }
}
