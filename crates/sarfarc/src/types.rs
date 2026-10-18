//! Dedicated static type pass for SARFAR v0.2.
//!
//! Runs after parsing and before the interpreter, on both `check` and `run`.
//! Every expression is given a type (see [`TypeCheck::expr_types`], postorder).
//! Locals are inferred from `:=`. Function parameters and return types are the
//! annotation boundary. This pass does not execute the program and does not
//! implement ownership or regions. See `docs/types.md`.

use std::collections::HashMap;

use crate::ast::*;
use crate::diagnostics::{Diagnostic, ErrorId, MAX_DIAGNOSTICS};
use crate::span::Span;

/// Diagnostics plus the type of every expression, in postorder.
///
/// A node is recorded after its children. Interpolation expressions, call
/// arguments, array elements, and binary operands are children.
pub struct TypeCheck {
    pub diagnostics: Vec<Diagnostic>,
    pub expr_types: Vec<Type>,
    /// Type of each expression node, keyed by that node's span.
    pub types_by_span: HashMap<Span, Type>,
}

pub fn check_program(file: &str, source: &str, program: &Program) -> Vec<Diagnostic> {
    typecheck(file, source, program).diagnostics
}

pub fn typecheck(file: &str, source: &str, program: &Program) -> TypeCheck {
    let mut cx = Checker {
        file: file.to_string(),
        source: source.to_string(),
        diagnostics: Vec::new(),
        expr_types: Vec::new(),
        types_by_span: HashMap::new(),
        functions: HashMap::new(),
        scopes: Vec::new(),
    };
    cx.register(program);
    cx.check_items(program);
    TypeCheck {
        diagnostics: cx.diagnostics,
        expr_types: cx.expr_types,
        types_by_span: cx.types_by_span,
    }
}

struct FuncSig {
    params: Vec<Type>,
    ret: Type,
}

#[derive(Clone)]
struct Binding {
    ty: Type,
    mutable: bool,
    span: Span,
}

struct Seed {
    name: String,
    ty: Type,
    mutable: bool,
    span: Span,
}

struct Checker {
    file: String,
    source: String,
    diagnostics: Vec<Diagnostic>,
    expr_types: Vec<Type>,
    types_by_span: HashMap<Span, Type>,
    functions: HashMap<String, FuncSig>,
    scopes: Vec<HashMap<String, Binding>>,
}

impl Checker {
    fn register(&mut self, program: &Program) {
        let mut mains = 0u32;
        let mut first_main: Option<Span> = None;
        for item in &program.items {
            match item {
                Item::Main(main) => {
                    mains += 1;
                    if mains == 1 {
                        first_main = Some(main.span);
                    } else {
                        let line = first_main.map(|s| s.start.line).unwrap_or(1);
                        self.emit(
                            ErrorId::DuplicateMain,
                            main.span,
                            format!("duplicate `main` (the first one is on line {line})"),
                            Some("Keep a single `main { ... }` block.".into()),
                            None,
                            None,
                        );
                    }
                }
                Item::Function(func) => {
                    if self.functions.contains_key(&func.name) {
                        self.emit(
                            ErrorId::DuplicateDef,
                            func.name_span,
                            format!("function `{}` is already defined", func.name),
                            Some("Rename one of the functions, or remove the duplicate.".into()),
                            None,
                            None,
                        );
                    } else {
                        self.functions.insert(
                            func.name.clone(),
                            FuncSig {
                                params: func.params.iter().map(|p| p.ty.clone()).collect(),
                                ret: func.ret.clone(),
                            },
                        );
                    }
                }
            }
        }
        if mains == 0 {
            self.emit(
                ErrorId::MissingMain,
                Span::point(1, 1),
                "this file has no `main` block",
                Some("Add an entry block:\nmain {\n    echo(\"hello\")\n}".into()),
                None,
                None,
            );
        }
    }

    fn check_items(&mut self, program: &Program) {
        for item in &program.items {
            match item {
                Item::Function(func) => self.check_function(func),
                Item::Main(main) => {
                    let _ = self.check_block(&main.body, None, None);
                }
            }
        }
    }

    fn check_function(&mut self, func: &Function) {
        self.scopes.push(HashMap::new());
        for param in &func.params {
            self.define(&param.name, param.ty.clone(), false, param.name_span);
        }
        let returns = self.check_block(&func.body, Some(&func.ret), None);
        if !returns {
            self.emit(
                ErrorId::MissingReturn,
                func.name_span,
                format!(
                    "function `{}` may finish without returning a value",
                    func.name
                ),
                Some(format!(
                    "Add `return <value>` on every path. The return type is `{}`.",
                    func.ret
                )),
                Some(func.ret.to_string()),
                None,
            );
        }
        self.scopes.pop();
    }

    fn check_block(&mut self, block: &Block, ret: Option<&Type>, seed: Option<Seed>) -> bool {
        self.scopes.push(HashMap::new());
        if let Some(seed) = seed {
            self.define(&seed.name, seed.ty, seed.mutable, seed.span);
        }
        let mut always = false;
        for stmt in &block.stmts {
            if always {
                self.emit(
                    ErrorId::Unreachable,
                    stmt.span(),
                    "unreachable statement",
                    Some("Remove this statement, or move it ahead of the `return`.".into()),
                    None,
                    None,
                );
            }
            if self.check_stmt(stmt, ret) {
                always = true;
            }
        }
        self.scopes.pop();
        always
    }

    fn check_stmt(&mut self, stmt: &Stmt, ret: Option<&Type>) -> bool {
        match stmt {
            Stmt::Let {
                name,
                name_span,
                ty,
                init,
                mutable,
                ..
            } => {
                let bound = if let Some(ann) = ty {
                    let _ = self.check_expr(init, Some(ann));
                    ann.clone()
                } else {
                    self.check_expr(init, None)
                };
                self.define(name, bound, *mutable, *name_span);
                false
            }
            Stmt::Assign {
                name,
                name_span,
                value,
                ..
            } => {
                self.check_assign(name, *name_span, value);
                false
            }
            Stmt::IndexAssign {
                name,
                name_span,
                index,
                value,
                ..
            } => {
                self.check_index_assign(name, *name_span, index, value);
                false
            }
            Stmt::Echo { value, .. } => {
                let _ = self.check_expr(value, None);
                false
            }
            Stmt::Return { value, span, .. } => {
                match ret {
                    None => {
                        self.emit(
                            ErrorId::ReturnOutside,
                            *span,
                            "`return` is only valid inside a function",
                            Some("Remove the `return`, or move this code into a function.".into()),
                            None,
                            None,
                        );
                        let _ = self.check_expr(value, None);
                    }
                    Some(expected) => {
                        let _ = self.check_expr(value, Some(expected));
                    }
                }
                true
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.demand(cond, &Type::Bool, ErrorId::ConditionNotBool, "if");
                let then_returns = self.check_block(then_branch, ret, None);
                let else_returns = match else_branch {
                    None => false,
                    Some(ElseBranch::Block(block)) => self.check_block(block, ret, None),
                    Some(ElseBranch::If(inner)) => self.check_stmt(inner, ret),
                };
                then_returns && else_returns
            }
            Stmt::Repeat { count, body, .. } => {
                self.demand(count, &Type::Int, ErrorId::RepeatNotInt, "repeat");
                let _ = self.check_block(body, ret, None);
                false
            }
            Stmt::For {
                name,
                name_span,
                iter,
                body,
                ..
            } => {
                let iter_ty = self.check_expr(iter, None);
                let elem = match iter_ty {
                    Type::Array(inner) => *inner,
                    Type::Error => Type::Error,
                    other => {
                        self.emit(
                            ErrorId::NotIndexable,
                            iter.span(),
                            format!("`for` expects an array, found `{other}`"),
                            Some(
                                "Iterate an array, for example `for x in [1, 2, 3] { ... }`."
                                    .into(),
                            ),
                            Some("array".into()),
                            Some(other.to_string()),
                        );
                        Type::Error
                    }
                };
                let _ = self.check_block(
                    body,
                    ret,
                    Some(Seed {
                        name: name.clone(),
                        ty: elem,
                        mutable: false,
                        span: *name_span,
                    }),
                );
                false
            }
            Stmt::Expr { expr, .. } => {
                let _ = self.check_expr(expr, None);
                false
            }
        }
    }

    fn check_assign(&mut self, name: &str, name_span: Span, value: &Expr) {
        if let Some(binding) = self.lookup(name) {
            if !binding.mutable {
                self.immutable(name, name_span);
                let _ = self.check_expr(value, Some(&binding.ty));
                return;
            }
            let _ = self.check_expr(value, Some(&binding.ty));
            return;
        }
        if self.functions.contains_key(name) {
            self.emit(
                ErrorId::ImmutableAssign,
                name_span,
                format!("`{name}` is a function and cannot be assigned"),
                Some("Call the function, or choose a different name for a `mut` binding.".into()),
                None,
                None,
            );
            let _ = self.check_expr(value, None);
            return;
        }
        self.undefined(name, name_span);
        let _ = self.check_expr(value, None);
    }

    fn check_index_assign(&mut self, name: &str, name_span: Span, index: &Expr, value: &Expr) {
        if let Some(binding) = self.lookup(name) {
            if !binding.mutable {
                self.immutable(name, name_span);
            }
            match binding.ty {
                Type::Array(inner) => {
                    let _ = self.check_expr(index, Some(&Type::Int));
                    let _ = self.check_expr(value, Some(&inner));
                }
                Type::Error => {
                    let _ = self.check_expr(index, Some(&Type::Int));
                    let _ = self.check_expr(value, None);
                }
                other => {
                    self.emit(
                        ErrorId::NotIndexable,
                        name_span,
                        format!("cannot index `{name}` because it has type `{other}`"),
                        Some("Index assignment requires a mutable array binding.".into()),
                        Some("array".into()),
                        Some(other.to_string()),
                    );
                    let _ = self.check_expr(index, Some(&Type::Int));
                    let _ = self.check_expr(value, None);
                }
            }
            return;
        }
        self.undefined(name, name_span);
        let _ = self.check_expr(index, Some(&Type::Int));
        let _ = self.check_expr(value, None);
    }

    fn immutable(&mut self, name: &str, span: Span) {
        self.emit(
            ErrorId::ImmutableAssign,
            span,
            format!("cannot assign to `{name}` because it is not mutable"),
            Some(format!(
                "Declare it with `mut`, for example `mut {name} := ...`, then assign with `=`."
            )),
            None,
            None,
        );
    }

    /// `if` conditions and `repeat` counts use their own ids. Other mismatches
    /// stay `SFR-E0008` so existing codes are not renumbered.
    fn demand(&mut self, expr: &Expr, expected: &Type, id: ErrorId, kind: &str) {
        let actual = self.check_expr(expr, None);
        if actual == Type::Error || actual == *expected {
            return;
        }
        let place = if kind == "if" {
            "`if` condition must be `bool`"
        } else {
            "`repeat` count must be `int`"
        };
        self.emit(
            id,
            expr.span(),
            format!("{place}, found `{actual}`"),
            Some(format!(
                "Change this expression so it has type `{expected}`."
            )),
            Some(expected.to_string()),
            Some(actual.to_string()),
        );
    }

    fn check_expr(&mut self, expr: &Expr, expected: Option<&Type>) -> Type {
        let actual = self.synth(expr, expected);
        let ty = if let Some(exp) = expected {
            if actual != Type::Error && *exp != Type::Error && actual != *exp {
                self.type_mismatch(expr.span(), exp, &actual);
                Type::Error
            } else {
                actual
            }
        } else {
            actual
        };
        self.expr_types.push(ty.clone());
        self.types_by_span.insert(expr.span(), ty.clone());
        ty
    }

    fn synth(&mut self, expr: &Expr, expected: Option<&Type>) -> Type {
        match expr {
            Expr::Error { .. } => Type::Error,
            Expr::Int { .. } => Type::Int,
            Expr::Bool { .. } => Type::Bool,
            Expr::Str { parts, .. } => {
                for part in parts {
                    if let StrPart::Expr(inner) = part {
                        let _ = self.check_expr(inner, None);
                    }
                }
                Type::String
            }
            Expr::Name { name, span } => {
                if let Some(binding) = self.lookup(name) {
                    return binding.ty;
                }
                if self.functions.contains_key(name) {
                    self.emit(
                        ErrorId::NotAFunction,
                        *span,
                        format!("function `{name}` cannot be used as a value"),
                        Some(format!("Call it with `{name}(...)`.")),
                        None,
                        Some("function".into()),
                    );
                    return Type::Error;
                }
                self.undefined(name, *span);
                Type::Error
            }
            Expr::Unary { op, expr, .. } => match op {
                UnaryOp::Neg => {
                    let ty = self.check_expr(expr, Some(&Type::Int));
                    if ty == Type::Error {
                        Type::Error
                    } else {
                        Type::Int
                    }
                }
                UnaryOp::Not => {
                    let ty = self.check_expr(expr, Some(&Type::Bool));
                    if ty == Type::Error {
                        Type::Error
                    } else {
                        Type::Bool
                    }
                }
            },
            Expr::Binary {
                op, left, right, ..
            } => self.synth_binary(*op, left, right),
            Expr::Call { callee, args, span } => self.synth_call(callee, args, *span),
            Expr::Index { recv, index, .. } => {
                let recv_ty = self.check_expr(recv, None);
                match recv_ty {
                    Type::Array(inner) => {
                        let _ = self.check_expr(index, Some(&Type::Int));
                        *inner
                    }
                    Type::Error => {
                        let _ = self.check_expr(index, Some(&Type::Int));
                        Type::Error
                    }
                    other => {
                        self.emit(
                            ErrorId::NotIndexable,
                            recv.span(),
                            format!("cannot index a value of type `{other}`"),
                            Some("Index an array, for example `[1, 2, 3][0]`.".into()),
                            Some("array".into()),
                            Some(other.to_string()),
                        );
                        let _ = self.check_expr(index, Some(&Type::Int));
                        Type::Error
                    }
                }
            }
            Expr::Array { elems, span } => self.synth_array(elems, *span, expected),
            Expr::Clone { expr, .. } => self.check_expr(expr, expected),
        }
    }

    fn synth_array(&mut self, elems: &[Expr], span: Span, expected: Option<&Type>) -> Type {
        if elems.is_empty() {
            return match expected {
                Some(Type::Array(inner)) => Type::Array(inner.clone()),
                Some(Type::Error) => Type::Error,
                Some(other) => {
                    self.type_mismatch_text(span, other.to_string(), "empty array".to_string());
                    Type::Error
                }
                None => {
                    self.emit(
                        ErrorId::EmptyArray,
                        span,
                        "empty array has no element type",
                        Some(
                            "Add a type on the binding, for example `xs: [int] := []`, or include at least one element.".into(),
                        ),
                        Some("[element]".into()),
                        None,
                    );
                    Type::Error
                }
            };
        }
        let expected_elem = match expected {
            Some(Type::Array(inner)) => Some(inner.as_ref().clone()),
            _ => None,
        };
        let mut elem_ty = expected_elem;
        for elem in elems {
            let ty = self.check_expr(elem, elem_ty.as_ref());
            if elem_ty.is_none() && ty != Type::Error {
                elem_ty = Some(ty);
            }
        }
        match elem_ty {
            Some(ty) => Type::Array(Box::new(ty)),
            None => Type::Error,
        }
    }

    fn synth_binary(&mut self, op: BinOp, left: &Expr, right: &Expr) -> Type {
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                let l = self.check_expr(left, Some(&Type::Int));
                let r = self.check_expr(right, Some(&Type::Int));
                if l == Type::Error || r == Type::Error {
                    Type::Error
                } else {
                    Type::Int
                }
            }
            BinOp::And | BinOp::Or => {
                let l = self.check_expr(left, Some(&Type::Bool));
                let r = self.check_expr(right, Some(&Type::Bool));
                if l == Type::Error || r == Type::Error {
                    Type::Error
                } else {
                    Type::Bool
                }
            }
            BinOp::Eq | BinOp::NotEq => {
                let l = self.check_expr(left, None);
                let r = self.check_expr(right, None);
                if l == Type::Error || r == Type::Error {
                    return Type::Error;
                }
                if l != r {
                    self.emit(
                        ErrorId::TypeMismatch,
                        left.span().merge(right.span()),
                        format!("cannot compare `{l}` with `{r}` using `{}`", op.symbol()),
                        Some("Compare two values of the same type.".into()),
                        Some(l.to_string()),
                        Some(r.to_string()),
                    );
                    return Type::Error;
                }
                Type::Bool
            }
            BinOp::Lt | BinOp::LtEq | BinOp::Gt | BinOp::GtEq => {
                let l = self.check_expr(left, None);
                let r = self.check_expr(right, None);
                if l == Type::Error || r == Type::Error {
                    return Type::Error;
                }
                let ok =
                    (l == Type::Int && r == Type::Int) || (l == Type::String && r == Type::String);
                if !ok {
                    self.emit(
                        ErrorId::TypeMismatch,
                        left.span().merge(right.span()),
                        format!("ordered comparison expects two `int` values or two `string` values, found `{l}` and `{r}`"),
                        Some("Compare two integers or two strings.".into()),
                        Some("int or string".into()),
                        Some(format!("{l} and {r}")),
                    );
                    return Type::Error;
                }
                Type::Bool
            }
        }
    }

    fn synth_call(&mut self, callee: &Expr, args: &[Expr], span: Span) -> Type {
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
            if let Some(expected) = sig.params.get(idx) {
                let _ = self.check_expr(arg, Some(expected));
            } else {
                let _ = self.check_expr(arg, None);
            }
        }
        sig.ret
    }

    fn define(&mut self, name: &str, ty: Type, mutable: bool, span: Span) {
        if name.is_empty() {
            return;
        }
        if let Some(prev) = self.scopes.last().and_then(|s| s.get(name).map(|b| b.span)) {
            self.emit(
                ErrorId::DuplicateDef,
                span,
                format!(
                    "`{name}` is already defined in this scope (earlier definition at line {})",
                    prev.start.line
                ),
                Some("Rename one of the bindings, or remove the duplicate.".into()),
                None,
                None,
            );
            return;
        }
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), Binding { ty, mutable, span });
        }
    }

    fn lookup(&self, name: &str) -> Option<Binding> {
        for scope in self.scopes.iter().rev() {
            if let Some(binding) = scope.get(name) {
                return Some(binding.clone());
            }
        }
        None
    }

    fn undefined(&mut self, name: &str, span: Span) {
        self.emit(
            ErrorId::UndefinedName,
            span,
            format!("undefined name `{name}`"),
            Some(format!(
                "Bind `{name}` before using it, for example `{name} := ...`."
            )),
            None,
            None,
        );
    }

    fn type_mismatch(&mut self, span: Span, expected: &Type, actual: &Type) {
        if *expected == Type::Error || *actual == Type::Error {
            return;
        }
        self.type_mismatch_text(span, expected.to_string(), actual.to_string());
    }

    fn type_mismatch_text(&mut self, span: Span, expected: String, actual: String) {
        self.emit(
            ErrorId::TypeMismatch,
            span,
            format!("type mismatch: expected `{expected}`, found `{actual}`"),
            Some(format!("Change the value so it has type `{expected}`.")),
            Some(expected),
            Some(actual),
        );
    }

    fn emit(
        &mut self,
        id: ErrorId,
        span: Span,
        message: impl Into<String>,
        suggestion: Option<String>,
        expected: Option<String>,
        actual: Option<String>,
    ) {
        if self.diagnostics.len() >= MAX_DIAGNOSTICS {
            return;
        }
        self.diagnostics.push(
            Diagnostic::new(&self.file, &self.source, id, span, message, suggestion)
                .with_types(expected, actual),
        );
    }
}
