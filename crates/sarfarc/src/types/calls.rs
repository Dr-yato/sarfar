//! Calls, built-ins, and borrow expressions.

use super::{Checker, FuncSig};
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

impl Checker {
    /// True when a returned borrow points into the caller's data: a borrow of a
    /// borrowed parameter (or an element of one), or a call to a function
    /// returning a borrow whose borrowed arguments are all rooted that way.
    pub(super) fn rooted_in_param(&self, expr: &Expr, want_mut: bool) -> bool {
        match expr {
            Expr::Borrow { expr, .. } => {
                let Some((name, _, _)) = place_parts(expr) else {
                    return false;
                };
                let Some(param_scope) = self.param_scope else {
                    return false;
                };
                let Some(depth) = (0..self.scopes.len())
                    .rev()
                    .find(|&i| self.scopes[i].contains_key(name))
                else {
                    return false;
                };
                if depth != param_scope {
                    return false;
                }
                match &self.scopes[depth][name].ty {
                    Type::RefMut(_) => true,
                    Type::Ref(_) => !want_mut,
                    _ => false,
                }
            }
            Expr::Call { .. } => {
                // A method call counts as the plain call it was rewritten to.
                let Expr::Call { callee, args, .. } = self.plain(expr) else {
                    return false;
                };
                let Expr::Name { name, .. } = callee.as_ref() else {
                    return false;
                };
                if !self.functions.get(name).is_some_and(|sig| sig.ret.is_ref()) {
                    return false;
                }
                args.iter().all(|arg| match arg {
                    Expr::Borrow { mutable, .. } => self.rooted_in_param(arg, *mutable),
                    Expr::Call { .. } => {
                        !self.returns_borrow(arg) || self.rooted_in_param(arg, false)
                    }
                    _ => true,
                })
            }
            _ => false,
        }
    }

    pub(super) fn returns_borrow(&self, expr: &Expr) -> bool {
        self.borrow_ret(expr).is_some()
    }

    /// The `&T` / `&mut T` a call returns, when it returns a borrow. A method
    /// call already checked counts as the plain call it was rewritten to.
    pub(super) fn borrow_ret(&self, expr: &Expr) -> Option<Type> {
        match self.plain(expr) {
            Expr::Call { callee, .. } => match callee.as_ref() {
                Expr::Name { name, .. } => self
                    .functions
                    .get(name)
                    .map(|sig| sig.ret.clone())
                    .filter(Type::is_ref),
                _ => None,
            },
            _ => None,
        }
    }

    /// `expr`, or the plain call a checked method call stands for.
    pub(super) fn plain<'a>(&'a self, expr: &'a Expr) -> &'a Expr {
        match expr {
            Expr::Call { span, .. } => self.rewrites.get(span).unwrap_or(expr),
            _ => expr,
        }
    }

    /// An owned value passed where a borrow is expected. Say how to borrow it.
    pub(super) fn borrow_hint(&mut self, expr: &Expr, expected: &Type, actual: &Type) {
        let amp = if matches!(expected, Type::RefMut(_)) {
            "&mut "
        } else {
            "&"
        };
        let fix = match expr {
            Expr::Name { name, .. } => format!("Borrow it: pass `{amp}{name}`."),
            _ => format!("Bind the value to a name, then pass `{amp}name`."),
        };
        self.emit(
            ErrorId::TypeMismatch,
            expr.span(),
            format!("type mismatch: expected `{expected}`, found `{actual}`"),
            Some(fix),
            Some(expected.to_string()),
            Some(actual.to_string()),
        );
    }

    pub(super) fn synth_borrow(
        &mut self,
        mutable: bool,
        inner: &Expr,
        span: Span,
        allowed: bool,
    ) -> Type {
        if !allowed {
            self.emit(
                ErrorId::BorrowPosition,
                span,
                "a borrow can only be a function argument, a `for` source, a local's initializer, or a returned value",
                Some("Pass `&name` straight into a call, for example `show(&name)`. To keep a second copy, use `clone(name)`.".into()),
                Some("call argument".into()),
                None,
            );
            let _ = self.check_expr(inner, None);
            return Type::Error;
        }
        let Some((name, _, _)) = place_parts(inner) else {
            self.emit(
                ErrorId::BorrowPosition,
                span,
                "only a named value, or an element of one, can be borrowed",
                Some("Bind the value first, for example `tmp := ...`, then pass `&tmp`.".into()),
                Some("name".into()),
                None,
            );
            let _ = self.check_expr(inner, None);
            return Type::Error;
        };
        if self.lookup(name).is_none() && self.enums.contains_key(name) {
            self.emit(
                ErrorId::BorrowPosition,
                span,
                "only a named value, or part of one, can be borrowed",
                Some(
                    "Bind the variant first, for example `v := Enum.Variant`, then pass `&v`."
                        .into(),
                ),
                Some("name".into()),
                None,
            );
            let _ = self.check_expr(inner, None);
            return Type::Error;
        }
        let base = self.check_expr(inner, None);
        if base == Type::Error {
            return Type::Error;
        }
        if !mutable {
            return Type::Ref(Box::new(base));
        }
        if let Some(binding) = self.lookup(name) {
            match binding.ty {
                Type::RefMut(_) => {}
                Type::Ref(_) => self.emit(
                    ErrorId::BorrowMutability,
                    span,
                    format!("cannot borrow `{name}` as mutable because it is a shared borrow"),
                    Some(
                        "Change that parameter to `&mut ...` so it can be passed on as `&mut`."
                            .into(),
                    ),
                    Some("&mut".into()),
                    Some("&".into()),
                ),
                _ if !binding.mutable => self.emit(
                    ErrorId::BorrowMutability,
                    span,
                    format!("cannot borrow `{name}` as mutable because it is not declared `mut`"),
                    Some(format!("Declare it with `mut {name} := ...`.")),
                    Some("mut binding".into()),
                    Some("immutable binding".into()),
                ),
                _ => {}
            }
        }
        Type::RefMut(Box::new(base))
    }

    pub(super) fn synth_call(&mut self, callee: &Expr, args: &[Expr], span: Span) -> Type {
        if let Expr::Field { recv, field, .. } = callee {
            if let Some(enum_name) = self.enum_path(recv) {
                return self.positional_variant(&enum_name, field, args, span);
            }
        }
        let Expr::Name {
            name,
            span: name_span,
        } = callee
        else {
            let actual = self.check_expr(callee, None);
            self.emit(
                ErrorId::NotAFunction,
                callee.span(),
                "call target is not a function",
                Some("Call a function by name, for example `add(1, 2)`.".into()),
                None,
                Some(actual.to_string()),
            );
            for arg in args {
                let _ = self.check_expr(arg, None);
            }
            return Type::Error;
        };

        if let Some(which) = Builtin::from_name(name) {
            // A declared function or struct takes the name from the built-in,
            // matching `ast::builtin_target`, which the later passes use.
            if !self.functions.contains_key(name)
                && !self.structs.contains_key(name)
                && !self.enums.contains_key(name)
                && self.lookup(name).is_none()
            {
                return self.synth_builtin(which, args, span);
            }
        }

        if let Some(binding) = self.lookup(name) {
            self.emit(
                ErrorId::NotAFunction,
                *name_span,
                format!("`{name}` is not a function"),
                Some("Remove the call parentheses, or call a function instead.".into()),
                None,
                Some(binding.ty.to_string()),
            );
            for arg in args {
                let _ = self.check_expr(arg, None);
            }
            return Type::Error;
        }

        if self.structs.contains_key(name) && !self.functions.contains_key(name) {
            return self.positional_struct(name, args, span);
        }

        if self.enums.contains_key(name) && !self.functions.contains_key(name) {
            self.emit(
                ErrorId::NotAFunction,
                *name_span,
                format!("`{name}` is an enum, not a function"),
                Some(format!(
                    "Build a variant with `{name}.Variant` or `{name}.Variant(field: value)`."
                )),
                None,
                Some("enum".into()),
            );
            for arg in args {
                let _ = self.check_expr(arg, None);
            }
            return Type::Error;
        }

        let Some(sig) = self.functions.get(name).map(|s| FuncSig {
            params: s.params.clone(),
            ret: s.ret.clone(),
        }) else {
            self.undefined(name, *name_span);
            for arg in args {
                let _ = self.check_expr(arg, None);
            }
            return Type::Error;
        };

        if args.len() != sig.params.len() {
            self.emit(
                ErrorId::Arity,
                span,
                format!(
                    "function `{name}` expects {} argument(s), found {}",
                    sig.params.len(),
                    args.len()
                ),
                Some(format!(
                    "Call `{name}` with {} argument(s).",
                    sig.params.len()
                )),
                None,
                None,
            );
        }
        for (idx, arg) in args.iter().enumerate() {
            self.allow_borrow = true;
            if let Some(expected) = sig.params.get(idx) {
                let _ = self.check_expr(arg, Some(expected));
            } else {
                let _ = self.check_expr(arg, None);
            }
            self.allow_borrow = false;
        }
        sig.ret
    }

    /// Type a call to a built-in. `len`, `contains`, and `slice` read their
    /// arguments; `push` and `pop` take `&mut [T]` first.
    pub(super) fn synth_builtin(&mut self, which: Builtin, args: &[Expr], span: Span) -> Type {
        let name = which.name();
        if args.len() != which.arity() {
            self.emit(
                ErrorId::Arity,
                span,
                format!(
                    "`{name}` expects {} argument(s), found {}",
                    which.arity(),
                    args.len()
                ),
                Some(format!(
                    "See `{name}` in docs/grammar.md, section Built-in functions."
                )),
                None,
                None,
            );
            for arg in args {
                let _ = self.check_expr(arg, None);
            }
            return Type::Error;
        }
        match which {
            Builtin::Len => {
                let ty = self.check_expr(&args[0], None);
                self.expect_sequence(&args[0], &ty, name);
                Type::Int
            }
            Builtin::Contains => {
                let ty = self.check_expr(&args[0], None);
                match ty.referent().clone() {
                    Type::Array(inner) => {
                        let _ = self.check_expr(&args[1], Some(&inner));
                    }
                    Type::Error => {
                        let _ = self.check_expr(&args[1], None);
                    }
                    other => {
                        self.builtin_mismatch(&args[0], name, "array", &other);
                        let _ = self.check_expr(&args[1], None);
                    }
                }
                Type::Bool
            }
            Builtin::Slice => {
                let ty = self.check_expr(&args[0], None);
                let _ = self.check_expr(&args[1], Some(&Type::Int));
                let _ = self.check_expr(&args[2], Some(&Type::Int));
                if self.expect_sequence(&args[0], &ty, name) {
                    ty.referent().clone()
                } else {
                    Type::Error
                }
            }
            Builtin::Push | Builtin::Pop => {
                self.allow_borrow = true;
                let ty = self.check_expr(&args[0], None);
                self.allow_borrow = false;
                let elem = match ty {
                    Type::RefMut(inner) => match *inner {
                        Type::Array(elem) => Some(*elem),
                        other => {
                            self.builtin_mismatch(
                                &args[0],
                                name,
                                "&mut [T]",
                                &Type::RefMut(Box::new(other)),
                            );
                            None
                        }
                    },
                    Type::Error => None,
                    other => {
                        let fix = match &args[0] {
                            Expr::Name { name: owner, .. } => {
                                format!("Lend the array mutably: `{name}(&mut {owner}, ...)`.")
                            }
                            Expr::Borrow { expr, .. } => format!(
                                "Lend it mutably: `&mut {}`.",
                                crate::pretty::expr_text(expr)
                            ),
                            _ => "Pass `&mut name` for a `mut` array.".into(),
                        };
                        self.emit(
                            ErrorId::TypeMismatch,
                            args[0].span(),
                            format!("`{name}` expects `&mut [T]`, found `{other}`"),
                            Some(fix),
                            Some("&mut [T]".into()),
                            Some(other.to_string()),
                        );
                        None
                    }
                };
                if which == Builtin::Push {
                    let _ = self.check_expr(&args[1], elem.as_ref());
                    Type::Int
                } else {
                    elem.unwrap_or(Type::Error)
                }
            }
        }
    }

    /// Accept an array or a string (or a borrow of one) for a reading built-in.
    pub(super) fn expect_sequence(&mut self, arg: &Expr, ty: &Type, name: &str) -> bool {
        match ty.referent() {
            Type::Array(_) | Type::String => true,
            Type::Error => false,
            other => {
                let other = other.clone();
                self.builtin_mismatch(arg, name, "array or string", &other);
                false
            }
        }
    }

    pub(super) fn builtin_mismatch(
        &mut self,
        arg: &Expr,
        name: &str,
        expected: &str,
        actual: &Type,
    ) {
        self.emit(
            ErrorId::TypeMismatch,
            arg.span(),
            format!("`{name}` expects {expected}, found `{actual}`"),
            Some(format!("Pass {expected} to `{name}`.")),
            Some(expected.to_string()),
            Some(actual.to_string()),
        );
    }
}
