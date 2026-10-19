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
        structs: HashMap::new(),
        scopes: Vec::new(),
        allow_borrow: false,
        param_scope: None,
        loops: 0,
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
    /// Declared structs: field names and types in declaration order (v0.12).
    structs: HashMap<String, Vec<(String, Type)>>,
    scopes: Vec<HashMap<String, Binding>>,
    /// Set right before checking a call argument or a `for` source, the only
    /// places a borrow may appear. `synth` consumes it, so nested expressions
    /// never inherit it.
    allow_borrow: bool,
    /// Scope index holding the current function's parameters. A returned
    /// borrow must root in one of them (`SFR-E0036`).
    param_scope: Option<usize>,
    /// Number of loops around the current statement; `break` / `continue`
    /// need at least one (`SFR-E0038`).
    loops: u32,
}

impl Checker {
    fn register(&mut self, program: &Program) {
        self.register_structs(program);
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
                Item::Struct(_) => {}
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
                    } else if self.structs.contains_key(&func.name) {
                        self.emit(
                            ErrorId::DuplicateDef,
                            func.name_span,
                            format!("`{}` is already defined as a struct", func.name),
                            Some("Functions and structs share one namespace. Rename the function or the struct.".into()),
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

    /// Record every struct, then check field types and reject a struct that
    /// contains itself without an array in between.
    fn register_structs(&mut self, program: &Program) {
        let decls: Vec<&StructDecl> = program
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Struct(decl) => Some(decl),
                _ => None,
            })
            .collect();
        for decl in &decls {
            if self.structs.contains_key(&decl.name) {
                self.emit(
                    ErrorId::DuplicateDef,
                    decl.name_span,
                    format!("struct `{}` is already defined", decl.name),
                    Some("Rename one of the structs, or remove the duplicate.".into()),
                    None,
                    None,
                );
                continue;
            }
            let mut fields: Vec<(String, Type)> = Vec::new();
            for field in &decl.fields {
                if fields.iter().any(|(name, _)| *name == field.name) {
                    self.emit(
                        ErrorId::DuplicateDef,
                        field.name_span,
                        format!(
                            "field `{}` is already declared in `{}`",
                            field.name, decl.name
                        ),
                        Some("Rename one of the fields, or remove the duplicate.".into()),
                        None,
                        None,
                    );
                    continue;
                }
                fields.push((field.name.clone(), field.ty.clone()));
            }
            self.structs.insert(decl.name.clone(), fields);
        }
        // Field types can name structs declared later, so resolve them after
        // every struct is known.
        for decl in &decls {
            for field in &decl.fields {
                if field.ty.contains_ref() {
                    self.ref_outside_param(field.span, &field.ty, "inside a struct field");
                }
                let resolved = self.resolve_type(&field.ty, field.span);
                if resolved == Type::Error {
                    if let Some(fields) = self.structs.get_mut(&decl.name) {
                        for (name, ty) in fields.iter_mut() {
                            if *name == field.name {
                                *ty = Type::Error;
                            }
                        }
                    }
                }
            }
        }
        for decl in &decls {
            if self.contains_itself(&decl.name) {
                self.emit(
                    ErrorId::RecursiveStruct,
                    decl.name_span,
                    format!("struct `{}` contains itself, so no value of it can be built", decl.name),
                    Some("Put the inner value in an array, for example `kids: [Tree]`. An array can be empty, so the type is finite.".into()),
                    None,
                    None,
                );
            }
        }
    }

    /// True when `name` reaches itself through fields held directly (not
    /// through an array, which may be empty).
    fn contains_itself(&self, name: &str) -> bool {
        let mut stack: Vec<&str> = self.direct_struct_fields(name);
        let mut seen: Vec<&str> = Vec::new();
        while let Some(next) = stack.pop() {
            if next == name {
                return true;
            }
            if seen.contains(&next) {
                continue;
            }
            seen.push(next);
            stack.extend(self.direct_struct_fields(next));
        }
        false
    }

    fn direct_struct_fields(&self, name: &str) -> Vec<&str> {
        self.structs
            .get(name)
            .map(|fields| {
                fields
                    .iter()
                    .filter_map(|(_, ty)| match ty {
                        Type::Struct(inner) => Some(inner.as_str()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The type as written, with every struct name checked. An unknown name is
    /// `SFR-E0039` and turns the whole type into the poison `Error`.
    fn resolve_type(&mut self, ty: &Type, span: Span) -> Type {
        match ty {
            Type::Struct(name) if !self.structs.contains_key(name) => {
                self.emit(
                    ErrorId::UnknownType,
                    span,
                    format!("unknown type `{name}`"),
                    Some(format!(
                        "Declare it with `struct {name} {{ field: type }}`, or use `int`, `string`, `bool`, or `[T]`."
                    )),
                    None,
                    None,
                );
                Type::Error
            }
            Type::Array(inner) => match self.resolve_type(inner, span) {
                Type::Error => Type::Error,
                inner => Type::Array(Box::new(inner)),
            },
            Type::Ref(inner) => match self.resolve_type(inner, span) {
                Type::Error => Type::Error,
                inner => Type::Ref(Box::new(inner)),
            },
            Type::RefMut(inner) => match self.resolve_type(inner, span) {
                Type::Error => Type::Error,
                inner => Type::RefMut(Box::new(inner)),
            },
            other => other.clone(),
        }
    }

    fn check_items(&mut self, program: &Program) {
        for item in &program.items {
            match item {
                Item::Struct(_) => {}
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
            let nested = if param.ty.is_ref() {
                param.ty.referent().contains_ref()
            } else {
                param.ty.contains_ref()
            };
            if nested {
                self.ref_outside_param(param.span, &param.ty, "inside another type");
            }
            let ty = self.resolve_type(&param.ty, param.span);
            self.define(&param.name, ty, false, param.name_span);
        }
        // A function may return `&T` / `&mut T` (v0.6), but not a type that
        // contains a borrow inside it.
        let nested_ret = if func.ret.is_ref() {
            func.ret.referent().contains_ref()
        } else {
            func.ret.contains_ref()
        };
        if nested_ret {
            self.ref_outside_param(func.name_span, &func.ret, "inside a return type");
        }
        self.param_scope = Some(self.scopes.len() - 1);
        let ret = self.resolve_type(&func.ret, func.name_span);
        let returns = self.check_block(&func.body, Some(&ret), None);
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
        self.param_scope = None;
        self.scopes.pop();
    }

    fn check_block(&mut self, block: &Block, ret: Option<&Type>, seed: Option<Seed>) -> bool {
        self.scopes.push(HashMap::new());
        if let Some(seed) = seed {
            self.define(&seed.name, seed.ty, seed.mutable, seed.span);
        }
        let mut always = false;
        // After `return`, `break`, or `continue` the rest of the block never runs.
        let mut stopped = false;
        for stmt in &block.stmts {
            if always || stopped {
                self.emit(
                    ErrorId::Unreachable,
                    stmt.span(),
                    "unreachable statement",
                    Some("Remove this statement, or move it ahead of the `return`, `break`, or `continue`.".into()),
                    None,
                    None,
                );
            }
            if self.check_stmt(stmt, ret) {
                always = true;
            }
            if matches!(stmt, Stmt::Break { .. } | Stmt::Continue { .. }) {
                stopped = true;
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
                // v0.7: a local may hold a borrow (`r := &xs`, `r := first(&xs)`)
                // for the rest of its block.
                let borrow_init = matches!(init, Expr::Borrow { .. } | Expr::Call { .. });
                let bound = if let Some(ann) = ty {
                    let nested = if ann.is_ref() {
                        ann.referent().contains_ref()
                    } else {
                        ann.contains_ref()
                    };
                    if nested {
                        self.ref_outside_param(*name_span, ann, "inside a local's type");
                    }
                    let ann = self.resolve_type(ann, *name_span);
                    self.allow_borrow = borrow_init;
                    let _ = self.check_expr(init, Some(&ann));
                    self.allow_borrow = false;
                    ann
                } else {
                    self.allow_borrow = borrow_init;
                    let ty = self.check_expr(init, None);
                    self.allow_borrow = false;
                    ty
                };
                if *mutable && bound.is_ref() {
                    self.emit(
                        ErrorId::RefOutsideParam,
                        *name_span,
                        format!("a borrow local cannot be `mut`: `{name}` holds `{bound}`"),
                        Some(format!("Drop `mut`. To borrow something else, declare a new local, for example `{name}2 := &other`.")),
                        Some("immutable binding".into()),
                        Some(bound.to_string()),
                    );
                }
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
            Stmt::PlaceAssign {
                name,
                name_span,
                path,
                value,
                ..
            } => {
                self.check_place_assign(name, *name_span, path, value);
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
                    Some(expected) if expected.is_ref() => {
                        self.allow_borrow = true;
                        let actual = self.check_expr(value, Some(expected));
                        self.allow_borrow = false;
                        let want_mut = matches!(expected, Type::RefMut(_));
                        if actual != Type::Error && !self.rooted_in_param(value, want_mut) {
                            self.emit(
                                ErrorId::ReturnedBorrowOrigin,
                                value.span(),
                                "a returned borrow must point into a borrowed parameter",
                                Some("Return `&param` or `&param[i]` for a `&` or `&mut` parameter. A borrow of a local would outlive it; return an owned value (`clone(...)`) instead.".into()),
                                Some("borrow of a parameter".into()),
                                None,
                            );
                        }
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
                self.loops += 1;
                let _ = self.check_block(body, ret, None);
                self.loops -= 1;
                false
            }
            Stmt::For {
                name,
                name_span,
                iter,
                body,
                ..
            } => {
                let borrowed = match iter {
                    Expr::Borrow { mutable, .. } => Some(*mutable),
                    _ => None,
                };
                self.allow_borrow = borrowed.is_some();
                let iter_ty = self.check_expr(iter, None);
                self.allow_borrow = false;
                let elem = match iter_ty.referent().clone() {
                    Type::Array(inner) => match borrowed {
                        Some(true) => Type::RefMut(inner),
                        Some(false) => Type::Ref(inner),
                        None => *inner,
                    },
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
                self.loops += 1;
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
                self.loops -= 1;
                false
            }
            Stmt::Expr { expr, .. } => {
                let _ = self.check_expr(expr, None);
                false
            }
            Stmt::Block { body, .. } => self.check_block(body, ret, None),
            Stmt::While { cond, body, .. } => {
                self.demand(cond, &Type::Bool, ErrorId::ConditionNotBool, "while");
                self.loops += 1;
                let _ = self.check_block(body, ret, None);
                self.loops -= 1;
                false
            }
            Stmt::Break { span } | Stmt::Continue { span } => {
                if self.loops == 0 {
                    let word = if matches!(stmt, Stmt::Break { .. }) {
                        "break"
                    } else {
                        "continue"
                    };
                    self.emit(
                        ErrorId::LoopControlOutside,
                        *span,
                        format!("`{word}` is only valid inside a loop"),
                        Some("Use it inside `while`, `for`, or `repeat`. To leave a function early, use `return`.".into()),
                        None,
                        None,
                    );
                }
                false
            }
        }
    }

    fn check_assign(&mut self, name: &str, name_span: Span, value: &Expr) {
        if let Some(binding) = self.lookup(name) {
            let target = binding.ty.referent().clone();
            match binding.ty {
                Type::Ref(_) => {
                    self.shared_write(name, name_span);
                    let _ = self.check_expr(value, Some(&target));
                    return;
                }
                Type::RefMut(_) => {
                    let _ = self.check_expr(value, Some(&target));
                    return;
                }
                _ => {}
            }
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

    fn check_place_assign(&mut self, name: &str, name_span: Span, path: &[Step], value: &Expr) {
        let Some(binding) = self.lookup(name) else {
            self.undefined(name, name_span);
            for step in path {
                if let Step::Index(index) = step {
                    let _ = self.check_expr(index, Some(&Type::Int));
                }
            }
            let _ = self.check_expr(value, None);
            return;
        };
        match binding.ty {
            Type::Ref(_) => self.shared_write(name, name_span),
            Type::RefMut(_) => {}
            _ if !binding.mutable => self.immutable(name, name_span),
            _ => {}
        }
        // Walk one level per step; the value must have the innermost type.
        let mut target = binding.ty.referent().clone();
        for (depth, step) in path.iter().enumerate() {
            target = match step {
                Step::Index(index) => {
                    let _ = self.check_expr(index, Some(&Type::Int));
                    match target {
                        Type::Array(inner) => *inner,
                        Type::Error => Type::Error,
                        other => {
                            let shown = if depth == 0 {
                                format!("`{name}`")
                            } else {
                                format!("`{name}` at depth {depth}")
                            };
                            self.emit(
                                ErrorId::NotIndexable,
                                name_span,
                                format!("cannot index {shown} because it has type `{other}`"),
                                Some(
                                    "Each index in an assignment needs an array at that level."
                                        .into(),
                                ),
                                Some("array".into()),
                                Some(other.to_string()),
                            );
                            Type::Error
                        }
                    }
                }
                Step::Field { name: field, span } => self.field_type(&target, field, *span),
            };
        }
        let expected = (target != Type::Error).then_some(target);
        let _ = self.check_expr(value, expected.as_ref());
    }

    /// Type of `field` on a value of type `recv` (already a referent).
    /// A missing field, or a value that is not a struct, is `SFR-E0040`.
    fn field_type(&mut self, recv: &Type, field: &str, span: Span) -> Type {
        let struct_name = match recv {
            Type::Error => return Type::Error,
            Type::Struct(name) => name,
            other => {
                self.emit(
                    ErrorId::NoSuchField,
                    span,
                    format!("type `{other}` has no fields, so `.{field}` does not exist"),
                    Some("Only struct values have fields. Index an array with `[i]`.".into()),
                    Some("struct".into()),
                    Some(other.to_string()),
                );
                return Type::Error;
            }
        };
        let fields = self.structs.get(struct_name).cloned().unwrap_or_default();
        match fields.iter().find(|(name, _)| name == field) {
            Some((_, ty)) => ty.clone(),
            None => {
                let names: Vec<&str> = fields.iter().map(|(name, _)| name.as_str()).collect();
                self.emit(
                    ErrorId::NoSuchField,
                    span,
                    format!("struct `{struct_name}` has no field `{field}`"),
                    Some(format!("Its fields are: {}.", names.join(", "))),
                    None,
                    Some(field.to_string()),
                );
                Type::Error
            }
        }
    }

    /// `Name(field: value, ...)`: every declared field named exactly once.
    fn synth_struct_literal(
        &mut self,
        name: &str,
        name_span: Span,
        inits: &[FieldInit],
        span: Span,
    ) -> Type {
        if let Some(binding) = self.lookup(name) {
            self.emit(
                ErrorId::StructLiteral,
                name_span,
                format!(
                    "`{name}` is a local of type `{}` here, so it cannot build a struct",
                    binding.ty
                ),
                Some(format!(
                    "Rename the local. It hides the struct `{name}` for the rest of its block."
                )),
                None,
                Some(binding.ty.to_string()),
            );
            for init in inits {
                let _ = self.check_expr(&init.value, None);
            }
            return Type::Error;
        }
        let Some(fields) = self.structs.get(name).cloned() else {
            let fix = if self.functions.contains_key(name) {
                Some(format!(
                    "`{name}` is a function. Pass its arguments by position: `{name}(a, b)`."
                ))
            } else {
                None
            };
            match fix {
                Some(fix) => self.emit(
                    ErrorId::StructLiteral,
                    span,
                    format!("named fields are only for structs, and `{name}` is a function"),
                    Some(fix),
                    None,
                    None,
                ),
                None => self.undefined(name, name_span),
            }
            for init in inits {
                let _ = self.check_expr(&init.value, None);
            }
            return Type::Error;
        };
        let mut seen: Vec<&str> = Vec::new();
        for init in inits {
            let declared = fields.iter().find(|(field, _)| *field == init.name);
            if seen.contains(&init.name.as_str()) {
                self.emit(
                    ErrorId::StructLiteral,
                    init.name_span,
                    format!("field `{}` is given twice", init.name),
                    Some("Name each field once.".into()),
                    None,
                    None,
                );
            } else if declared.is_none() {
                self.emit(
                    ErrorId::StructLiteral,
                    init.name_span,
                    format!("struct `{name}` has no field `{}`", init.name),
                    Some(format!(
                        "Its fields are: {}.",
                        fields
                            .iter()
                            .map(|(f, _)| f.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )),
                    None,
                    None,
                );
            }
            seen.push(&init.name);
            let expected = declared.map(|(_, ty)| ty.clone());
            let _ = self.check_expr(&init.value, expected.as_ref());
        }
        let missing: Vec<&str> = fields
            .iter()
            .map(|(field, _)| field.as_str())
            .filter(|field| !seen.contains(field))
            .collect();
        if !missing.is_empty() {
            self.emit(
                ErrorId::StructLiteral,
                span,
                format!("missing field(s) in `{name}`: {}", missing.join(", ")),
                Some("Give every field a value. SARFAR has no default field values.".into()),
                None,
                None,
            );
        }
        Type::Struct(name.to_string())
    }

    /// `Name(a, b)` where `Name` is a struct: fields must be named.
    fn positional_struct(&mut self, name: &str, args: &[Expr], span: Span) -> Type {
        let fields = self.structs.get(name).cloned().unwrap_or_default();
        let example = fields
            .iter()
            .map(|(field, _)| format!("{field}: ..."))
            .collect::<Vec<_>>()
            .join(", ");
        self.emit(
            ErrorId::StructLiteral,
            span,
            format!("struct `{name}` is built with named fields"),
            Some(format!("Write `{name}({example})`.")),
            None,
            None,
        );
        for arg in args {
            let _ = self.check_expr(arg, None);
        }
        Type::Struct(name.to_string())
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

    /// True when a returned borrow points into the caller's data: a borrow of a
    /// borrowed parameter (or an element of one), or a call to a function
    /// returning a borrow whose borrowed arguments are all rooted that way.
    fn rooted_in_param(&self, expr: &Expr, want_mut: bool) -> bool {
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
            Expr::Call { callee, args, .. } => {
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

    fn returns_borrow(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Call { callee, .. } => match callee.as_ref() {
                Expr::Name { name, .. } => {
                    self.functions.get(name).is_some_and(|sig| sig.ret.is_ref())
                }
                _ => false,
            },
            _ => false,
        }
    }

    fn shared_write(&mut self, name: &str, span: Span) {
        self.emit(
            ErrorId::BorrowMutability,
            span,
            format!("cannot assign through `{name}` because it is a shared borrow"),
            Some(format!(
                "Take the parameter as `&mut ...` and pass `&mut ...` at the call, or work on `clone({name})`."
            )),
            Some("&mut".into()),
            Some("&".into()),
        );
    }

    fn ref_outside_param(&mut self, span: Span, ty: &Type, place: &str) {
        self.emit(
            ErrorId::RefOutsideParam,
            span,
            format!("reference type `{ty}` is not allowed {place}"),
            Some("Borrow types `&T` and `&mut T` may only be the whole type of a function parameter. Use the owned type, or `clone` the value.".into()),
            Some("parameter type".into()),
            Some(ty.to_string()),
        );
    }

    /// `if` conditions and `repeat` counts use their own ids. Other mismatches
    /// stay `SFR-E0008` so existing codes are not renumbered.
    fn demand(&mut self, expr: &Expr, expected: &Type, id: ErrorId, kind: &str) {
        let actual = self.check_expr(expr, None);
        if actual == Type::Error || actual == *expected {
            return;
        }
        let place = match kind {
            "if" => "`if` condition must be `bool`",
            "while" => "`while` condition must be `bool`",
            _ => "`repeat` count must be `int`",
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
                if exp.is_ref() && actual == *exp.referent() {
                    self.borrow_hint(expr, exp, &actual);
                } else {
                    self.type_mismatch(expr.span(), exp, &actual);
                }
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

    /// An owned value passed where a borrow is expected. Say how to borrow it.
    fn borrow_hint(&mut self, expr: &Expr, expected: &Type, actual: &Type) {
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

    fn synth(&mut self, expr: &Expr, expected: Option<&Type>) -> Type {
        let allow_borrow = std::mem::take(&mut self.allow_borrow);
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
                    // A borrow reads as the value it points at.
                    return binding.ty.referent().clone();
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
                if self.structs.contains_key(name) {
                    self.emit(
                        ErrorId::UndefinedName,
                        *span,
                        format!("`{name}` is a struct, not a value"),
                        Some(format!(
                            "Build one with named fields, for example `{name}(field: value)`."
                        )),
                        None,
                        Some("struct".into()),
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
            Expr::Call { callee, args, span } => {
                let ret = self.synth_call(callee, args, *span);
                // A returned borrow reads as its referent unless it is passed
                // straight on to a borrow parameter or returned again.
                let kept =
                    expected.is_some_and(Type::is_ref) || (allow_borrow && expected.is_none());
                if ret.is_ref() && !kept {
                    ret.referent().clone()
                } else {
                    ret
                }
            }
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
            Expr::Field {
                recv,
                field,
                field_span,
                ..
            } => {
                let recv_ty = self.check_expr(recv, None);
                self.field_type(recv_ty.referent(), field, *field_span)
            }
            Expr::Struct {
                name,
                name_span,
                fields,
                span,
            } => self.synth_struct_literal(name, *name_span, fields, *span),
            Expr::Array { elems, span } => self.synth_array(elems, *span, expected),
            Expr::Clone { expr, .. } => self.check_expr(expr, expected.map(Type::referent)),
            Expr::Borrow {
                mutable,
                expr: inner,
                span,
            } => self.synth_borrow(*mutable, inner, *span, allow_borrow),
        }
    }

    fn synth_borrow(&mut self, mutable: bool, inner: &Expr, span: Span, allowed: bool) -> Type {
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

        if let Some(which) = Builtin::from_name(name) {
            // A declared function or struct takes the name from the built-in,
            // matching `ast::builtin_target`, which the later passes use.
            if !self.functions.contains_key(name)
                && !self.structs.contains_key(name)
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
    fn synth_builtin(&mut self, which: Builtin, args: &[Expr], span: Span) -> Type {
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
    fn expect_sequence(&mut self, arg: &Expr, ty: &Type, name: &str) -> bool {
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

    fn builtin_mismatch(&mut self, arg: &Expr, name: &str, expected: &str, actual: &Type) {
        self.emit(
            ErrorId::TypeMismatch,
            arg.span(),
            format!("`{name}` expects {expected}, found `{actual}`"),
            Some(format!("Pass {expected} to `{name}`.")),
            Some(expected.to_string()),
            Some(actual.to_string()),
        );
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
