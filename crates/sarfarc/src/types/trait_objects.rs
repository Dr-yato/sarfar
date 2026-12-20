//! Trait objects (v0.56): `dyn Shape`, a value of any type that implements
//! `Shape`.
//!
//! A value of a type that implements the trait is converted where a
//! `dyn Shape` is expected, and only there: [`Checker::converts`] is
//! consulted by `check_expr` when the type it found is not the one
//! expected, so `xs: [dyn Shape] := [Circle(r: 1), Square(side: 2)]`
//! converts each element as it is checked, while `[Circle]` never becomes
//! `[dyn Shape]`. A borrow converts too, `&Circle` to `&dyn Shape`, but
//! not a `&mut` one: the callee could put a `Square` there.
//!
//! The conversion changes nothing at run time. A struct or variant value
//! already carries the name of its type, as printing needs, and an `int`
//! or a `string` is one by its kind, so a `dyn` value is the concrete value
//! itself. A method call on it is checked as a call through a bound,
//! `Shape.area(&s)`, and [`super::lower`] turns it into a call the
//! interpreter resolves from the receiver's own type when it runs:
//! `Circle.area`, or `Circle.describe` for a default method, which every
//! impl that uses it has as a forwarder.
//!
//! A trait can follow `dyn` only when that dispatch is possible: every
//! method takes `self` first and mentions `Self` nowhere else, since the
//! caller of a `dyn` method cannot know which type `Self` is
//! (`SFR-E0079`). A `match` cannot look inside a `dyn` (`SFR-E0080`).

use std::collections::HashSet;

use super::generics::{substitute, Subst};
use super::lower::CallInfo;
use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

/// Why a trait cannot follow `dyn`: the method, its signature as written,
/// and what is wrong with it.
#[derive(Clone)]
pub(super) struct Unsafe {
    method: String,
    signature: String,
    reason: String,
}

/// What the type checker knows of every trait before any type is resolved,
/// so a struct field or another trait's signature may name `dyn T` for a
/// trait declared later.
#[derive(Default)]
pub(super) struct DynTraits {
    /// Declared traits in order, each with why it cannot be `dyn`, if so.
    traits: Vec<(String, Option<Unsafe>)>,
    /// The traits of modules that are not `pub` (v0.63), each with the
    /// file that declares it.
    hidden: Vec<(String, Option<usize>)>,
}

impl DynTraits {
    pub(super) fn new(program: &Program) -> DynTraits {
        let mut traits: Vec<(String, Option<Unsafe>)> = Vec::new();
        let mut hidden = Vec::new();
        for item in &program.items {
            if let Item::Trait(decl) = item {
                if traits.iter().all(|(name, _)| *name != decl.name) {
                    traits.push((decl.name.clone(), object_safety(decl)));
                    // `prefix.name` only names an item of a module.
                    if !decl.public && decl.name.contains('.') {
                        hidden.push((
                            decl.name.clone(),
                            crate::sources::file_index(decl.span.start.line),
                        ));
                    }
                }
            }
        }
        DynTraits { traits, hidden }
    }

    /// Whether `name` is a trait of a module that is not `pub`, written in
    /// a file other than its own: through an import alias, which is
    /// `SFR-E0077` already.
    fn refused(&self, name: &str, at: Span) -> bool {
        self.hidden.iter().any(|(hidden, file)| {
            hidden == name && *file != crate::sources::file_index(at.start.line)
        })
    }

    fn get(&self, name: &str) -> Option<&Option<Unsafe>> {
        self.traits
            .iter()
            .find(|(trait_name, _)| trait_name == name)
            .map(|(_, why)| why)
    }

    /// The traits that may follow `dyn`, in declaration order.
    fn usable(&self) -> impl Iterator<Item = &str> {
        self.traits
            .iter()
            .filter(|(_, why)| why.is_none())
            .map(|(name, _)| name.as_str())
    }
}

/// The first method of `decl` that a `dyn` value could not dispatch.
fn object_safety(decl: &TraitDecl) -> Option<Unsafe> {
    for method in &decl.methods {
        let signature = written(method);
        let first_is_self = method.params.first().is_some_and(|p| {
            p.name == "self"
                && matches!(p.ty.referent(), Type::Named(n, args) if n == "Self" && args.is_empty())
        });
        if !first_is_self {
            return Some(Unsafe {
                method: method.name.clone(),
                signature,
                reason: "does not take `self` first".into(),
            });
        }
        if let Some(param) = method.params.iter().skip(1).find(|p| mentions_self(&p.ty)) {
            return Some(Unsafe {
                method: method.name.clone(),
                signature,
                reason: format!("mentions `Self` in its parameter `{}`", param.name),
            });
        }
        if mentions_self(&method.ret) {
            return Some(Unsafe {
                method: method.name.clone(),
                signature,
                reason: "mentions `Self` in its result".into(),
            });
        }
    }
    None
}

fn mentions_self(ty: &Type) -> bool {
    match ty {
        Type::Named(name, args) => name == "Self" || args.iter().any(mentions_self),
        Type::Array(inner)
        | Type::Ref(inner)
        | Type::RefMut(inner)
        | Type::Set(inner)
        | Type::Secret(inner) => mentions_self(inner),
        Type::Map(key, value) => mentions_self(key) || mentions_self(value),
        Type::Fn(params, ret) => params.iter().any(mentions_self) || mentions_self(ret),
        Type::Tuple(elems) => elems.iter().any(mentions_self),
        Type::Struct(_, args) | Type::Enum(_, args) => args.iter().any(mentions_self),
        _ => false,
    }
}

/// `same(self: &Self, other: &Self) -> bool`.
fn written(method: &TraitMethod) -> String {
    let params: Vec<String> = method
        .params
        .iter()
        .map(|p| format!("{}: {}", p.name, p.ty))
        .collect();
    format!(
        "{}({}){}",
        method.name,
        params.join(", "),
        method.ret.arrow()
    )
}

impl Checker {
    /// `dyn A + B` as written: each name must be a trait that can be `dyn`
    /// (`SFR-E0039`, `SFR-E0079`). The traits are kept sorted, once each.
    pub(super) fn resolve_dyn(&mut self, traits: &[String], span: Span, report: bool) -> Type {
        // The `dyn` type itself when its text can be found (v0.63), else
        // the name or parameter it is the type of.
        let span = if report {
            self.dyn_written(self.annotation.unwrap_or(span), traits)
                .unwrap_or(span)
        } else {
            span
        };
        let mut names: Vec<String> = Vec::new();
        for name in traits {
            // Not `pub` (v0.63): the type is in error, said once by
            // `SFR-E0077`, so no conversion to it is checked either.
            if self.dyn_traits.refused(name, span) {
                return Type::Error;
            }
            let Some(why) = self.dyn_traits.get(name).cloned() else {
                if report {
                    self.not_a_trait(name, span);
                }
                return Type::Error;
            };
            if self.structs.contains_key(name) || self.enums.contains_key(name) {
                if report {
                    self.not_a_trait(name, span);
                }
                return Type::Error;
            }
            if let Some(why) = why {
                if report {
                    self.emit(
                        ErrorId::NotObjectSafe,
                        span,
                        format!(
                            "trait `{name}` cannot be used as `dyn {name}`: its method `{}` {}",
                            why.method, why.reason
                        ),
                        Some(format!(
                            "A `dyn {name}` holds a value of any type that implements `{name}`, so a call to `{}` could not say which type `Self` is. Use a type parameter with a bound instead, `[T: {name}]`, or change `{}` so that `Self` is only the type of `self`, for example by taking `&dyn {name}`.",
                            why.method, why.method
                        )),
                        None,
                        Some(why.signature.clone()),
                    );
                }
                return Type::Error;
            }
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        names.sort();
        Type::Dyn(names)
    }

    /// Where `dyn A + B` is written inside `region`, a span on one line of
    /// the main file (v0.63): the first `dyn` there that names `traits`,
    /// else the first `dyn`. `None` when there is none, or the region is
    /// in another file, whose text the checker does not hold.
    fn dyn_written(&self, region: Span, traits: &[String]) -> Option<Span> {
        let line = region.start.line;
        if !crate::sources::in_main_file(line) || region.end.line != line {
            return None;
        }
        let chars: Vec<char> = crate::lines::LineIndex::new(&self.source)
            .line(line)?
            .chars()
            .collect();
        let from = (region.start.column as usize).checked_sub(1)?;
        let to = (region.end.column as usize)
            .saturating_sub(1)
            .min(chars.len());
        let name_char = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '#');
        let mut first = None;
        let mut i = from;
        while i + 3 <= to {
            let word = chars[i..i + 3].iter().collect::<String>() == "dyn"
                && (i == 0 || !name_char(chars[i - 1]))
                && chars.get(i + 3).is_some_and(|c| c.is_whitespace());
            if !word {
                i += 1;
                continue;
            }
            // `dyn A + B`: the names, and where the last one ends.
            let mut names = Vec::new();
            let mut j = i + 3;
            let mut end = j;
            loop {
                while j < to && chars[j].is_whitespace() {
                    j += 1;
                }
                let start = j;
                while j < to && name_char(chars[j]) {
                    j += 1;
                }
                if j == start {
                    break;
                }
                names.push(chars[start..j].iter().collect::<String>());
                end = j;
                let mut k = j;
                while k < to && chars[k].is_whitespace() {
                    k += 1;
                }
                if k < to && chars[k] == '+' {
                    j = k + 1;
                } else {
                    break;
                }
            }
            let found = Span::new(
                crate::span::Pos::new(line, i as u32 + 1),
                crate::span::Pos::new(line, end as u32 + 1),
            );
            if names == traits {
                return Some(found);
            }
            first.get_or_insert(found);
            i = end.max(i + 1);
        }
        first
    }

    fn not_a_trait(&mut self, name: &str, span: Span) {
        let what = if self.structs.contains_key(name) {
            Some("a struct")
        } else if self.enums.contains_key(name) {
            Some("an enum")
        } else if self.type_scope.iter().any(|p| p == name) {
            Some("a type parameter")
        } else if super::traits::builtin_impl_type(name).is_some()
            || super::generics::is_builtin_type_name(name)
            || matches!(name, "decimal")
        {
            Some("a built-in type")
        } else {
            None
        };
        let usable: Vec<&str> = self.dyn_traits.usable().collect();
        let known = if usable.is_empty() {
            "Declare one with `trait Name { method(self: &Self) -> type }`.".to_string()
        } else {
            format!(
                "The traits here that can be `dyn` are: {}.",
                usable.join(", ")
            )
        };
        let (message, fix) = match what {
            Some(what) => (
                format!("`{name}` is {what}, not a trait, so it cannot follow `dyn`"),
                format!(
                    "Write the type `{name}` without `dyn`, or name a trait after `dyn`. {known}"
                ),
            ),
            None => (
                format!("unknown trait `{name}` after `dyn`"),
                format!("`dyn` takes a trait. {known}"),
            ),
        };
        // As for `impl Nope for T` and `[T: Nope]`: a name used as a trait
        // that is not one.
        self.emit(
            ErrorId::UnknownTrait,
            span,
            message,
            Some(fix),
            Some("trait".into()),
            Some(name.to_string()),
        );
    }

    /// The fix for a trait written where a type is expected, `x: &Shape`.
    pub(super) fn trait_as_type(&self, name: &str) -> Option<String> {
        self.dyn_traits.get(name)?;
        Some(format!(
            "`{name}` is a trait. For a value of any type that implements it, write `dyn {name}` (`&dyn {name}` to borrow one); for one type chosen by each caller, use a type parameter with a bound, `[T: {name}]`."
        ))
    }

    /// Whether a value of type `actual` converts to `wanted` where `wanted`
    /// is expected: to a `dyn` whose every trait it implements, or as a
    /// shared borrow to a borrowed `dyn`.
    pub(super) fn converts(&self, actual: &Type, wanted: &Type) -> bool {
        match (actual, wanted) {
            (Type::Ref(a), Type::Ref(w)) => matches!(**w, Type::Dyn(_)) && self.converts(a, w),
            (_, Type::Dyn(traits)) => {
                !actual.is_ref()
                    && *actual != Type::Error
                    && traits.iter().all(|t| self.satisfies(actual, t))
            }
            _ => false,
        }
    }

    /// A value that is not what a `dyn` (or a borrow of one) expects. Says
    /// what is missing: an impl, a `&`, or that a `&mut` does not convert.
    /// False when `expected` has nothing to do with `dyn`.
    pub(super) fn dyn_mismatch(&mut self, span: Span, expected: &Type, actual: &Type) -> bool {
        let Type::Dyn(traits) = expected.referent() else {
            return false;
        };
        let fix = match (expected, actual) {
            (Type::RefMut(want), Type::RefMut(got)) if self.converts(got, want) => format!(
                "A `&mut {got}` does not convert to `&mut {want}`: the function could put a value of another type behind it. Keep the value as a `{want}`, `x: {want} := ...`, and lend that with `&mut x`, or take `&mut {got}`."
            ),
            _ => {
                let got = actual.referent();
                let can_impl = matches!(got, Type::Struct(..) | Type::Enum(..))
                    || super::traits::builtin_impl_name(got).is_some();
                match traits.iter().find(|t| !self.satisfies(got, t)) {
                    Some(t) if can_impl => {
                        let name = match got {
                            Type::Struct(n, _) | Type::Enum(n, _) => n.clone(),
                            other => other.to_string(),
                        };
                        format!(
                            "`{got}` does not implement trait `{t}`. Write `impl {t} for {name} {{ ... }}`, or pass a value of a type that implements it."
                        )
                    }
                    Some(t) => format!(
                        "A `{got}` cannot be a `dyn {t}`: only structs, enums, `int`, `float`, `string`, `bool`, and `money` can implement a trait, and a value converts to a `dyn` only where it is written, never inside an array or another value."
                    ),
                    None => return false,
                }
            }
        };
        self.emit(
            ErrorId::TypeMismatch,
            span,
            format!("type mismatch: expected `{expected}`, found `{actual}`"),
            Some(fix),
            Some(expected.to_string()),
            Some(actual.to_string()),
        );
        true
    }

    /// An object-safe trait that both types implement, in declaration
    /// order, for the fix of an array whose elements differ.
    pub(super) fn common_trait(&self, a: &Type, b: &Type) -> Option<String> {
        if a.is_ref() || b.is_ref() {
            return None;
        }
        self.dyn_traits
            .usable()
            .find(|t| self.satisfies(a, t) && self.satisfies(b, t))
            .map(str::to_string)
    }

    /// The fix for an array literal whose element is not of the first
    /// element's type, when a trait both implement could hold them.
    pub(super) fn mixed_array_fix(
        &self,
        first: &Type,
        actual: &Type,
        binding: Option<&str>,
    ) -> Option<String> {
        if matches!(first, Type::Dyn(_)) || matches!(actual, Type::Dyn(_)) {
            return None;
        }
        let shared = self.common_trait(first, actual)?;
        let example = match binding {
            Some(name) => format!("`{name}: [dyn {shared}] := [...]`"),
            None => format!("bind it first, `shapes: [dyn {shared}] := [...]`"),
        };
        Some(format!(
            "The elements have different types, `{first}` and `{actual}`, which both implement trait `{shared}`. To keep both, give the array the type `[dyn {shared}]`: {example}."
        ))
    }

    /// `recv.name(args)` where `recv` is a `dyn` (or a borrow of one): the
    /// method must come from exactly one of its traits (`SFR-E0040`). It is
    /// checked as the call `Trait.name(receiver, args)`, as through a bound,
    /// and dispatched on the receiver's type when the program runs.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn dyn_method(
        &mut self,
        recv: &Expr,
        recv_ty: Type,
        traits: &[String],
        field: &str,
        field_span: Span,
        args: &[Expr],
        span: Span,
    ) -> Result<Expr, Type> {
        let providers: Vec<&String> = traits
            .iter()
            .filter(|t| {
                self.traits
                    .get(*t)
                    .is_some_and(|info| info.methods.iter().any(|(m, _)| m == field))
            })
            .collect();
        let shown = recv_ty.referent().to_string();
        match providers.as_slice() {
            [trait_name] => {
                let trait_name = (*trait_name).clone();
                self.call_info.insert(
                    span,
                    CallInfo::Dynamic {
                        method: field.to_string(),
                    },
                );
                let key = method_key(&trait_name, field);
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
            [] => {
                let methods = self.dyn_methods(traits);
                let fix = if methods.is_empty() {
                    format!("`{shown}` has no methods to call.")
                } else {
                    format!(
                        "A `{shown}` has only the methods of its traits: {}. To call `{field}`, declare it in a trait, or keep the value as its own type.",
                        methods.join(", ")
                    )
                };
                self.emit(
                    ErrorId::NoSuchField,
                    field_span,
                    format!("`{shown}` has no method `{field}`"),
                    Some(fix),
                    None,
                    Some(field.to_string()),
                );
                for arg in args {
                    let _ = self.check_loose(arg);
                }
                Err(Type::Error)
            }
            many => {
                let names: Vec<&str> = many.iter().map(|t| t.as_str()).collect();
                self.emit(
                    ErrorId::NoSuchField,
                    field_span,
                    format!(
                        "method `{field}` of `{shown}` is declared by more than one of its traits: {}",
                        names.join(", ")
                    ),
                    Some("Give the methods different names, or name only one of the traits after `dyn`.".into()),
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

    /// The method names of `traits`, in declaration order, each once.
    pub(super) fn dyn_methods(&self, traits: &[String]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for t in traits {
            if let Some(info) = self.traits.get(t) {
                for (m, _) in &info.methods {
                    if !out.contains(m) {
                        out.push(m.clone());
                    }
                }
            }
        }
        out
    }

    /// The methods of `traits` with `Self` as `self_ty`, for `p.name`
    /// without a call: the trait that declares `name` and its signature.
    pub(super) fn trait_method_of(
        &self,
        traits: &[String],
        field: &str,
        self_ty: &Type,
    ) -> Option<(String, Type, Vec<String>)> {
        traits.iter().find_map(|t| {
            let info = self.traits.get(t)?;
            let (_, sig) = info.methods.iter().find(|(m, _)| m == field)?;
            let mut subst = Subst::new();
            subst.insert("Self".to_string(), self_ty.clone());
            let own = substitute(
                &Type::Fn(sig.params.clone(), Box::new(sig.ret.clone())),
                &subst,
            );
            Some((t.clone(), own, self.trait_param_names(t, field)))
        })
    }

    /// The trait that `recv` names in `recv.field`, when no local has its
    /// name (v0.56).
    pub(super) fn trait_path(&self, recv: &Expr) -> Option<String> {
        match recv {
            Expr::Name { name, .. }
                if self.dyn_traits.get(name).is_some() && self.lookup(name).is_none() =>
            {
                Some(name.clone())
            }
            _ => None,
        }
    }

    /// `Trait.name` without a call (`SFR-E0073`, v0.56). A trait's method
    /// has no code of its own to name: each type that implements the trait
    /// has its own. The fix names one through a type, and, when the trait
    /// can follow `dyn` and the method borrows or takes `self`, writes the
    /// closure that calls it on any `dyn` value: with its parameters typed
    /// when no function type is expected there, and without types, taken
    /// from that function type, when one is (`map` passes copies, a
    /// declared `fn(&dyn Shape)` borrows).
    pub(super) fn trait_method_value(
        &mut self,
        trait_name: &str,
        field: &str,
        span: Span,
        expected: Option<&Type>,
    ) {
        let typed = !matches!(expected.map(Type::referent), Some(Type::Fn(..)));
        let mut types: Vec<&str> = self
            .trait_impls
            .iter()
            .filter(|(t, _)| t == trait_name)
            .map(|(_, ty)| ty.as_str())
            .collect();
        types.sort_unstable();
        let object = Type::Dyn(vec![trait_name.to_string()]);
        let Some((_, own, names)) = self.trait_method_of(&[trait_name.to_string()], field, &object)
        else {
            self.no_trait_method(trait_name, field, span);
            return;
        };
        let through = match types.first() {
            Some(ty) => {
                format!("Name it through a type that implements `{trait_name}`, as `{ty}.{field}`")
            }
            None => {
                format!("Name it through a type that implements `{trait_name}`, as `Type.{field}`")
            }
        };
        let usable = matches!(self.dyn_traits.get(trait_name), Some(None));
        let closure = match &own {
            Type::Fn(params, _) if usable && !matches!(params.first(), Some(Type::RefMut(_))) => {
                let short = trait_name.rsplit('.').next().unwrap_or(trait_name);
                let mut value: String = short.to_lowercase();
                if names.iter().skip(1).any(|n| *n == value) {
                    value = "value".to_string();
                }
                let param = |name: &str, ty: &Type| {
                    if typed {
                        format!("{name}: {ty}")
                    } else {
                        name.to_string()
                    }
                };
                let mut shown = vec![param(&value, &params[0])];
                let mut args = Vec::new();
                for (i, ty) in params.iter().enumerate().skip(1) {
                    let name = names.get(i).cloned().unwrap_or_else(|| format!("a{i}"));
                    shown.push(param(&name, ty));
                    args.push(name);
                }
                Some(format!(
                    "fn({}) {{ {value}.{field}({}) }}",
                    shown.join(", "),
                    args.join(", ")
                ))
            }
            _ => None,
        };
        let fix = match closure {
            Some(closure) => format!(
                "{through}, or, for a value of any type that implements it, wrap the call in a closure: `{closure}`."
            ),
            None => format!("{through}."),
        };
        self.emit(
            ErrorId::BoundMethodValue,
            span,
            format!("`{trait_name}.{field}` names the method `{field}` of trait `{trait_name}`, which has no code of its own to name"),
            Some(fix),
            None,
            Some(own.to_string()),
        );
    }

    /// `Trait.name(...)` (`SFR-E0040`, v0.56): a trait's method is called on
    /// a value, which on a `dyn` runs the method of the value's own type.
    pub(super) fn trait_method_call(
        &mut self,
        trait_name: &str,
        field: &str,
        span: Span,
        args: &[Expr],
    ) {
        let declared = self
            .traits
            .get(trait_name)
            .is_some_and(|info| info.methods.iter().any(|(m, _)| m == field));
        if declared {
            let mut types: Vec<&str> = self
                .trait_impls
                .iter()
                .filter(|(t, _)| t == trait_name)
                .map(|(_, ty)| ty.as_str())
                .collect();
            types.sort_unstable();
            let ty = types.first().copied().unwrap_or("Type");
            self.emit(
                ErrorId::NoSuchField,
                span,
                format!("`{trait_name}.{field}(...)` calls the method `{field}` through trait `{trait_name}`, which has no code of its own"),
                Some(format!(
                    "Call the method on the value, `value.{field}(...)`: on a `dyn {trait_name}` it runs the method of the value's own type. Or name a type that implements the trait: `{ty}.{field}(...)`."
                )),
                None,
                Some(field.to_string()),
            );
        } else {
            self.no_trait_method(trait_name, field, span);
        }
        // Checked as arguments of a call, where a borrow may be written.
        for arg in args {
            self.allow_borrow = true;
            let _ = self.check_loose(arg);
        }
        self.allow_borrow = false;
    }

    /// `SFR-E0040` for `Trait.name` where the trait declares no `name`.
    fn no_trait_method(&mut self, trait_name: &str, field: &str, span: Span) {
        let methods = self.dyn_methods(&[trait_name.to_string()]);
        let fix = if methods.is_empty() {
            format!("Trait `{trait_name}` declares no methods.")
        } else {
            format!(
                "Trait `{trait_name}` declares {}. Check the spelling.",
                listed(&methods.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>())
            )
        };
        self.emit(
            ErrorId::NoSuchField,
            span,
            format!("trait `{trait_name}` has no method `{field}`"),
            Some(fix),
            None,
            Some(field.to_string()),
        );
    }

    /// `match` on a `dyn` value, or a pattern that looks inside one
    /// (`SFR-E0080`): its type is only known when the program runs.
    pub(super) fn match_on_dyn(&mut self, span: Span, ty: &Type) {
        let traits = traits_of(ty);
        let first = traits.first().cloned().unwrap_or_else(|| "Trait".into());
        // The types that implement every trait, for the enum in the fix.
        let mut types: Vec<&str> = self
            .trait_impls
            .iter()
            .filter(|(t, _)| *t == first)
            .map(|(_, ty)| ty.as_str())
            .filter(|ty| {
                traits
                    .iter()
                    .all(|t| self.trait_impls.contains(&(t.clone(), ty.to_string())))
            })
            .collect();
        types.sort_unstable();
        let variants: Vec<String> = match types.as_slice() {
            [] => vec!["A(value: A)".into(), "B(value: B)".into()],
            some => some
                .iter()
                .map(|ty| format!("{}(value: {ty})", variant_name(ty)))
                .collect(),
        };
        self.emit(
            ErrorId::MatchOnDyn,
            span,
            format!(
                "a `match` cannot look inside `{}`: which type the value has is only known when the program runs",
                ty.referent()
            ),
            Some(format!(
                "Call a method of trait `{first}` instead, adding one to the trait if it needs to know the type. If the types are a fixed set, use an enum with a variant for each, `enum Any{first} {{ {} }}`, and match on that.",
                variants.join(", ")
            )),
            Some("enum, int, string, bool, or tuple".into()),
            Some(ty.referent().to_string()),
        );
    }

    /// Whether a value of `ty` holds a `dyn` anywhere: itself, or inside
    /// an array, tuple, map, type argument, or a field of a struct or
    /// variant. Such values cannot be compared.
    pub(super) fn holds_dyn(&self, ty: &Type) -> Option<Type> {
        let mut seen: HashSet<String> = HashSet::new();
        self.find_dyn(ty, &mut seen)
    }

    fn find_dyn(&self, ty: &Type, seen: &mut HashSet<String>) -> Option<Type> {
        match ty {
            Type::Dyn(_) => Some(ty.clone()),
            Type::Array(inner)
            | Type::Ref(inner)
            | Type::RefMut(inner)
            | Type::Set(inner)
            | Type::Secret(inner) => self.find_dyn(inner, seen),
            Type::Map(key, value) => self
                .find_dyn(key, seen)
                .or_else(|| self.find_dyn(value, seen)),
            Type::Tuple(elems) => elems.iter().find_map(|e| self.find_dyn(e, seen)),
            Type::Struct(name, args) | Type::Enum(name, args) => {
                if let Some(found) = args.iter().find_map(|a| self.find_dyn(a, seen)) {
                    return Some(found);
                }
                if !seen.insert(name.clone()) {
                    return None;
                }
                let fields: Vec<Type> = match self.structs.get(name) {
                    Some(fields) => fields.iter().map(|(_, t)| t.clone()).collect(),
                    None => self
                        .enums
                        .get(name)
                        .map(|variants| {
                            variants
                                .iter()
                                .flat_map(|(_, fields)| fields.iter().map(|(_, t)| t.clone()))
                                .collect()
                        })
                        .unwrap_or_default(),
                };
                fields.iter().find_map(|f| self.find_dyn(f, seen))
            }
            _ => None,
        }
    }

    /// `==`, `!=`, `assert_eq`, and `contains` cannot compare values that
    /// hold a `dyn` (v0.56): two of them may be of different types, and no
    /// trait says how to compare them.
    pub(super) fn reject_dyn_compare(&mut self, span: Span, ty: &Type, what: &str) -> bool {
        let Some(found) = self.holds_dyn(ty) else {
            return false;
        };
        let inside = if found == *ty.referent() {
            String::new()
        } else {
            format!(", which holds `{found}`")
        };
        self.emit(
            ErrorId::TypeMismatch,
            span,
            format!("`{}`{inside} cannot be compared with {what}", ty.referent()),
            Some(format!(
                "A `{found}` may hold values of different types, and no trait says how to compare them. Compare what its methods return instead, such as `a.area() == b.area()`."
            )),
            Some("a value that can be compared".into()),
            Some(ty.referent().to_string()),
        );
        true
    }
}

/// The traits of a `dyn` type, through a borrow.
fn traits_of(ty: &Type) -> Vec<String> {
    match ty.referent() {
        Type::Dyn(traits) => traits.clone(),
        _ => Vec::new(),
    }
}

/// The run-time callee of a method called on a `dyn` value: the interpreter
/// finds `Type.method` from the receiver's own type.
/// A variant name for a type in an enum: `Circle`, or `Int` for `int`, or
/// `Circle` for `shapes.Circle`.
fn variant_name(ty: &str) -> String {
    let last = ty.rsplit('.').next().unwrap_or(ty);
    let mut chars = last.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `a`, `a and b`, or `a, b, and c`.
fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}

pub(super) fn dyn_callee(method: &str) -> String {
    format!("{DYN_CALL}{method}")
}
