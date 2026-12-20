//! Contracts (v0.74): the `requires` and `ensures` clauses of a function,
//! and the `invariant` clauses of a struct.
//!
//! A clause is a `bool` expression checked in a scope of its own: a
//! function's parameters for `requires`, the parameters and `result` for
//! `ensures`, and a struct's fields for `invariant`. It never sees the
//! body's locals. This pass types the clauses and refuses an assignment
//! through a `&mut` parameter; the move checker refuses moves and `&mut`
//! loans, and `crate::contracts` refuses input and output (`SFR-E0106`).
//!
//! A trait method's clauses are checked once, with `Self` opaque, like a
//! default method's body. Lowering copies them into every `impl` of the
//! method, so the `impl` may not add a `requires` of its own, and must
//! name its parameters as the trait does.

use std::collections::HashMap;

use super::{Checker, FuncSig};
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

/// The clause being checked.
pub(super) struct ContractCx {
    pub(super) kind: ContractKind,
    /// Number of scopes open outside the clause: a name found below it is a
    /// parameter, `result`, or a field, which a clause may only read.
    pub(super) floor: usize,
    /// The condition as written, for fixes.
    pub(super) text: String,
    /// The function, when the clause is an `ensures` of a function declared
    /// without `-> type` (v0.72), which has no `result` to name.
    pub(super) no_result: Option<String>,
}

/// What an `impl` method inherits (v0.74): the trait whose method of the
/// same name has clauses, and the type that `Self` is in the `impl`.
#[derive(Clone)]
pub(super) struct Inherited {
    pub(super) trait_name: String,
    pub(super) self_ty: Type,
}

/// The type `result` has in an `ensures` of a function that returns `ret`:
/// the value inside `Ok` for a `Result`, since a clause says nothing about
/// a failure, and `ret` itself otherwise.
pub(super) fn result_type(ret: &Type) -> Type {
    match ret {
        Type::Enum(name, args) if name == "Result" && args.len() == 2 => args[0].clone(),
        other => other.clone(),
    }
}

/// The name as written, for a name the loader made unreachable (v0.74):
/// a bare name in a module that only the program importing the module
/// declares (see [`crate::namespaces::HIDDEN`]).
pub(super) fn hidden_name(name: &str) -> Option<&str> {
    name.strip_prefix(crate::namespaces::HIDDEN)
}

/// The fix for a name of the importing program used in a module.
pub(super) fn hidden_fix(bare: &str) -> String {
    format!("A file imported with an alias or a list sees its own items, the files it imports itself, the built-ins, and the prelude, never the items of the program that imports it. Declare `{bare}` in this file, or import the file that declares it here, for example `import \"file.sfr\" ({bare})`.")
}

impl Checker {
    /// `SFR-E0007` for a function of the program named like a built-in
    /// function or a function of the prelude (v0.74), in any file. Until
    /// v0.73 such a function took the name, so a body could change what
    /// `sum`, `sign`, `len`, or `all` mean in the clause that checks it.
    /// A local, a parameter, a field, or a method may still have the name:
    /// none of them answers a call `sum(xs)`. The function is registered
    /// all the same, so that its calls are checked against it and the one
    /// error stands alone; nothing runs.
    pub(super) fn reserved_function(&mut self, func: &Function, prelude: &[Item]) {
        if crate::prelude::in_prelude(func.name_span.start.line) {
            return;
        }
        let name = declared_name(&func.name);
        let shown =
            |params: Vec<String>, ret: &Type| format!("{name}({}) -> {ret}", params.join(", "));
        let (what, signature) = if let Some(which) = Builtin::from_name(name) {
            let (params, ret) = super::builtin_signature(which, &[], false);
            let params = params
                .iter()
                .map(|(param, ty)| format!("{param}: {ty}"))
                .collect();
            let more = if super::builtin_forms(which).len() > 1 {
                " (and for other types)"
            } else {
                ""
            };
            (
                "a built-in function",
                format!("{}`{more}", shown(params, &ret)),
            )
        } else {
            let found = prelude.iter().find_map(|item| match item {
                Item::Function(f) if f.name == name => Some(f),
                _ => None,
            });
            let Some(prelude) = found else {
                return;
            };
            let params = prelude
                .params
                .iter()
                .map(|p| format!("{}: {}", p.name, p.ty))
                .collect();
            (
                "a function of the prelude",
                format!("{}`", shown(params, &prelude.ret)),
            )
        };
        self.emit(
            ErrorId::DuplicateDef,
            func.name_span,
            format!("`{name}` is {what}, and a program cannot declare a function of that name"),
            Some(format!("`{signature} is built in: remove this function and call it. If yours does something else, give it a name of its own, for example `{name}_of`, here and in every call. A local, a parameter, a field, or a method may be named `{name}`.")),
            None,
            None,
        );
    }

    /// The clauses of the function being checked, whose parameters are the
    /// innermost scope.
    pub(super) fn check_contracts(&mut self, func: &Function, ret: &Type) {
        if func.contracts.is_empty() {
            return;
        }
        let ensures = func
            .contracts
            .iter()
            .any(|c| c.kind == ContractKind::Ensures);
        if ensures {
            if let Some(param) = func.params.iter().find(|p| p.name == RESULT) {
                self.emit(
                    ErrorId::DuplicateDef,
                    param.name_span,
                    format!("the parameter `{RESULT}` would hide the returned value, which `ensures` calls `{RESULT}`"),
                    Some(format!("Rename the parameter, for example to `value`: inside `ensures`, `{RESULT}` always names what the function returns.")),
                    None,
                    None,
                );
                return;
            }
        }
        for clause in &func.contracts {
            match clause.kind {
                // A function without `-> type` (v0.72) returns nothing: its
                // `ensures` is checked when it ends, about its parameters,
                // and `result` is not a name.
                ContractKind::Ensures if func.ret.is_nothing() => {
                    self.check_clause(clause, Some(func.name.clone()));
                }
                ContractKind::Ensures => {
                    self.scopes.push(HashMap::new());
                    self.define(RESULT, result_type(ret), false, clause.word_span);
                    self.check_clause(clause, None);
                    self.scopes.pop();
                }
                _ => self.check_clause(clause, None),
            }
        }
    }

    /// One clause, in the scopes that are open: a `bool` that only reads.
    fn check_clause(&mut self, clause: &Contract, no_result: Option<String>) {
        let word = clause.kind.word();
        let text = clause.source.clone();
        let outer = self.contract.replace(ContractCx {
            kind: clause.kind,
            floor: self.scopes.len(),
            text: text.clone(),
            no_result,
        });
        // A clause is not part of the body: no `return` type, no loop.
        let outer_ret = self.current_ret.take();
        let outer_loops = std::mem::take(&mut self.loops);
        let outer_param_scope = self.param_scope.take();
        let actual = self.check_expr(&clause.cond, None);
        self.param_scope = outer_param_scope;
        self.loops = outer_loops;
        self.current_ret = outer_ret;
        self.contract = outer;
        if actual == Type::Error || actual == Type::Bool {
            return;
        }
        let article = if clause.kind == ContractKind::Requires {
            "a"
        } else {
            "an"
        };
        let example = match actual.referent() {
            Type::Int => Some(format!("{text} > 0")),
            Type::Decimal => Some(format!("{text} > 0d")),
            Type::Money(_) => Some(format!("sign({text}) > 0")),
            Type::Array(_) | Type::String => Some(format!("len({text}) > 0")),
            Type::Enum(name, _) if name == "Option" => Some(format!("{text}.is_some()")),
            Type::Enum(name, _) if name == "Result" => Some(format!("{text}.is_ok()")),
            _ => None,
        };
        let fix = match example {
            Some(example) => format!(
                "A clause is a condition. Say what must hold of the value, for example `{word} {example}`."
            ),
            None => "A clause is a condition: change this expression so it has type `bool`.".into(),
        };
        self.emit(
            ErrorId::ConditionNotBool,
            clause.cond.span(),
            format!("{article} `{word}` clause must be a `bool`, found `{actual}`"),
            Some(fix),
            Some("bool".into()),
            Some(actual.to_string()),
        );
    }

    /// `SFR-E0106` when the clause being checked assigns to `name`, a
    /// binding from outside it: only a `&mut` parameter could be written
    /// at all, and a clause must leave what it reads as it found it.
    pub(super) fn contract_write(&mut self, name: &str, span: Span) {
        let Some(cx) = &self.contract else {
            return;
        };
        let outside = (0..self.scopes.len())
            .rev()
            .find(|&i| self.scopes[i].contains_key(name))
            .is_some_and(|depth| depth < cx.floor);
        if !outside {
            return;
        }
        let word = cx.kind.word();
        self.emit(
            ErrorId::ContractNotAllowed,
            span,
            format!("a contract only reads: `{word}` cannot assign to `{name}`"),
            Some(format!("Remove the assignment from the clause: checking `{word}` must leave `{name}` as it found it. Change `{name}` in the function's body instead.")),
            None,
            None,
        );
    }

    /// The fix for `result` used in a `requires`, where no such name exists.
    pub(super) fn result_outside_ensures(&mut self, name: &str, span: Span) -> bool {
        let Some(cx) = &self.contract else {
            return false;
        };
        if name != RESULT {
            return false;
        }
        if cx.kind == ContractKind::Ensures {
            let Some(func) = cx.no_result.clone() else {
                return false;
            };
            self.emit(
                ErrorId::NoValue,
                span,
                format!("`{func}` returns nothing, so its `ensures` has no `{RESULT}` to name"),
                Some(format!("`{RESULT}` is the value a function returns, and `{func}` is declared without `-> type`. To check a value, declare it, `-> type` after the parameters, and `return` it on every path. Without a result, an `ensures` names the parameters, and is checked whenever `{func}` ends, at a bare `return` or at the end of its body.")),
                Some("a value".into()),
                Some("nothing".into()),
            );
            return true;
        }
        let (word, text) = (cx.kind.word(), cx.text.clone());
        let fix = if cx.kind == ContractKind::Requires {
            format!("`{RESULT}` is the value a function returns, so only `ensures` can name it: write `ensures {text}`. A `requires` is checked before the function runs.")
        } else {
            format!("`{RESULT}` is the value a function returns, which only an `ensures` clause of a function can name. An `{word}` names the struct's fields.")
        };
        self.emit(
            ErrorId::UndefinedName,
            span,
            format!("undefined name `{name}`"),
            Some(fix),
            None,
            None,
        );
        true
    }

    /// The clauses of every method of `decl`, each checked once with
    /// `Self` opaque and the trait's own methods callable on it.
    pub(super) fn check_trait_contracts(&mut self, decl: &TraitDecl) {
        if !self.traits.contains_key(&decl.name) {
            return;
        }
        for method in &decl.methods {
            if method.contracts.is_empty() {
                continue;
            }
            let func = Function {
                name: method_key(&decl.name, &method.name),
                name_span: method.name_span,
                type_params: vec![("Self".to_string(), method.name_span)],
                bounds: vec![Bound {
                    param: "Self".to_string(),
                    trait_name: decl.name.clone(),
                    span: method.name_span,
                }],
                params: method.params.clone(),
                ret: method.ret.clone(),
                contracts: method.contracts.clone(),
                body: Block {
                    stmts: Vec::new(),
                    span: method.span,
                },
                span: method.span,
                public: false,
                entry: None,
            };
            let names = vec!["Self".to_string()];
            let saved_bounds = self.bounds_scope.len();
            self.enter_bounds(&func);
            self.with_type_scope(&names, |cx| {
                cx.scopes.push(HashMap::new());
                for param in &func.params {
                    let ty = cx.resolve_type_quiet(&param.ty);
                    cx.define(&param.name, ty, false, param.name_span);
                }
                let ret = cx.resolve_type_quiet(&func.ret);
                cx.check_contracts(&func, &ret);
                cx.scopes.pop();
            });
            self.bounds_scope.truncate(saved_bounds);
        }
    }

    /// What `impl Trait for Type` owes the trait's contracts: no `requires`
    /// of its own on a trait method, and the trait's parameter names where
    /// the trait's clauses name them. Records which methods inherit.
    pub(super) fn check_impl_contracts(&mut self, block: &ImplBlock, impl_ty: &Type) {
        let Some((trait_name, _)) = &block.trait_name else {
            return;
        };
        let Some(info) = self.traits.get(trait_name) else {
            return;
        };
        let declared: Vec<(String, FuncSig)> = info.methods.clone();
        let with_clauses = info.contracts.clone();
        for method in &block.methods {
            if !declared.iter().any(|(name, _)| *name == method.name) {
                continue;
            }
            if let Some(clause) = method
                .contracts
                .iter()
                .find(|c| c.kind == ContractKind::Requires)
            {
                self.emit(
                    ErrorId::ContractNotAllowed,
                    clause.word_span,
                    format!(
                        "`impl {trait_name} for {}` cannot add a `requires` to `{}`: a caller that only knows `{trait_name}` could not know to meet it",
                        block.type_name, method.name
                    ),
                    Some(format!(
                        "Move `{}` to `{}` in `trait {trait_name}`, where every caller sees it, or check the condition in the body and return an error. An `impl` may add `ensures` clauses: it may promise more, never ask for more.",
                        clause.text(),
                        method.name
                    )),
                    None,
                    None,
                );
            }
            let Some(wanted) = with_clauses.get(&method.name) else {
                continue;
            };
            let key = method_key(&block.type_name, &method.name);
            for (param, want) in method.params.iter().zip(wanted) {
                if param.name != *want {
                    self.emit(
                        ErrorId::ContractNotAllowed,
                        param.name_span,
                        format!(
                            "the parameter `{}` of `{key}` must be named `{want}`, as in `{trait_name}`, whose contract names it",
                            param.name
                        ),
                        Some(format!(
                            "Rename the parameter `{}` to `{want}`, here and in the body: the clauses `{key}` inherits from `{trait_name}` are written with the trait's parameter names.",
                            param.name
                        )),
                        None,
                        None,
                    );
                }
            }
            self.inherited.insert(
                key,
                Inherited {
                    trait_name: trait_name.clone(),
                    self_ty: impl_ty.clone(),
                },
            );
        }
    }

    /// The `invariant` clauses of a struct, with its fields in scope.
    pub(super) fn check_invariants(&mut self, decl: &StructDecl) {
        if decl.invariants.is_empty() {
            return;
        }
        let Some(fields) = self.structs.get(&decl.name).cloned() else {
            return;
        };
        let names = self
            .type_params
            .get(&decl.name)
            .cloned()
            .unwrap_or_default();
        self.with_type_scope(&names, |cx| {
            cx.scopes.push(HashMap::new());
            for field in &decl.fields {
                let ty = fields
                    .iter()
                    .find(|(name, _)| *name == field.name)
                    .map(|(_, ty)| ty.clone())
                    .unwrap_or(Type::Error);
                // A field named twice was reported where the struct was
                // registered.
                if cx
                    .scopes
                    .last()
                    .is_some_and(|s| !s.contains_key(&field.name))
                {
                    cx.define(&field.name, ty, false, field.name_span);
                }
            }
            for clause in &decl.invariants {
                cx.check_clause(clause, None);
            }
            cx.scopes.pop();
        });
    }
}
