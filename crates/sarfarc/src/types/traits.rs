//! Traits (v0.23): `trait` declarations, `impl Trait for Type`, and bounds on
//! type parameters (`show[T: Trait](x: &T)`).
//!
//! A trait is a set of method signatures written with `Self`. Implementing it
//! registers the methods as `Type.name`, exactly like an inherent `impl`, so a
//! call on a value of a known type is the plain call it always was. Inside a
//! generic function a method of a bound is the plain call `Trait.method(...)`,
//! checked by treating `Self` as one more type parameter that the receiver
//! fixes; [`super::lower`] resolves it to the implementing type's function
//! once the program is known. Nothing is looked up at run time.

use std::collections::HashMap;

use super::generics::{substitute, Subst};
use super::lower::CallInfo;
use super::{Checker, FuncSig};
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

/// A declared trait: its methods, in declaration order, with `Self` as the
/// type parameter named `Self`.
pub(super) struct TraitInfo {
    pub(super) methods: Vec<(String, FuncSig)>,
    /// Parameter names of each method, for messages that show a signature.
    names: HashMap<String, Vec<String>>,
    /// The parameter names of each method that has `requires` or `ensures`
    /// clauses (v0.74), which every `impl` of it inherits.
    pub(super) contracts: HashMap<String, Vec<String>>,
}

const SELF: &str = "Self";

impl Checker {
    /// Record every trait and register its methods as the body-less functions
    /// `Trait.method` that calls through a bound refer to.
    pub(super) fn register_traits(&mut self, program: &Program) {
        for item in &program.items {
            let Item::Trait(decl) = item else {
                continue;
            };
            if self.trait_name_taken(decl) {
                continue;
            }
            // `to_json` and `from_json` always mean the built-in (v0.77).
            for method in &decl.methods {
                let _ = self.reserved_json_method(&decl.name, &method.name, method.name_span);
            }
            let methods = self.trait_methods(decl);
            for (name, sig) in &methods {
                self.functions
                    .insert(method_key(&decl.name, name), sig.clone());
            }
            let mut names: HashMap<String, Vec<String>> = HashMap::new();
            for method in &decl.methods {
                names
                    .entry(method.name.clone())
                    .or_insert_with(|| method.params.iter().map(|p| p.name.clone()).collect());
            }
            let mut contracts: HashMap<String, Vec<String>> = HashMap::new();
            for method in &decl.methods {
                if !method.contracts.is_empty() {
                    contracts
                        .entry(method.name.clone())
                        .or_insert_with(|| method.params.iter().map(|p| p.name.clone()).collect());
                }
            }
            self.traits.insert(
                decl.name.clone(),
                TraitInfo {
                    methods,
                    names,
                    contracts,
                },
            );
        }
    }

    fn trait_name_taken(&mut self, decl: &TraitDecl) -> bool {
        let name = &decl.name;
        let what = if super::generics::is_builtin_type_name(name) {
            format!("`{name}` is a built-in type and cannot be declared again")
        } else if super::generics::is_secret_builtin_name(name) {
            self.secret_name_taken(name, decl.name_span);
            return true;
        } else if self.reserved_json_name(name, decl.name_span, "a trait") {
            return true;
        } else if self.structs.contains_key(name) || self.enums.contains_key(name) {
            format!("`{name}` is already defined as a type")
        } else if self.traits.contains_key(name) {
            format!("trait `{name}` is already defined")
        } else {
            return false;
        };
        self.emit(
            ErrorId::DuplicateDef,
            decl.name_span,
            what,
            Some(
                "Structs, enums, traits, and functions share one namespace. Rename one of them."
                    .into(),
            ),
            None,
            None,
        );
        true
    }

    fn trait_methods(&mut self, decl: &TraitDecl) -> Vec<(String, FuncSig)> {
        let mut methods: Vec<(String, FuncSig)> = Vec::new();
        let scope = [SELF.to_string()];
        for method in &decl.methods {
            if methods.iter().any(|(name, _)| *name == method.name) {
                self.emit(
                    ErrorId::DuplicateDef,
                    method.name_span,
                    format!(
                        "trait `{}` already declares a method named `{}`",
                        decl.name, method.name
                    ),
                    Some("Rename one of the methods, or remove the duplicate.".into()),
                    None,
                    None,
                );
                continue;
            }
            let (params, ret) = self.with_type_scope(&scope, |cx| {
                cx.reject_nested_refs(method);
                let params: Vec<Type> = method
                    .params
                    .iter()
                    .map(|p| cx.resolve_type(&p.ty, p.span))
                    .collect();
                (params, cx.resolve_type(&method.ret, method.name_span))
            });
            self.check_trait_self(&decl.name, method, &params);
            methods.push((
                method.name.clone(),
                FuncSig {
                    params,
                    ret,
                    bounds: Vec::new(),
                },
            ));
        }
        methods
    }

    /// A borrow may only be the whole type of a parameter or of the result.
    fn reject_nested_refs(&mut self, method: &TraitMethod) {
        for param in &method.params {
            let inner = if param.ty.is_ref() {
                param.ty.referent()
            } else {
                &param.ty
            };
            if inner.contains_ref() {
                self.ref_outside_param(param.span, &param.ty, "inside another type");
            }
        }
        let inner = if method.ret.is_ref() {
            method.ret.referent()
        } else {
            &method.ret
        };
        if inner.contains_ref() {
            self.ref_outside_param(method.name_span, &method.ret, "inside a return type");
        }
    }

    /// Every trait method takes `self` first, typed `Self`, `&Self`, or `&mut Self`
    /// (`SFR-E0045`). Dispatch looks at the receiver, so there is no
    /// associated function in a trait.
    fn check_trait_self(&mut self, trait_name: &str, method: &TraitMethod, params: &[Type]) {
        let first_ok = method.params.first().is_some_and(|p| p.name == "self")
            && params.first().is_some_and(|ty| match ty.referent() {
                Type::Param(name) => name == SELF,
                Type::Error => true,
                _ => false,
            });
        if !first_ok {
            self.emit(
                ErrorId::InvalidImpl,
                method.name_span,
                format!(
                    "method `{}` of trait `{trait_name}` must take `self` first, typed `Self`, `&Self`, or `&mut Self`",
                    method.name
                ),
                Some("Write `self: &Self` to read the value, `self: &mut Self` to change it, or `self: Self` to take it. A trait has no associated functions: calls are resolved from the receiver.".into()),
                Some("&Self".into()),
                method.params.first().map(|p| p.ty.to_string()),
            );
        }
        for param in method.params.iter().skip(1) {
            if param.name == "self" {
                self.emit(
                    ErrorId::InvalidImpl,
                    param.span,
                    "`self` must be the first parameter",
                    Some("Move `self` to the front of the parameter list.".into()),
                    None,
                    None,
                );
            }
        }
    }

    /// Validate and push the bounds of `func` for the duration of its check.
    pub(super) fn enter_bounds(&mut self, func: &Function) {
        for bound in &func.bounds {
            if !self.traits.contains_key(&bound.trait_name) {
                self.unknown_trait(&bound.trait_name, bound.span);
                continue;
            }
            let entry = (bound.param.clone(), bound.trait_name.clone());
            if !self.bounds_scope.contains(&entry) {
                self.bounds_scope.push(entry);
            }
        }
    }

    pub(super) fn unknown_trait(&mut self, name: &str, span: Span) {
        // A trait of the program that imports this module (v0.74).
        if let Some(bare) = super::contracts::hidden_name(name) {
            self.emit(
                ErrorId::UnknownTrait,
                span,
                format!("unknown trait `{bare}` in this file"),
                Some(super::contracts::hidden_fix(bare)),
                None,
                None,
            );
            return;
        }
        self.emit(
            ErrorId::UnknownTrait,
            span,
            format!("unknown trait `{name}`"),
            Some(format!(
                "Declare it with `trait {name} {{ method(self: &Self) -> type }}`. Only traits can be used as a bound or after `impl`."
            )),
            None,
            None,
        );
    }

    /// True when a value of `ty` is known to implement `trait_name`: a struct
    /// or enum with an `impl`, a type parameter bounded by it, or a `dyn`
    /// that names it (v0.56).
    pub(super) fn satisfies(&self, ty: &Type, trait_name: &str) -> bool {
        if let Some(name) = builtin_impl_name(ty) {
            return self
                .trait_impls
                .contains(&(trait_name.to_string(), name.to_string()));
        }
        match ty {
            Type::Error => true,
            Type::Struct(name, _) | Type::Enum(name, _) => self
                .trait_impls
                .contains(&(trait_name.to_string(), name.clone())),
            Type::Param(param) => self
                .bounds_scope
                .contains(&(param.clone(), trait_name.to_string())),
            Type::Dyn(traits) => traits.iter().any(|t| t == trait_name),
            _ => false,
        }
    }

    /// After inference: every bound of `callee` must hold for the type
    /// argument it got (`SFR-E0057`). Records the call for [`super::lower`]
    /// and reports an unknown argument or a failed bound.
    pub(super) fn enforce_bounds(
        &mut self,
        callee: &str,
        bounds: &[(String, String)],
        subst: &Subst,
        span: Span,
    ) {
        let mut params: Vec<(String, Type)> = Vec::new();
        let mut ok = true;
        for (param, trait_name) in bounds {
            let Some(ty) = subst.get(param) else {
                self.cannot_infer(&format!("`{callee}`"), std::slice::from_ref(param), span);
                ok = false;
                continue;
            };
            // v0.75: a bounded parameter is never a type that names a
            // currency; the call made it plain before it got here. Should
            // one get through, the call is refused, not run.
            if ty.has_currency() {
                ok = false;
                self.emit(
                    ErrorId::TypeMismatch,
                    span,
                    format!("type parameter `{param}` of `{callee}` has the bound `{trait_name}`, so it cannot stand for `{ty}`"),
                    Some(format!("An `impl {trait_name}` is written for money in every currency. Pass the value as `{}`: bind it first with that type, `x: {} := ...`.", ty.without_currency(), ty.without_currency())),
                    Some(ty.without_currency().to_string()),
                    Some(ty.to_string()),
                );
                continue;
            }
            if !params.iter().any(|(name, _)| name == param) {
                params.push((param.clone(), ty.clone()));
            }
            // An unknown trait was reported where it is written.
            if !self.traits.contains_key(trait_name) || self.satisfies(ty, trait_name) {
                continue;
            }
            ok = false;
            self.emit(
                ErrorId::UnsatisfiedBound,
                span,
                format!(
                    "type `{ty}` does not implement trait `{trait_name}`, which `{callee}` requires of `{param}`"
                ),
                Some(match ty {
                    Type::Dyn(_) => format!(
                        "A `{ty}` implements only the traits it names. Call `{callee}` with a value of a type that implements `{trait_name}`, or add `{trait_name}` after `dyn`: `dyn {} + {trait_name}`.",
                        ty.to_string().trim_start_matches("dyn ")
                    ),
                    _ => format!(
                        "Write `impl {trait_name} for {ty} {{ ... }}`, or call `{callee}` with a type that implements `{trait_name}`. Structs, enums, `int`, `float`, `string`, and `bool` can implement a trait."
                    ),
                }),
                Some(trait_name.clone()),
                Some(ty.to_string()),
            );
        }
        if ok {
            self.call_info.insert(span, CallInfo::Generic { params });
        }
    }

    /// `recv.name(args)` where `recv` has the type parameter `param`: the
    /// method must come from exactly one of its bounds.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn bound_method(
        &mut self,
        recv: &Expr,
        recv_ty: Type,
        param: &str,
        field: &str,
        field_span: Span,
        args: &[Expr],
        span: Span,
    ) -> Result<Expr, Type> {
        let mut providers: Vec<String> = Vec::new();
        for (bound_param, trait_name) in &self.bounds_scope {
            let has = self
                .traits
                .get(trait_name)
                .is_some_and(|info| info.methods.iter().any(|(name, _)| name == field));
            if bound_param == param && has && !providers.contains(trait_name) {
                providers.push(trait_name.clone());
            }
        }
        match providers.as_slice() {
            [] => {
                // Inside a default method (v0.29) `Self` is bounded by the
                // trait being declared.
                let in_default = self
                    .bounds_scope
                    .iter()
                    .find(|(p, _)| p == param && param == SELF)
                    .map(|(_, t)| t.clone());
                let (message, fix) = match in_default {
                    Some(trait_name) => (
                        format!("trait `{trait_name}` has no method `{field}`"),
                        format!("A default method can only call the methods its trait declares on `self`. Declare `{field}` in `trait {trait_name}`, or call one it has."),
                    ),
                    None => (
                        format!("type parameter `{param}` has no method `{field}`"),
                        format!("Only the methods of a bound can be called on `{param}`. Add a bound whose trait declares `{field}`, for example `[{param}: Trait]`."),
                    ),
                };
                self.emit(
                    ErrorId::NoSuchField,
                    field_span,
                    message,
                    Some(fix),
                    None,
                    Some(field.to_string()),
                );
                for arg in args {
                    let _ = self.check_loose(arg);
                }
                Err(Type::Error)
            }
            [trait_name] => {
                let key = method_key(trait_name, field);
                self.call_info.insert(
                    span,
                    CallInfo::Dispatch {
                        param: param.to_string(),
                        method: field.to_string(),
                    },
                );
                self.finish_method_call(
                    recv,
                    recv_ty,
                    &format!("{trait_name}.{field}"),
                    &key,
                    field_span,
                    args,
                    span,
                )
            }
            _ => {
                self.emit(
                    ErrorId::NoSuchField,
                    field_span,
                    format!(
                        "method `{field}` is declared by more than one bound of `{param}`: {}",
                        providers.join(", ")
                    ),
                    Some("Give the methods different names, or bound the parameter by only one of the traits.".into()),
                    None,
                    Some(field.to_string()),
                );
                for arg in args {
                    let _ = self.check_loose(arg);
                }
                Err(Type::Error)
            }
        }
    }

    /// The type `Self` stands for in `impl Name`: `Name` with its own
    /// parameters as arguments.
    pub(super) fn impl_self_type(&self, name: &str) -> Type {
        if let Some(ty) = builtin_impl_type(name) {
            return ty;
        }
        let args: Vec<Type> = self
            .type_params
            .get(name)
            .map(|params| params.iter().map(|p| Type::Param(p.clone())).collect())
            .unwrap_or_default();
        if self.structs.contains_key(name) {
            Type::Struct(name.to_string(), args)
        } else {
            Type::Enum(name.to_string(), args)
        }
    }

    /// What `impl Trait for Type` needs before its methods are registered.
    /// Returns false for a repeated impl, which is reported and skipped.
    pub(super) fn claim_trait_impl(&mut self, block: &ImplBlock) -> bool {
        let Some((trait_name, trait_span)) = &block.trait_name else {
            return true;
        };
        if !self.traits.contains_key(trait_name) {
            self.unknown_trait(trait_name, *trait_span);
            return true;
        }
        let key = (trait_name.clone(), block.type_name.clone());
        if !self.trait_impls.insert(key) {
            self.emit(
                ErrorId::DuplicateDef,
                *trait_span,
                format!(
                    "`{}` already implements trait `{trait_name}`",
                    block.type_name
                ),
                Some("Keep one `impl` of the trait for the type.".into()),
                None,
                None,
            );
            return false;
        }
        true
    }

    /// Missing, extra, and mismatched methods of `impl Trait for Type`
    /// (`SFR-E0054`, `SFR-E0055`, `SFR-E0056`).
    pub(super) fn check_conformance(&mut self, block: &ImplBlock, impl_ty: &Type) {
        let Some((trait_name, trait_span)) = &block.trait_name else {
            return;
        };
        let Some(wanted) = self.traits.get(trait_name).map(|t| t.methods.clone()) else {
            return;
        };
        let mut subst: Subst = HashMap::new();
        subst.insert(SELF.to_string(), impl_ty.clone());
        for (name, want) in &wanted {
            match block.methods.iter().find(|m| m.name == *name) {
                None => self.emit(
                    ErrorId::MissingTraitMethod,
                    *trait_span,
                    format!(
                        "`impl {trait_name} for {}` is missing the method `{name}`",
                        block.type_name
                    ),
                    Some(format!(
                        "Add `{}` to the impl, with a body.",
                        self.written_signature(trait_name, name, want, &subst)
                    )),
                    Some(self.written_signature(trait_name, name, want, &subst)),
                    None,
                ),
                Some(method) => self.compare_signature(block, method, want, &subst),
            }
        }
        for method in &block.methods {
            if !wanted.iter().any(|(name, _)| *name == method.name) {
                self.emit(
                    ErrorId::ExtraTraitMethod,
                    method.name_span,
                    format!(
                        "trait `{trait_name}` has no method `{}`",
                        method.name
                    ),
                    Some(format!(
                        "Move `{}` into a plain `impl {} {{ ... }}` block, or declare it in the trait.",
                        method.name, block.type_name
                    )),
                    None,
                    Some(method.name.clone()),
                );
            }
        }
    }

    /// The parameter names of `method` in trait `trait_name`, `self` first.
    pub(super) fn trait_param_names(&self, trait_name: &str, method: &str) -> Vec<String> {
        self.traits
            .get(trait_name)
            .and_then(|info| info.names.get(method))
            .cloned()
            .unwrap_or_default()
    }

    /// The method as it is written in the trait, with `Self` replaced:
    /// `area(self: &Square) -> int`.
    fn written_signature(
        &self,
        trait_name: &str,
        method: &str,
        want: &FuncSig,
        subst: &Subst,
    ) -> String {
        let names = self
            .traits
            .get(trait_name)
            .and_then(|info| info.names.get(method))
            .cloned()
            .unwrap_or_default();
        let params: Vec<String> = want
            .params
            .iter()
            .enumerate()
            .map(|(i, ty)| {
                let name = names.get(i).map_or("_", String::as_str);
                format!("{name}: {}", substitute(ty, subst))
            })
            .collect();
        format!(
            "{method}({}){}",
            params.join(", "),
            substitute(&want.ret, subst).arrow()
        )
    }

    fn compare_signature(
        &mut self,
        block: &ImplBlock,
        method: &Function,
        want: &FuncSig,
        subst: &Subst,
    ) {
        let trait_name = block
            .trait_name
            .as_ref()
            .map(|(n, _)| n.clone())
            .unwrap_or_default();
        let (params, ret) = self.method_signature(&block.type_name, method);
        let wanted_params: Vec<Type> = want.params.iter().map(|t| substitute(t, subst)).collect();
        let wanted_ret = substitute(&want.ret, subst);
        let written = self.written_signature(&trait_name, &method.name, want, subst);
        let mismatch = |cx: &mut Self, message: String, expected: String, actual: String| {
            cx.emit(
                ErrorId::TraitMismatch,
                method.name_span,
                message,
                Some(format!(
                    "Declare it as trait `{trait_name}` does: `{written}`."
                )),
                Some(expected),
                Some(actual),
            );
        };
        if !method.type_params.is_empty() {
            mismatch(
                self,
                format!(
                    "`{}` in `impl {trait_name}` cannot declare type parameters; the trait does not",
                    method.name
                ),
                "no type parameters".into(),
                "type parameters".into(),
            );
            return;
        }
        if params.len() != wanted_params.len() {
            mismatch(
                self,
                format!(
                    "`{}` takes {} parameter(s) but trait `{trait_name}` declares {}",
                    method.name,
                    params.len(),
                    wanted_params.len()
                ),
                wanted_params.len().to_string(),
                params.len().to_string(),
            );
            return;
        }
        for (i, (got, wanted)) in params.iter().zip(&wanted_params).enumerate() {
            if got != wanted && *got != Type::Error && *wanted != Type::Error {
                let name = method.params.get(i).map_or("?", |p| p.name.as_str());
                mismatch(
                    self,
                    format!(
                        "parameter `{name}` of `{}` has type `{got}`, but trait `{trait_name}` declares `{wanted}`",
                        method.name
                    ),
                    wanted.to_string(),
                    got.to_string(),
                );
                return;
            }
        }
        if ret != wanted_ret && ret != Type::Error && wanted_ret != Type::Error {
            mismatch(
                self,
                format!(
                    "`{}` returns `{ret}`, but trait `{trait_name}` declares `{wanted_ret}`",
                    method.name
                ),
                wanted_ret.to_string(),
                ret.to_string(),
            );
        }
    }
}

/// The built-in type an `impl Trait for int` (v0.29) is for.
pub(super) fn builtin_impl_type(name: &str) -> Option<Type> {
    match name {
        "int" => Some(Type::Int),
        "float" => Some(Type::Float),
        "string" => Some(Type::String),
        "bool" => Some(Type::Bool),
        // v0.46: written as a name, like a struct.
        "money" => Some(Type::Money(None)),
        // v0.73.
        "date" => Some(Type::Date),
        _ => None,
    }
}

/// The name methods of a built-in type are registered under (`int.show`).
pub(super) fn builtin_impl_name(ty: &Type) -> Option<&'static str> {
    match ty {
        Type::Int => Some("int"),
        Type::Float => Some("float"),
        Type::String => Some("string"),
        Type::Bool => Some("bool"),
        Type::Money(_) => Some("money"),
        Type::Date => Some("date"),
        _ => None,
    }
}

/// First line of the code [`expand_defaults`] writes. Like the prelude's,
/// these lines are beyond any source file, so no span collides with one.
const GENERATED_FIRST_LINE: u32 = 3_000_000_000;

/// The generic function that holds the default body of `method` in
/// `trait_name`. A dot cannot appear in a SARFAR name, and `Trait.method`
/// is taken by the trait's signature, so this name is free.
fn default_key(trait_name: &str, method: &str) -> String {
    format!("{trait_name}.{method}.default")
}

/// Default methods (v0.29), before anything is checked. Each default body
/// becomes one generic function, `[Self: Trait](params) -> ret`, so it is
/// checked once, with `Self` opaque and the trait's methods callable on it.
/// Each `impl Trait for Type` that leaves the method out gets a method that
/// forwards to it, `name(params) -> ret { return Trait.name.default(...) }`,
/// so calls on a known type and through a bound find it as usual, and
/// lowering specialises the default for each type that uses it.
pub(super) fn expand_defaults(program: &Program) -> Program {
    let mut defaults: HashMap<&str, Vec<&TraitMethod>> = HashMap::new();
    for item in &program.items {
        if let Item::Trait(decl) = item {
            let with_body: Vec<&TraitMethod> =
                decl.methods.iter().filter(|m| m.body.is_some()).collect();
            if !with_body.is_empty() {
                defaults.insert(&decl.name, with_body);
            }
        }
    }
    if defaults.is_empty() {
        return program.clone();
    }
    let mut line = GENERATED_FIRST_LINE;
    let mut items = Vec::with_capacity(program.items.len());
    for item in &program.items {
        match item {
            Item::Trait(decl) if defaults.contains_key(decl.name.as_str()) => {
                items.push(item.clone());
                for method in &defaults[decl.name.as_str()] {
                    items.push(Item::Function(default_function(&decl.name, method)));
                }
            }
            Item::Impl(block) => {
                let mut block = block.clone();
                let missing = block
                    .trait_name
                    .as_ref()
                    .and_then(|(name, _)| defaults.get(name.as_str()).map(|ms| (name.clone(), ms)));
                if let Some((trait_name, methods)) = missing {
                    for method in methods.iter() {
                        if !block.methods.iter().any(|m| m.name == method.name) {
                            block.methods.push(forwarder(&trait_name, method, line));
                            line += 1;
                        }
                    }
                }
                items.push(Item::Impl(block));
            }
            other => items.push(other.clone()),
        }
    }
    Program { items }
}

fn default_function(trait_name: &str, method: &TraitMethod) -> Function {
    Function {
        name: default_key(trait_name, &method.name),
        name_span: method.name_span,
        type_params: vec![(SELF.to_string(), method.name_span)],
        bounds: vec![Bound {
            param: SELF.to_string(),
            trait_name: trait_name.to_string(),
            span: method.name_span,
        }],
        params: method.params.clone(),
        ret: method.ret.clone(),
        contracts: Vec::new(),
        body: method.body.clone().unwrap_or(Block {
            stmts: Vec::new(),
            span: method.span,
        }),
        span: method.span,
        public: false,
        entry: None,
    }
}

/// `name(params) -> ret { return Trait.name.default(args) }` on `line`,
/// where each argument passes its parameter on as it was received.
fn forwarder(trait_name: &str, method: &TraitMethod, line: u32) -> Function {
    let mut column = 1;
    let mut next = || {
        let span = Span::new(
            crate::span::Pos::new(line, column),
            crate::span::Pos::new(line, column + 1),
        );
        column += 2;
        span
    };
    let args: Vec<Expr> = method
        .params
        .iter()
        .map(|param| {
            let name = Expr::Name {
                name: param.name.clone(),
                span: next(),
            };
            match &param.ty {
                Type::Ref(_) | Type::RefMut(_) => Expr::Borrow {
                    mutable: matches!(param.ty, Type::RefMut(_)),
                    expr: Box::new(name),
                    span: next(),
                },
                _ => name,
            }
        })
        .collect();
    let callee = Expr::Name {
        name: default_key(trait_name, &method.name),
        span: next(),
    };
    let call = Expr::Call {
        callee: Box::new(callee),
        args,
        span: next(),
    };
    let ret_span = next();
    let body_span = next();
    Function {
        name: method.name.clone(),
        name_span: method.name_span,
        type_params: Vec::new(),
        bounds: Vec::new(),
        params: method.params.clone(),
        ret: method.ret.clone(),
        contracts: Vec::new(),
        body: Block {
            // A method that returns nothing (v0.72) is forwarded by a call.
            stmts: vec![if method.ret.is_nothing() {
                Stmt::Expr {
                    expr: call,
                    span: ret_span,
                }
            } else {
                Stmt::Return {
                    value: call,
                    span: ret_span,
                }
            }],
            span: body_span,
        },
        span: body_span,
        public: false,
        entry: None,
    }
}
