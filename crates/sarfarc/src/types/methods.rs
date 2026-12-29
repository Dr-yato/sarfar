//! `impl` blocks (v0.14): methods and associated functions.
//!
//! Each function in `impl T` is registered as a plain function named `T.name`
//! (a dot cannot appear in a SARFAR name, so it never collides). A call
//! `value.name(args)` is type-checked as `T.name(receiver, args)`, where the
//! receiver is `&value`, `&mut value`, or `value` as the method's `self`
//! parameter says. The rewritten call is recorded in `rewrites`, and
//! [`super::desugar`] applies it, so the move checker and the interpreter see
//! ordinary calls and every borrow rule applies to receivers unchanged.

use super::{Checker, FuncSig};
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

impl Checker {
    /// Register every function of every `impl` block under `Type.name`.
    pub(super) fn register_impls(&mut self, program: &Program) {
        for item in &program.items {
            let Item::Impl(block) = item else {
                continue;
            };
            if !self.impl_target_known(block) {
                continue;
            }
            let impl_ty = self.impl_self_type(&block.type_name);
            let outer_self = self.self_ty.replace(impl_ty.clone());
            if self.claim_trait_impl(block) {
                for method in &block.methods {
                    self.register_method(&block.type_name, method);
                }
                self.check_conformance(block, &impl_ty);
            }
            self.self_ty = outer_self;
        }
    }

    fn impl_target_known(&mut self, block: &ImplBlock) -> bool {
        let name = &block.type_name;
        if self.structs.contains_key(name) || self.enums.contains_key(name) {
            return true;
        }
        // A built-in type may implement a trait (v0.29), but has no
        // methods of its own.
        if super::traits::builtin_impl_type(name).is_some() {
            if block.trait_name.is_some() {
                return true;
            }
            self.emit(
                ErrorId::UnknownType,
                block.type_span,
                format!("the built-in type `{name}` has no `impl` block of its own"),
                Some(format!(
                    "Declare a trait with the methods and implement it: `impl Trait for {name} {{ ... }}`."
                )),
                None,
                None,
            );
            return false;
        }
        // `range` (v0.58) is built in, but implements no trait yet.
        if name == "range" {
            self.emit(
                ErrorId::UnknownType,
                block.type_span,
                "the built-in type `range` cannot have an `impl` block".to_string(),
                Some("Pass the range to a function instead, `describe(r: range) -> string { ... }`, or keep it in a struct, which can implement the trait.".into()),
                None,
                None,
            );
            return false;
        }
        self.emit(
            ErrorId::UnknownType,
            block.type_span,
            format!("unknown type `{name}` in `impl`"),
            Some(format!(
                "Declare `struct {name} {{ ... }}` or `enum {name} {{ ... }}` first. Only structs and enums can have methods."
            )),
            None,
            None,
        );
        false
    }

    fn register_method(&mut self, type_name: &str, method: &Function) {
        // `to_json` and `from_json` always mean the built-in (v0.77).
        // It is registered all the same, so the one error stands alone;
        // nothing runs.
        let _ = self.reserved_json_method(type_name, &method.name, method.name_span);
        let key = method_key(type_name, &method.name);
        let is_variant = self
            .enums
            .get(type_name)
            .is_some_and(|variants| variants.iter().any(|(v, _)| *v == method.name));
        // A method the prelude gives the type cannot be replaced (v0.74).
        if self.prelude_methods.contains(&key) {
            self.emit(
                ErrorId::DuplicateDef,
                method.name_span,
                format!(
                    "`{type_name}` already has the method `{}`, from the prelude, and a program cannot replace it",
                    method.name
                ),
                Some(format!(
                    "Remove this method and call the prelude's, or give yours another name, for example `{}_of`. A program may add methods to `{type_name}`, not change the ones it has.",
                    method.name
                )),
                None,
                None,
            );
            return;
        }
        if crate::prelude::in_prelude(method.name_span.start.line) {
            self.prelude_methods.insert(key.clone());
        }
        if self.functions.contains_key(&key) || is_variant {
            let what = if is_variant {
                "a variant"
            } else {
                "a function"
            };
            self.emit(
                ErrorId::DuplicateDef,
                method.name_span,
                format!("`{type_name}` already has {what} named `{}`", method.name),
                Some("Rename one of them. Variants, methods, and associated functions of a type share one namespace.".into()),
                None,
                None,
            );
            return;
        }
        let (params, ret) = self.method_signature(type_name, method);
        self.check_self_param(type_name, method, params.first());
        if method.params.first().is_some_and(|p| p.name == "self") {
            self.self_methods.insert(key.clone());
        }
        self.param_names.insert(
            key.clone(),
            method.params.iter().map(|p| p.name.clone()).collect(),
        );
        self.headers.insert(key.clone(), super::header(method));
        let bounds = method
            .bounds
            .iter()
            .map(|b| (b.param.clone(), b.trait_name.clone()))
            .collect();
        self.functions.insert(
            key,
            FuncSig {
                params,
                ret,
                bounds,
            },
        );
    }

    /// Parameter and return types of an `impl` function, resolved quietly:
    /// the item's own check reports their errors once. The type's own
    /// parameters are in scope, and `Self` is the implementing type.
    pub(super) fn method_signature(
        &mut self,
        type_name: &str,
        method: &Function,
    ) -> (Vec<Type>, Type) {
        let mut names = self.type_params.get(type_name).cloned().unwrap_or_default();
        for (name, span) in &method.type_params {
            if names.contains(name) {
                self.emit(
                    ErrorId::DuplicateDef,
                    *span,
                    format!("type parameter `{name}` is already a parameter of `{type_name}`"),
                    Some(format!("`{name}` is in scope in every `impl {type_name}` function. Use it as it is, or pick another name.")),
                    None,
                    None,
                );
                continue;
            }
            names.push(name.clone());
        }
        self.with_type_scope(&names, |cx| {
            let params = method
                .params
                .iter()
                .map(|p| cx.resolve_type_quiet(&p.ty))
                .collect();
            (params, cx.resolve_type_quiet(&method.ret))
        })
    }

    /// `self` must come first, with type `T`, `&T`, or `&mut T` (`SFR-E0045`).
    fn check_self_param(&mut self, type_name: &str, method: &Function, first: Option<&Type>) {
        for (i, param) in method.params.iter().enumerate() {
            if param.name != "self" {
                continue;
            }
            let ok_type = i == 0
                && first.is_some_and(|ty| match ty.referent() {
                    Type::Struct(n, _) | Type::Enum(n, _) => n == type_name,
                    Type::Error => true,
                    other => {
                        super::traits::builtin_impl_name(other).is_some_and(|n| n == type_name)
                    }
                });
            if !ok_type {
                self.emit(
                    ErrorId::InvalidImpl,
                    param.span,
                    format!("`self` must be the first parameter, with type `{type_name}`, `&{type_name}`, or `&mut {type_name}`"),
                    Some(format!("Write `self: &{type_name}` to read the value, `self: &mut {type_name}` to change it, or `self: {type_name}` to take it.")),
                    Some(format!("&{type_name}")),
                    Some(param.ty.to_string()),
                );
            }
        }
    }

    /// Check the bodies of every `impl` function, named `Type.name`.
    pub(super) fn check_impl(&mut self, block: &ImplBlock) {
        let builtin = block.trait_name.is_some()
            && super::traits::builtin_impl_type(&block.type_name).is_some();
        if !self.structs.contains_key(&block.type_name)
            && !self.enums.contains_key(&block.type_name)
            && !builtin
        {
            return;
        }
        let names = self
            .type_params
            .get(&block.type_name)
            .cloned()
            .unwrap_or_default();
        let impl_ty = self.impl_self_type(&block.type_name);
        self.check_impl_contracts(block, &impl_ty);
        let outer_self = self.self_ty.replace(impl_ty);
        for method in &block.methods {
            let mut func = method.clone();
            func.name = method_key(&block.type_name, &method.name);
            self.with_type_scope(&names, |cx| cx.check_function(&func));
        }
        self.self_ty = outer_self;
    }

    /// For a call whose callee is `recv.name`: the plain call it stands for,
    /// or the type to use after a diagnostic. `None` when `recv.name(...)` is
    /// not a method or associated-function call (an enum variant, or not a
    /// field callee at all).
    pub(super) fn method_call(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        span: Span,
    ) -> Option<Result<Expr, Type>> {
        let Expr::Field {
            recv,
            field,
            field_span,
            ..
        } = callee
        else {
            return None;
        };
        // `Type.name(...)`: an associated function, unless it names a variant.
        if let Some(type_name) = self.type_path(recv) {
            let is_variant = self
                .enums
                .get(&type_name)
                .is_some_and(|variants| variants.iter().any(|(v, _)| v == field));
            if is_variant {
                return None;
            }
            let key = method_key(&type_name, field);
            if !self.functions.contains_key(&key) {
                self.no_method(&type_name, field, *field_span, args);
                return Some(Err(Type::Error));
            }
            return Some(Ok(plain_call(key, *field_span, args.to_vec(), span)));
        }
        // `Trait.name(...)` (v0.56): a trait's method is called on a value.
        if let Some(trait_name) = self.trait_path(recv) {
            self.trait_method_call(&trait_name, field, callee.span(), args);
            return Some(Err(Type::Error));
        }
        let recv_ty = self.check_expr(recv, None);
        // `value.to_json()` (v0.77) is the built-in whatever the value
        // is: no trait can declare the method, so a type parameter or a
        // `dyn` value gets the built-in's own refusal (`SFR-E0114`).
        if matches!(recv_ty.referent(), Type::Param(_) | Type::Dyn(_))
            && Builtin::from_name(field).is_some_and(Builtin::is_json)
        {
            if let Some(ty) = self.builtin_method(recv, &recv_ty, field, *field_span, args, span) {
                return Some(Err(ty));
            }
        }
        let type_name = match recv_ty.referent() {
            Type::Error => {
                self.check_args_untyped(args);
                return Some(Err(Type::Error));
            }
            Type::Struct(name, _) | Type::Enum(name, _) => name.clone(),
            // `d.year()` and `d.add_days(3)` (v0.73 with v0.72): a date
            // built-in written as a method is the call `year(d)`, unless an
            // `impl` gives `date` a method of that name; both are found
            // below, through the trait-impl name `date`.
            // Trait methods of a built-in type (v0.29): `int.show`.
            other if super::traits::builtin_impl_name(other).is_some() => {
                super::traits::builtin_impl_name(other)
                    .unwrap_or_default()
                    .to_string()
            }
            // A type parameter has the methods of its bounds (v0.23).
            Type::Param(param) => {
                let param = param.clone();
                return Some(self.bound_method(
                    recv,
                    recv_ty,
                    &param,
                    field,
                    *field_span,
                    args,
                    span,
                ));
            }
            // A `dyn` has the methods of its traits, dispatched when the
            // program runs (v0.56).
            Type::Dyn(traits) => {
                let traits = traits.clone();
                return Some(self.dyn_method(
                    recv,
                    recv_ty,
                    &traits,
                    field,
                    *field_span,
                    args,
                    span,
                ));
            }
            // Maps have built-in methods (v0.19).
            // Sets have built-in methods too (v0.38).
            Type::Set(..) => {
                return Some(self.set_method(
                    recv,
                    recv_ty.clone(),
                    field,
                    *field_span,
                    args,
                    span,
                ));
            }
            Type::Map(..) => {
                return Some(self.map_method(
                    recv,
                    recv_ty.clone(),
                    field,
                    *field_span,
                    args,
                    span,
                ));
            }
            // A range (v0.58) is used through built-in functions, as an
            // array is.
            Type::Range => {
                if let Some(ty) =
                    self.builtin_method(recv, &recv_ty, field, *field_span, args, span)
                {
                    return Some(Err(ty));
                }
                let r = crate::pretty::expr_text(recv);
                self.emit(
                    ErrorId::NoSuchField,
                    *field_span,
                    format!("a range has no method `{field}`"),
                    Some(format!("Call a built-in with the range first: `len({r})`, `contains({r}, n)`, `step({r}, n)`, or `to_array({r})`. Its fields are `{r}.start`, `{r}.end`, and `{r}.step`.")),
                    None,
                    Some(field.to_string()),
                );
                self.check_args_untyped(args);
                return Some(Err(Type::Error));
            }
            other => {
                let other = other.to_string();
                if let Some(ty) =
                    self.builtin_method(recv, &recv_ty, field, *field_span, args, span)
                {
                    return Some(Err(ty));
                }
                self.no_method_of(recv, &recv_ty, &other, field, *field_span, args);
                return Some(Err(Type::Error));
            }
        };
        let key = method_key(&type_name, field);
        if !self.functions.contains_key(&key) {
            // `b.on_press(x)` calls the function stored in a field (v0.25).
            if self.fn_field(&type_name, field) {
                self.pretyped.insert(recv.span(), recv_ty);
                return Some(Err(self.synth_apply(callee, args, span)));
            }
            // A built-in written as a method (v0.72): a declared method,
            // found above, always wins.
            if let Some(ty) = self.builtin_method(recv, &recv_ty, field, *field_span, args, span) {
                return Some(Err(ty));
            }
            self.no_method_of(recv, &recv_ty, &type_name, field, *field_span, args);
            return Some(Err(Type::Error));
        }
        if !self.self_methods.contains(&key) {
            self.emit(
                ErrorId::NoSuchField,
                *field_span,
                format!("`{type_name}.{field}` is an associated function, not a method"),
                Some(format!("Call it as `{type_name}.{field}(...)`.")),
                None,
                None,
            );
            self.check_args_untyped(args);
            return Some(Err(Type::Error));
        }
        Some(self.finish_method_call(
            recv,
            recv_ty,
            &format!("{type_name}.{field}"),
            &key,
            *field_span,
            args,
            span,
        ))
    }

    /// `recv.name(args)` where the type of `recv` declares no method
    /// `name` and `name` is a built-in function whose first parameter
    /// accepts `recv` (v0.72): the call `name(recv, args)`, checked as
    /// that call is, and recorded as its rewrite. A built-in that changes
    /// its first argument (`push`, `pop`, `sort`, `reverse`) lends the
    /// receiver as `&mut`, as a `self: &mut T` method does, so the
    /// receiver must be a `mut` place. Returns the call's type, or `None`
    /// when `name` is no such built-in: one the program declares a
    /// function or type over is not the built-in anywhere.
    pub(super) fn builtin_method(
        &mut self,
        recv: &Expr,
        recv_ty: &Type,
        field: &str,
        field_span: Span,
        args: &[Expr],
        span: Span,
    ) -> Option<Type> {
        let which = Builtin::from_name(field)?;
        if self.functions.contains_key(field)
            || self.structs.contains_key(field)
            || self.enums.contains_key(field)
            || !(super::builtins::is_method_of(which, recv_ty.referent())
                // v0.76 review: a value that holds secrets has the method
                // forms its type would have without them, so `xs.join(",")`
                // of secrets is refused as `join(xs, ",")` is (`SFR-E0117`),
                // not as a missing method.
                || (self.holds_secret(recv_ty)
                    && super::builtins::is_method_of(
                        which,
                        recv_ty.without_secrets().referent(),
                    )))
        {
            return None;
        }
        // The same counts as the call `name(recv, args)`: a call that
        // leaves out only its rounding (v0.70), or `ratio`'s places and
        // rounding (v0.71), is checked as that call and is `SFR-E0098`.
        let fewest = which.fewest_args();
        let most = which.max_arity();
        if args.len() + 1 < fewest || args.len() + 1 > most {
            let known = [Some(recv_ty.referent().clone())];
            let (params, _) = super::builtin_signature(which, &known, false);
            let rest: Vec<String> = params
                .iter()
                .skip(1)
                .map(|(name, ty)| format!("{name}: {ty}"))
                .collect();
            self.emit(
                ErrorId::Arity,
                span,
                format!(
                    "`{field}` expects {} argument(s) after the receiver, found {}",
                    if most > which.arity() {
                        format!("{} or {}", which.arity() - 1, most - 1)
                    } else {
                        params.len().saturating_sub(1).to_string()
                    },
                    args.len()
                ),
                Some(format!(
                    "As a method, the built-in `{field}` takes its first argument before the dot: `{}.{field}({})`.",
                    crate::pretty::expr_text(recv),
                    rest.join(", ")
                )),
                None,
                None,
            );
            self.check_args_untyped(args);
            return Some(Type::Error);
        }
        // A built-in that changes its receiver needs one with a name
        // (`SFR-E0032`): what it did to a temporary would be lost.
        let named = place_parts(recv).is_some_and(|(root, _, _)| {
            self.lookup(root).is_some() || self.consts.contains_key(root)
        });
        if !which.reads_only() && !named && self.borrow_ret(recv).is_none() {
            let text = crate::pretty::expr_text(recv);
            let written: Vec<String> = args.iter().map(crate::pretty::expr_text).collect();
            self.emit(
                ErrorId::BorrowPosition,
                recv.span(),
                format!("`{field}` changes its receiver, which must be a named `mut` value, not `{text}`"),
                Some(format!(
                    "Bind the value first, `mut tmp := {text}`, then call `tmp.{field}({})`.",
                    written.join(", ")
                )),
                Some("name".into()),
                None,
            );
            self.check_args_untyped(args);
            return Some(Type::Error);
        }
        // A built-in that reads its first argument reads the receiver,
        // also one a call returned as a borrow: the value is copied out.
        // One that changes it takes a `&mut` loan: a returned borrow is
        // passed on as it is, as to a method, and a place is lent.
        let (receiver, seen) = match self.borrow_ret(recv) {
            _ if which.reads_only() => (recv.clone(), recv_ty.clone()),
            Some(Type::Ref(_)) => (recv.clone(), Type::Ref(Box::new(recv_ty.clone()))),
            Some(Type::RefMut(_)) => (recv.clone(), Type::RefMut(Box::new(recv_ty.clone()))),
            _ => (
                Expr::Borrow {
                    mutable: true,
                    expr: Box::new(recv.clone()),
                    // As for a method's receiver: `recv.name` is never
                    // typed itself, so its span is free for the borrow.
                    span: Span::new(recv.span().start, field_span.end),
                },
                recv_ty.clone(),
            ),
        };
        self.pretyped.insert(recv.span(), seen);
        let mut all = Vec::with_capacity(args.len() + 1);
        all.push(receiver);
        all.extend(args.iter().cloned());
        let ty = self.synth_builtin(which, &all, span, None);
        self.pretyped.remove(&recv.span());
        let mut plain = plain_call(field.to_string(), field_span, all, span);
        super::desugar::hollow_receiver(&mut plain, recv);
        self.rewrites.insert(span, plain);
        Some(ty)
    }

    /// `SFR-E0040` for `recv.name(args)` on a value. When `name` is a
    /// function that would take `recv` first, the fix is that call as it
    /// would be written (v0.72); when it is the program's own function
    /// over a built-in's name, the fix says what took the built-in away.
    pub(super) fn no_method_of(
        &mut self,
        recv: &Expr,
        recv_ty: &Type,
        type_name: &str,
        field: &str,
        span: Span,
        args: &[Expr],
    ) {
        // v0.76: a secret has no methods but `mask`; one that would read
        // it is refused as a read, and `s.reveal()` is the call.
        if let Type::Secret(_) = recv_ty.referent() {
            let text = crate::pretty::expr_text(recv);
            if field == "reveal" {
                self.emit(
                    ErrorId::NoSuchField,
                    span,
                    format!("type `{type_name}` has no method `reveal`"),
                    Some(format!("Write the call `reveal({text})`, the one spelling a reviewer searches for, and declare `@allow(reveal)` at the top of this file.")),
                    None,
                    Some(field.to_string()),
                );
            } else {
                self.secret_read(recv, recv_ty.referent(), &format!("`.{field}()`"));
            }
            self.check_args_untyped(args);
            return;
        }
        let Some(sig) = self.functions.get(field).cloned() else {
            return self.no_method(type_name, field, span, args);
        };
        let fix = match self.plain_call_text(recv, recv_ty, field, &sig, args) {
            Some(call) => format!(
                "`{field}` is a function, not a method of `{type_name}`: call it as `{call}`."
            ),
            None => {
                let declared = self
                    .headers
                    .get(field)
                    .cloned()
                    .unwrap_or_else(|| field.to_string());
                let hidden = if Builtin::from_name(field).is_some() {
                    format!(" It takes the place of the built-in `{field}` everywhere in the program, so `{field}` has no method form: give the function another name to have the built-in back.")
                } else {
                    String::new()
                };
                format!("`{field}` is the function `{declared}`, not a method of `{type_name}`, and it does not take a `{type_name}` and {} more argument(s).{hidden}", args.len())
            }
        };
        self.emit(
            ErrorId::NoSuchField,
            span,
            format!("type `{type_name}` has no method or associated function `{field}`"),
            Some(fix),
            None,
            Some(field.to_string()),
        );
        self.check_args_untyped(args);
    }

    /// `name(recv, args)` as it would be written, when the function `sig`
    /// takes that many arguments and its first parameter accepts `recv`:
    /// by value, as a place lent to a `&T`, or as `&mut recv`.
    fn plain_call_text(
        &self,
        recv: &Expr,
        recv_ty: &Type,
        name: &str,
        sig: &FuncSig,
        args: &[Expr],
    ) -> Option<String> {
        let first = sig.params.first()?;
        if sig.params.len() != args.len() + 1 {
            return None;
        }
        let mut subst = super::generics::Subst::new();
        if !super::generics::unify(first.referent(), recv_ty.referent(), &mut subst) {
            return None;
        }
        let text = crate::pretty::expr_text(recv);
        let receiver = match first {
            Type::RefMut(_) => format!("&mut {text}"),
            Type::Ref(_) if !self.is_lendable(recv) => return None,
            _ => text,
        };
        let mut written = vec![receiver];
        written.extend(args.iter().map(crate::pretty::expr_text));
        Some(format!("{name}({})", written.join(", ")))
    }

    /// The arity check and the plain call for `recv.name(args)`, where `key`
    /// is the registered function that takes the receiver first.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn finish_method_call(
        &mut self,
        recv: &Expr,
        recv_ty: Type,
        shown: &str,
        key: &str,
        field_span: Span,
        args: &[Expr],
        span: Span,
    ) -> Result<Expr, Type> {
        let Some(sig) = self.functions.get(key) else {
            self.check_args_untyped(args);
            return Err(Type::Error);
        };
        let Some(self_ty) = sig.params.first().cloned() else {
            self.check_args_untyped(args);
            return Err(Type::Error);
        };
        let (ret, count) = (sig.ret.clone(), sig.params.len());
        if args.len() + 1 != count {
            self.emit(
                ErrorId::Arity,
                span,
                format!(
                    "method `{shown}` expects {} argument(s) after the receiver, found {}",
                    count - 1,
                    args.len()
                ),
                Some(format!(
                    "Call it with {} argument(s); `self` is the value before the dot.",
                    count - 1
                )),
                None,
                None,
            );
            self.check_args_untyped(args);
            return Err(ret.referent().clone());
        }
        Ok(self.lowered_call(
            recv,
            recv_ty,
            &self_ty,
            ret.is_ref(),
            field_span,
            key,
            args,
            span,
        ))
    }

    /// `recv.name(args)` as the plain call `key(receiver, args)`, with the
    /// receiver lent as `self_ty` says.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn lowered_call(
        &mut self,
        recv: &Expr,
        recv_ty: Type,
        self_ty: &Type,
        ret_is_ref: bool,
        field_span: Span,
        key: &str,
        args: &[Expr],
        span: Span,
    ) -> Expr {
        let receiver = self.receiver(recv, self_ty, ret_is_ref, field_span);
        // The rewritten call checks the receiver again; hand it the type found
        // above instead. A returned borrow passed on stays a borrow there.
        // The borrow keeps the kind the callee declared but takes its type
        // from the receiver as checked: the callee's own signature may still
        // mention its type parameters (`first[T](...) -> &T`).
        let seen = match &receiver {
            Expr::Borrow { .. } => recv_ty,
            _ => match self.borrow_ret(recv) {
                Some(Type::Ref(_)) => Type::Ref(Box::new(recv_ty)),
                Some(Type::RefMut(_)) => Type::RefMut(Box::new(recv_ty)),
                _ => recv_ty,
            },
        };
        self.pretyped.insert(recv.span(), seen);
        let mut all = Vec::with_capacity(args.len() + 1);
        all.push(receiver);
        all.extend(args.iter().cloned());
        plain_call(key.to_string(), field_span, all, span)
    }

    /// The receiver as the method's first argument: lent as its `self` type
    /// says. A call that already returns a borrow is passed on as it is.
    fn receiver(&self, recv: &Expr, self_ty: &Type, ret_is_ref: bool, field_span: Span) -> Expr {
        let mutable = match self_ty {
            Type::Ref(_) => false,
            Type::RefMut(_) => true,
            _ => return recv.clone(),
        };
        if self.returns_borrow(recv) {
            return recv.clone();
        }
        // A temporary may be lent for one reading call (v0.17): it lives
        // until the call ends. Not for `&mut self`, and not when the method
        // returns a borrow, which could point into the temporary afterwards.
        let named = place_parts(recv).is_some_and(|(root, _, _)| self.lookup(root).is_some());
        if !named && !mutable && !ret_is_ref {
            return Expr::TempRef {
                expr: Box::new(recv.clone()),
                span: Span::new(recv.span().start, field_span.end),
            };
        }
        Expr::Borrow {
            mutable,
            expr: Box::new(recv.clone()),
            // `recv.name` is never typed itself on this path, so its span is
            // free for the synthetic borrow.
            span: Span::new(recv.span().start, field_span.end),
        }
    }

    /// Whether struct `type_name` has a field `field` of a function type.
    fn fn_field(&self, type_name: &str, field: &str) -> bool {
        self.structs.get(type_name).is_some_and(|fields| {
            fields
                .iter()
                .any(|(name, ty)| name == field && matches!(ty, Type::Fn(..)))
        })
    }

    /// A bare struct or enum name that no local shadows, or since v0.50 a
    /// built-in type that may implement a trait, `int.label`.
    pub(super) fn type_path(&self, expr: &Expr) -> Option<String> {
        match expr {
            Expr::Name { name, .. }
                if (self.structs.contains_key(name)
                    || self.enums.contains_key(name)
                    || super::traits::builtin_impl_type(name).is_some())
                    && self.lookup(name).is_none() =>
            {
                Some(name.clone())
            }
            _ => None,
        }
    }

    pub(super) fn no_method(&mut self, type_name: &str, field: &str, span: Span, args: &[Expr]) {
        self.emit(
            ErrorId::NoSuchField,
            span,
            format!("type `{type_name}` has no method or associated function `{field}`"),
            Some(match (type_name.split('[').next(), field) {
                // v0.92: what an `Option` or a `Result` has in its place.
                (Some("Option"), "unwrap" | "get" | "value" | "unwrap_or_default") => "Say what happens when there is none: `x.ok_or(\"why\")?` passes an error on, `x.unwrap_or(other)` gives another value, `x.expect(\"why\")` stops the program, and `match x { Some(value) { ... } None { ... } }` does either.".to_string(),
                (Some("Result"), "unwrap" | "get" | "value" | "unwrap_or_default" | "unwrap_err") => "Say what happens after an error: `x?` passes it on, `x.unwrap_or(other)` gives another value, `x.expect(\"why\")` stops the program, and `match x { Ok(value) { ... } Err(error) { ... } }` does either.".to_string(),
                _ => format!(
                    "Declare it in `impl {type_name} {{ ... }}`, or check the spelling."
                ),
            }),
            None,
            Some(field.to_string()),
        );
        self.check_args_untyped(args);
    }

    pub(super) fn check_args_untyped(&mut self, args: &[Expr]) {
        for arg in args {
            let _ = self.check_loose(arg);
        }
    }
}

fn plain_call(key: String, name_span: Span, args: Vec<Expr>, span: Span) -> Expr {
    Expr::Call {
        callee: Box::new(Expr::Name {
            name: key,
            span: name_span,
        }),
        args,
        span,
    }
}
