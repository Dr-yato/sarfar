//! Function values (v0.25): closures, calls of function values, and
//! declared functions used as values.
//!
//! A closure `fn(params) -> type { body }` is checked like a function body
//! nested in the code around it. Names it uses from outside are its
//! captures: [`Checker::lookup`] records every binding found below the
//! closure's own scopes. A capture is copied or moved into the closure when
//! it is made, and each call starts from a fresh copy, so inside the body a
//! capture is an immutable local that may be read or moved. A borrow cannot
//! be captured (`SFR-E0060`): the closure could outlive the loan.
//!
//! The checker records each closure with its captures, each call of a
//! function value as [`Expr::Apply`], and each function used as a value as
//! [`Expr::FuncRef`], in `rewrites`, so later passes see them directly.

use std::collections::HashMap;

use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

/// A closure being checked: the index of its parameter scope, and the outer
/// bindings its body has used so far.
pub(super) struct LambdaCx {
    pub(super) floor: usize,
    pub(super) captures: Vec<(Capture, bool)>,
}

impl Checker {
    /// Record `name`, found in scope `depth` with type `ty`, as a capture of
    /// every closure being checked whose own scopes start above `depth`.
    /// Returns true when the innermost closure captures it.
    pub(super) fn note_capture(&self, name: &str, depth: usize, ty: &Type) -> bool {
        let mut lambdas = self.lambdas.borrow_mut();
        let mut captured = false;
        for cx in lambdas.iter_mut().rev() {
            if depth >= cx.floor {
                break;
            }
            captured = true;
            if !cx.captures.iter().any(|(c, _)| c.name == name) {
                cx.captures.push((
                    Capture {
                        name: name.to_string(),
                        ty: ty.clone(),
                    },
                    ty.is_ref(),
                ));
            }
        }
        captured
    }

    /// True when `name` is a capture of the closure being checked.
    pub(super) fn is_capture(&self, name: &str) -> bool {
        let Some(floor) = self.lambdas.borrow().last().map(|cx| cx.floor) else {
            return false;
        };
        (0..self.scopes.len())
            .rev()
            .find(|&i| self.scopes[i].contains_key(name))
            .is_some_and(|depth| depth < floor)
    }

    /// `fn(params) -> ret { body }`.
    pub(super) fn synth_lambda(
        &mut self,
        params: &[Param],
        ret: &Type,
        body: &Block,
        span: Span,
    ) -> Type {
        let mut param_tys = Vec::with_capacity(params.len());
        for param in params {
            let nested = if param.ty.is_ref() {
                param.ty.referent().contains_ref()
            } else {
                param.ty.contains_ref()
            };
            if nested {
                self.ref_outside_param(param.span, &param.ty, "inside another type");
            }
            param_tys.push(self.resolve_type(&param.ty, param.span));
        }
        if ret.contains_ref() {
            self.ref_outside_param(span, ret, "as the result of a closure");
        }
        let ret_ty = self.resolve_type(ret, span);

        // The body is its own function: `return` and `?` leave the closure,
        // and `break` / `continue` cannot reach a loop outside it.
        let outer_ret = self.current_ret.replace(ret_ty.clone());
        let outer_params = self.param_scope.take();
        let outer_loops = std::mem::take(&mut self.loops);
        let outer_values = std::mem::take(&mut self.value_depth);
        self.scopes.push(HashMap::new());
        let floor = self.scopes.len() - 1;
        self.lambdas.borrow_mut().push(LambdaCx {
            floor,
            captures: Vec::new(),
        });
        for (param, ty) in params.iter().zip(&param_tys) {
            self.define(&param.name, ty.clone(), false, param.name_span);
        }
        self.param_scope = Some(floor);
        self.lambda_top = true;
        let _ = self.check_block_impl(body, Some(&ret_ty), Vec::new(), Some(Some(&ret_ty)));
        self.lambda_top = false;
        let cx = self.lambdas.borrow_mut().pop();
        self.scopes.pop();
        self.param_scope = outer_params;
        self.loops = outer_loops;
        self.value_depth = outer_values;
        self.current_ret = outer_ret;

        let mut captures = Vec::new();
        for (capture, is_ref) in cx.map(|cx| cx.captures).unwrap_or_default() {
            if is_ref {
                self.emit(
                    ErrorId::InvalidCapture,
                    span,
                    format!(
                        "this closure uses `{}`, a borrow (`{}`), which it cannot keep",
                        capture.name, capture.ty
                    ),
                    Some(format!(
                        "A closure may outlive the loan. Copy what it needs into a local first, for example `copy := clone({})`, and use that.",
                        capture.name
                    )),
                    Some("owned value".into()),
                    Some(capture.ty.to_string()),
                );
            }
            captures.push(capture);
        }
        self.rewrites.insert(
            span,
            Expr::Lambda {
                params: params.to_vec(),
                ret: ret.clone(),
                body: body.clone(),
                captures,
                span,
            },
        );
        if param_tys.contains(&Type::Error) || ret_ty == Type::Error {
            return Type::Error;
        }
        Type::Fn(param_tys, Box::new(ret_ty))
    }

    /// A call of a function value: `f(x)` for a local `f`, `make()(x)`,
    /// `fs[0](x)`, or `b.on_press(x)` for a field.
    pub(super) fn synth_apply(&mut self, callee: &Expr, args: &[Expr], span: Span) -> Type {
        let callee_ty = self.check_expr(callee, None);
        let (params, ret) = match callee_ty.referent() {
            Type::Fn(params, ret) => (params.clone(), (**ret).clone()),
            Type::Error => {
                self.check_args_loose(args);
                return Type::Error;
            }
            other => {
                let other = other.clone();
                self.emit(
                    ErrorId::NotAFunction,
                    callee.span(),
                    format!("a value of type `{other}` cannot be called"),
                    Some(
                        "Only functions and values of a `fn(...) -> ...` type can be called."
                            .into(),
                    ),
                    Some("fn(...) -> ...".into()),
                    Some(other.to_string()),
                );
                self.check_args_loose(args);
                return Type::Error;
            }
        };
        if args.len() != params.len() {
            self.emit(
                ErrorId::Arity,
                span,
                format!(
                    "this `{callee_ty}` value expects {} argument(s), found {}",
                    params.len(),
                    args.len()
                ),
                Some(format!("Call it with {} argument(s).", params.len())),
                None,
                None,
            );
        }
        for (i, arg) in args.iter().enumerate() {
            self.allow_borrow = true;
            let _ = self.check_expr(arg, params.get(i));
            self.allow_borrow = false;
        }
        self.rewrites.insert(
            span,
            Expr::Apply {
                callee: Box::new(callee.clone()),
                args: args.to_vec(),
                span,
            },
        );
        ret
    }

    /// A declared function named where a value is expected (v0.25). Generic
    /// functions, built-ins, and functions that return a borrow cannot be
    /// values.
    pub(super) fn synth_func_ref(&mut self, name: &str, span: Span) -> Type {
        let Some(sig) = self.functions.get(name).cloned() else {
            return Type::Error;
        };
        if self.generic_fns.contains(name) {
            self.emit(
                ErrorId::NotAFunction,
                span,
                format!("the generic function `{name}` cannot be used as a value"),
                Some(format!("Wrap it in a closure with the types you need, for example `fn(x: int) -> int {{ {name}(x) }}`.")),
                None,
                Some("generic function".into()),
            );
            return Type::Error;
        }
        if sig.ret.is_ref() {
            self.ref_outside_param(span, &sig.ret, "as the result of a function value");
            return Type::Error;
        }
        if sig.params.contains(&Type::Error) || sig.ret == Type::Error {
            return Type::Error;
        }
        self.rewrites.insert(
            span,
            Expr::FuncRef {
                name: name.to_string(),
                span,
            },
        );
        Type::Fn(sig.params, Box::new(sig.ret))
    }

    /// A built-in named where a value is expected.
    pub(super) fn builtin_as_value(&mut self, name: &str, span: Span) {
        self.emit(
            ErrorId::NotAFunction,
            span,
            format!("the built-in `{name}` cannot be used as a value"),
            Some(format!(
                "Wrap it in a closure, for example `fn(s: string) -> int {{ {name}(s) }}`."
            )),
            None,
            Some("built-in function".into()),
        );
    }

    /// `==`, `!=`, `assert_eq`, and `contains` cannot compare functions.
    pub(super) fn reject_fn_compare(&mut self, span: Span, ty: &Type, what: &str) -> bool {
        if !matches!(ty, Type::Fn(..)) {
            return false;
        }
        self.emit(
            ErrorId::TypeMismatch,
            span,
            format!("functions cannot be compared with {what}"),
            Some("Compare what the functions return instead.".into()),
            Some("a value that can be compared".into()),
            Some(ty.to_string()),
        );
        true
    }

    fn check_args_loose(&mut self, args: &[Expr]) {
        for arg in args {
            self.allow_borrow = true;
            let _ = self.check_expr(arg, None);
            self.allow_borrow = false;
        }
    }
}
