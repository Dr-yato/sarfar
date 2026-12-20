//! Lowering traits to plain calls (v0.23).
//!
//! The type checker checks a bounded generic function once, with its type
//! parameters opaque, and records two kinds of call:
//!
//! - `Dispatch`: a method called through a bound, `x.show()` with `x: &T` and
//!   `T: Printable`. It was checked as the plain call `Printable.show(&x)`.
//! - `Generic`: a call to a function that has bounds, with the type argument
//!   inferred for each bounded parameter.
//!
//! Before the program runs, this pass specialises every bounded function for
//! each distinct list of type arguments it is called with, starting from the
//! functions that have no bounds (`main` and everything else). In a
//! specialised copy, a `Dispatch` call names the implementing type's function,
//! `Square.show`, and a `Generic` call names the specialised copy of its
//! callee. The result has no traits and no bounds. Only a method called on a
//! `dyn` value (v0.56), directly or through a bound a `dyn` meets, needs a
//! lookup at run time: it names `<dyn>.show`, and the interpreter finds the
//! function from the receiver's type. Everything else is dispatched
//! statically.
//!
//! The move checker does not read the result. It checks the generic functions
//! once, as written, so an error in one is reported once.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use super::contracts::Inherited;
use super::desugar::Rewriter;
use super::generics::substitute;
use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

/// How many specialised copies one program may need. A function that calls
/// itself with ever larger types would otherwise never finish.
pub(super) const MAX_INSTANCES: usize = 256;

/// Largest type argument, counted in type nodes, a copy may be made for.
pub(super) const MAX_TYPE_SIZE: usize = 64;

/// Number of nodes in a type.
fn type_size(ty: &Type) -> usize {
    1 + match ty {
        Type::Array(inner) | Type::Ref(inner) | Type::RefMut(inner) => type_size(inner),
        Type::Struct(_, args) | Type::Enum(_, args) | Type::Named(_, args) => {
            args.iter().map(type_size).sum()
        }
        Type::Map(key, value) => type_size(key) + type_size(value),
        Type::Set(elem) | Type::Secret(elem) => type_size(elem),
        Type::Fn(params, ret) => params.iter().map(type_size).sum::<usize>() + type_size(ret),
        Type::Tuple(elems) => elems.iter().map(type_size).sum(),
        _ => 0,
    }
}

/// What the checker learned about one call.
pub(super) enum CallInfo {
    /// A method called through a bound: the type parameter of the receiver
    /// and the method's name.
    Dispatch { param: String, method: String },
    /// A call to a function with bounds: the type argument of each bounded
    /// parameter, as seen by the caller (it may mention the caller's own
    /// parameters).
    Generic { params: Vec<(String, Type)> },
    /// A method called on a `dyn` value (v0.56), checked as the plain call
    /// `Trait.method(...)`. It names `<dyn>.method`, which the interpreter
    /// resolves from the receiver's type when the call runs.
    Dynamic { method: String },
}

/// A specialised copy still to be written.
struct Pending {
    name: String,
    callee: String,
    sigma: HashMap<String, Type>,
}

#[derive(Default)]
struct Work {
    queue: Vec<Pending>,
    seen: HashSet<String>,
    overflow: Option<(Span, String)>,
}

impl Checker {
    /// The program to run: `program` with traits resolved (see the module
    /// docs). A program with errors is never run, so it is returned as is.
    pub(super) fn lower(&mut self, program: &Program) -> Program {
        if !self.diagnostics.is_empty() || self.traits.is_empty() {
            return program.clone();
        }
        // An `impl` method that inherits clauses (v0.74) is one that the
        // check found: `claim_trait_impl` refused a second `impl`.
        let trait_fns: HashSet<String> = self
            .traits
            .iter()
            .flat_map(|(name, info)| info.methods.iter().map(|(m, _)| method_key(name, m)))
            .collect();
        match specialise(program, &self.call_info, &trait_fns, &self.inherited) {
            Ok(lowered) => lowered,
            Err((span, callee)) => {
                self.emit(
                    ErrorId::TooManyInstances,
                    span,
                    format!(
                        "specialising `{callee}` for the types it is called with needs more than {MAX_INSTANCES} copies, or a type argument larger than {MAX_TYPE_SIZE} parts"
                    ),
                    Some("Either the program uses very many (function, type) pairs, or a bounded function calls itself with a larger type each time and never finishes specialising. Pass the same type on, or stop the recursion.".into()),
                    None,
                    None,
                );
                program.clone()
            }
        }
    }
}

/// Everything a rename needs besides the substitution of the copy it is in.
struct Lowering<'a> {
    calls: &'a HashMap<Span, CallInfo>,
    functions: HashMap<&'a str, &'a Function>,
    work: RefCell<Work>,
}

impl Lowering<'_> {
    /// The new callee of the call at `span`, under `sigma`, which maps the
    /// bounded type parameters of the function being copied to their types.
    fn rename(&self, sigma: &HashMap<String, Type>, span: Span, callee: &str) -> Option<String> {
        match self.calls.get(&span)? {
            CallInfo::Dynamic { method } => Some(super::trait_objects::dyn_callee(method)),
            CallInfo::Dispatch { param, method } => match sigma.get(param)? {
                Type::Struct(name, _) | Type::Enum(name, _) => Some(method_key(name, method)),
                // A bound met by a `dyn` (v0.56) dispatches when it runs.
                Type::Dyn(_) => Some(super::trait_objects::dyn_callee(method)),
                // `int.show` for an impl on a built-in type (v0.29).
                other => {
                    super::traits::builtin_impl_name(other).map(|name| method_key(name, method))
                }
            },
            CallInfo::Generic { params } => {
                self.functions.get(callee)?;
                let concrete: Vec<(String, Type)> = params
                    .iter()
                    .map(|(name, ty)| (name.clone(), substitute(ty, sigma)))
                    .collect();
                // A type that keeps growing (`Two[T, T]` of `Two[T, T]` ...)
                // would exhaust memory long before the copy cap is reached.
                if concrete.iter().any(|(_, ty)| type_size(ty) > MAX_TYPE_SIZE) {
                    self.work
                        .borrow_mut()
                        .overflow
                        .get_or_insert((span, callee.to_string()));
                    return None;
                }
                let shown: Vec<String> = concrete.iter().map(|(_, ty)| ty.to_string()).collect();
                let name = format!("{callee}<{}>", shown.join(", "));
                let mut work = self.work.borrow_mut();
                if work.seen.insert(name.clone()) {
                    if work.seen.len() > MAX_INSTANCES {
                        work.overflow.get_or_insert((span, callee.to_string()));
                    } else {
                        work.queue.push(Pending {
                            name: name.clone(),
                            callee: callee.to_string(),
                            sigma: concrete.into_iter().collect(),
                        });
                    }
                }
                Some(name)
            }
        }
    }

    fn copy(&self, func: &Function, sigma: &HashMap<String, Type>) -> Function {
        let none = HashMap::new();
        let rename = |span: Span, callee: &str| self.rename(sigma, span, callee);
        Rewriter::renaming(&none, &rename).function(func)
    }

    /// The clauses that `key`, an `impl` method, inherits from the trait
    /// method it implements (v0.74): the trait's, with each call through
    /// `Self` naming the implementing type's function.
    fn inherited(&self, key: &str, from: &Inherited) -> Vec<Contract> {
        let method = key.rsplit('.').next().unwrap_or(key);
        let Some(declared) = self
            .functions
            .get(method_key(&from.trait_name, method).as_str())
        else {
            return Vec::new();
        };
        let mut sigma = HashMap::new();
        sigma.insert("Self".to_string(), from.self_ty.clone());
        let none = HashMap::new();
        let rename = |span: Span, callee: &str| self.rename(&sigma, span, callee);
        let mut contracts = Rewriter::renaming(&none, &rename).contracts(&declared.contracts);
        for clause in &mut contracts {
            clause.inherited = Some(from.trait_name.clone());
        }
        contracts
    }

    fn main_body(&self, main: &Main) -> Main {
        let none = HashMap::new();
        let sigma = HashMap::new();
        let rename = |span: Span, callee: &str| self.rename(&sigma, span, callee);
        Main {
            span: main.span,
            body: Rewriter::renaming(&none, &rename).block(&main.body),
        }
    }
}

fn specialise(
    program: &Program,
    calls: &HashMap<Span, CallInfo>,
    trait_fns: &HashSet<String>,
    inherited: &HashMap<String, Inherited>,
) -> Result<Program, (Span, String)> {
    let functions = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Function(func) => Some((func.name.as_str(), func)),
            _ => None,
        })
        .collect();
    let cx = Lowering {
        calls,
        functions,
        work: RefCell::new(Work::default()),
    };
    let roots = HashMap::new();
    let mut items = Vec::with_capacity(program.items.len());
    for item in &program.items {
        match item {
            Item::Function(func) if func.bounds.is_empty() && !trait_fns.contains(&func.name) => {
                let mut copy = cx.copy(func, &roots);
                // The clauses of the trait method it implements (v0.74),
                // before its own, with `Self` as this `impl`'s type.
                if let Some(from) = inherited.get(&func.name) {
                    let mut contracts = cx.inherited(&func.name, from);
                    contracts.append(&mut copy.contracts);
                    copy.contracts = contracts;
                }
                items.push(Item::Function(copy));
            }
            Item::Function(_) => {}
            Item::Main(main) => items.push(Item::Main(cx.main_body(main))),
            // An invariant (v0.74) may call a bounded function.
            Item::Struct(decl) if !decl.invariants.is_empty() => {
                let none = HashMap::new();
                let rename = |span: Span, callee: &str| cx.rename(&roots, span, callee);
                items.push(Item::Struct(
                    Rewriter::renaming(&none, &rename).struct_decl(decl),
                ));
            }
            Item::Test(test) => {
                let main = cx.main_body(&Main {
                    span: test.span,
                    body: test.body.clone(),
                });
                items.push(Item::Test(TestDecl {
                    body: main.body,
                    ..test.clone()
                }));
            }
            other => items.push(other.clone()),
        }
    }
    loop {
        let next = cx.work.borrow_mut().queue.pop();
        let Some(pending) = next else {
            break;
        };
        let Some(func) = cx.functions.get(pending.callee.as_str()) else {
            continue;
        };
        let mut copy = cx.copy(func, &pending.sigma);
        copy.name = pending.name;
        copy.type_params.clear();
        copy.bounds.clear();
        items.push(Item::Function(copy));
    }
    match cx.work.into_inner().overflow {
        Some(over) => Err(over),
        None => Ok(Program { items }),
    }
}
