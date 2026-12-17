//! The currency in the type (v0.75): where `money[X]`, `money[Y]`, and
//! plain `money` may stand for one another.
//!
//! Two types that differ in a currency are different types everywhere in
//! the checker: `==` on [`Type`] never lets one stand for the other, so
//! code that knows nothing of currencies refuses the pair. This module is
//! the one place that lets a value of one go where the other is wanted,
//! and it does so only for a value that moves, is copied, or is lent for
//! reading into a place ([`Checker::check_expr`] with an expected type):
//!
//! - `money[X]` goes where `money` is wanted, freely: the place promises
//!   less than the value keeps.
//! - `money` goes where `money[X]` is wanted with a check while the
//!   program runs, at that point ([`CurrencyCheck`], `SFR-E0108`).
//! - `money[X]` where `money[Y]` is wanted is `SFR-E0107`.
//!
//! The same holds part by part inside arrays, map values, tuples, and the
//! fields of structs and enums, read from their declarations. Two kinds of
//! type keep the currency exactly, since a value does not simply flow
//! through them: a `&mut` loan, through which the callee writes back, and
//! a function type, whose parameters flow the other way. A function value
//! goes where every argument it will be given and every result it will
//! give goes freely, and nowhere else.

use super::generics::substitute;
use super::Checker;
use crate::ast::*;
use crate::currency::{conversions, CurrencyCheck, Shape};
use crate::diagnostics::ErrorId;
use crate::pretty::expr_text;
use crate::span::Span;

/// How a value of one type goes to a place of another type that differs
/// from it at most in currencies.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Flow {
    /// The two types are one type.
    Same,
    /// Every part that differs has its currency in the value's type and
    /// none in the place's: nothing to check.
    Free,
    /// Some part is plain `money` in the value's type and `money[X]` in
    /// the place's: checked while the program runs, as the shapes say.
    Checked(Vec<Shape>, usize),
    /// Some part is `money[X]` in the value's type and `money[Y]` in the
    /// place's.
    Clash(&'static str, &'static str),
    /// The types differ in a currency inside a `&mut` loan or a function
    /// type, which keep it exactly.
    Exact(Exact),
    /// The types differ in more than currencies.
    Unrelated,
}

/// Why two types that differ in a currency cannot stand for one another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Exact {
    MutLoan,
    FnType,
}

/// Where a value goes, for the words of `SFR-E0107` and `SFR-E0108`.
#[derive(Debug, Clone)]
pub(super) struct Place {
    /// "parameter `fee` of `payout`".
    pub(super) what: String,
    /// How the program declares the place, when it does: the fix says
    /// what to write there for any currency.
    pub(super) declared: Declared,
}

#[derive(Debug, Clone)]
pub(super) enum Declared {
    /// `name: type`, a parameter, a field, or a local with a written type.
    Named(String),
    /// The result of a function.
    Result,
    /// Nothing the fix can name.
    Other,
}

impl Place {
    pub(super) fn new(what: impl Into<String>, declared: Declared) -> Place {
        Place {
            what: what.into(),
            declared,
        }
    }

    pub(super) fn other(what: impl Into<String>) -> Place {
        Place::new(what, Declared::Other)
    }

    /// What to write so that the place, of type `ty`, takes any currency.
    fn plain(&self, ty: &Type) -> Option<String> {
        let plain = ty.without_currency();
        match &self.declared {
            Declared::Named(name) => Some(format!("`{name}: {plain}`")),
            Declared::Result => Some(format!("`-> {plain}`")),
            Declared::Other => None,
        }
    }
}

/// The parts of a type that are being compared, to end on a type that
/// holds itself.
struct Walk<'a> {
    cx: &'a Checker,
    shapes: Vec<Shape>,
    /// The pairs of struct or enum types met, in the order they were met.
    seen: Vec<Seen>,
    /// How many function types the walk is inside. What a function takes
    /// and gives is never looked at by a run-time check, so nothing
    /// inside one may rest on a guess (see [`Walk::met`]).
    inside_fn: u32,
    /// The earliest pair still being compared that a guess was made
    /// about since the pair now being compared was begun, as its place in
    /// `seen`; `usize::MAX` for none.
    guessed: usize,
}

/// A pair of struct or enum types the walk has met.
struct Seen {
    pair: (Type, Type),
    /// The shape of the pair, which a part that meets it again names.
    shape: usize,
    /// `inside_fn` when the pair was begun.
    begun_inside: u32,
    state: State,
}

/// What is known of a pair that was met.
#[derive(Clone, Copy)]
enum State {
    /// It is being compared: the walk is inside it.
    Open,
    /// It was compared, and this is how it differs.
    Done(Kind),
    /// It was compared while a pair around it, at this place in `seen`,
    /// was still open and guessed to add nothing. How it differs is this
    /// and what that pair comes to.
    Leaning(Kind, usize),
}

/// How a part of the two types differs, worst last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Same,
    Free,
    Checked,
    Exact(Exact),
    Clash(&'static str, &'static str),
    Unrelated,
}

/// What a part of the two types came to.
#[derive(Debug, Clone, Copy)]
struct Part {
    kind: Kind,
    /// The shape of the part, when a check may have to go through it:
    /// the part is `Checked`, or it leads back into a type that holds
    /// itself, whose own check is not known until that type is done.
    shape: Option<usize>,
}

impl Part {
    fn of(kind: Kind) -> Part {
        Part { kind, shape: None }
    }
}

impl Walk<'_> {
    fn push(&mut self, shape: Shape) -> usize {
        self.shapes.push(shape);
        self.shapes.len() - 1
    }

    /// A pair of struct or enum types that was met before, at `index`.
    ///
    /// A pair that is still being compared, a type that holds itself, is
    /// guessed to add nothing of its own: the pair's own walk finds what
    /// it comes to, and for data that is enough, since the run-time check
    /// follows the shape into every part. The guess is only ever made
    /// about a pair begun under the same function types as the part that
    /// meets it. Through a function type nothing is checked while the
    /// program runs, so there the pair must be known: a function that
    /// returns the very type being compared (`struct G[T] { v: T, f:
    /// fn(int) -> G[T] }`) is not free, whatever the rest of the type
    /// comes to, and that is what this returns for it.
    fn met(&mut self, index: usize) -> Part {
        let shape = Some(self.seen[index].shape);
        // What the pair comes to as far as it is known, and the open pair
        // that is still to be added to it.
        let (mut kind, mut at) = (Kind::Same, index);
        let open = loop {
            match self.seen[at].state {
                State::Open => break Some(at),
                State::Done(known) => {
                    kind = kind.max(known);
                    break None;
                }
                State::Leaning(known, on) => {
                    kind = kind.max(known);
                    at = on;
                }
            }
        };
        match open {
            None => Part { kind, shape },
            Some(open) if self.seen[open].begun_inside < self.inside_fn => {
                Part::of(Kind::Exact(Exact::FnType))
            }
            Some(open) => {
                self.guessed = self.guessed.min(open);
                Part { kind, shape }
            }
        }
    }

    /// Begin comparing a pair of struct or enum types: its place in
    /// `seen`, and what `guessed` was.
    fn begin(&mut self, pair: (Type, Type), shape: usize) -> (usize, usize) {
        self.seen.push(Seen {
            pair,
            shape,
            begun_inside: self.inside_fn,
            state: State::Open,
        });
        let outer = std::mem::replace(&mut self.guessed, usize::MAX);
        (self.seen.len() - 1, outer)
    }

    /// The pair begun at `index` has been compared and differs as `kind`
    /// says, as far as its own parts go.
    fn end(&mut self, (index, outer): (usize, usize), kind: Kind) {
        // A guess about the pair itself is settled now: its parts are
        // all there is to it. One about a pair around it is not.
        let leans_on = self.guessed;
        self.seen[index].state = if leans_on < index {
            State::Leaning(kind, leans_on)
        } else {
            State::Done(kind)
        };
        self.guessed = if leans_on < index {
            outer.min(leans_on)
        } else {
            outer
        };
    }

    /// The fields of a tuple, a struct, or a variant: their worst kind,
    /// the shape of each, and whether any of them has a shape.
    fn fields(&mut self, fields: &[(String, Type, Type)]) -> (Kind, Vec<(String, usize)>, bool) {
        let mut worst = Kind::Same;
        let mut shaped = false;
        let mut shapes = Vec::with_capacity(fields.len());
        for (name, from, to) in fields {
            let part = self.part(from, to);
            let shape = match part.shape {
                Some(shape) => {
                    shaped = true;
                    shape
                }
                None => self.push(Shape::Any),
            };
            shapes.push((name.clone(), shape));
            worst = worst.max(part.kind);
        }
        (worst, shapes, shaped)
    }

    /// A part that holds one other part for each of its elements or
    /// values.
    fn each(&mut self, inner: Part) -> Part {
        Part {
            kind: inner.kind,
            shape: inner.shape.map(|elem| self.push(Shape::Each(elem))),
        }
    }

    fn part(&mut self, from: &Type, to: &Type) -> Part {
        if from == to {
            return Part::of(Kind::Same);
        }
        match (from, to) {
            (Type::Money(a), Type::Money(b)) => match (a, b) {
                (Some(_), None) => Part::of(Kind::Free),
                (None, Some(code)) => Part {
                    kind: Kind::Checked,
                    shape: Some(self.push(Shape::Money(code))),
                },
                (Some(a), Some(b)) => Part::of(Kind::Clash(a, b)),
                (None, None) => Part::of(Kind::Same),
            },
            // A shared loan is read, never written: it follows what it
            // lends.
            (Type::Ref(a), Type::Ref(b)) => self.part(a, b),
            (Type::Array(a), Type::Array(b)) => {
                let inner = self.part(a, b);
                self.each(inner)
            }
            (Type::Map(ak, av), Type::Map(bk, bv)) => {
                if ak != bk {
                    // No key is money; whatever differs here is not a
                    // currency a value could be checked for.
                    return Part::of(Kind::Unrelated);
                }
                let inner = self.part(av, bv);
                self.each(inner)
            }
            // The callee writes through the loan, and the caller reads
            // what it wrote: the two must agree exactly.
            // The two differ, or the walk would not be here, so the loan
            // is never the same loan, whatever a part inside it is
            // guessed to be.
            (Type::RefMut(a), Type::RefMut(b)) => {
                self.inside_fn += 1;
                let inner = self.part(a, b).kind;
                self.inside_fn -= 1;
                match inner {
                    Kind::Unrelated => Part::of(Kind::Unrelated),
                    clash @ Kind::Clash(..) => Part::of(clash),
                    _ => Part::of(Kind::Exact(Exact::MutLoan)),
                }
            }
            // A function value is called, never looked into. One that
            // takes plain `money` and returns `money[X]` stands for one
            // that takes `money[X]` and returns plain `money`: every
            // argument it is then given and every result it then gives
            // goes freely. Any other difference would need a check inside
            // the function, which nothing outside it can make.
            (Type::Fn(ap, ar), Type::Fn(bp, br)) => {
                let same_but_currencies = ap.len() == bp.len()
                    && ap
                        .iter()
                        .zip(bp.iter())
                        .chain(std::iter::once((ar.as_ref(), br.as_ref())))
                        .all(|(a, b)| a.without_currency() == b.without_currency());
                if !same_but_currencies {
                    return Part::of(Kind::Unrelated);
                }
                // The arguments go from the place's parameters into the
                // value's; the result comes from the value's into the
                // place's.
                let mut pairs: Vec<(&Type, &Type)> = bp.iter().zip(ap.iter()).collect();
                pairs.push((ar, br));
                // Nothing in here is checked while the program runs, so
                // nothing in here may be guessed: see `met`.
                self.inside_fn += 1;
                let mut free = true;
                for (from, to) in pairs {
                    free &= matches!(self.part(from, to).kind, Kind::Same | Kind::Free);
                }
                self.inside_fn -= 1;
                if free {
                    Part::of(Kind::Free)
                } else {
                    Part::of(Kind::Exact(Exact::FnType))
                }
            }
            (Type::Tuple(a), Type::Tuple(b)) => {
                if a.len() != b.len() {
                    return Part::of(Kind::Unrelated);
                }
                let fields: Vec<(String, Type, Type)> = a
                    .iter()
                    .zip(b)
                    .enumerate()
                    .map(|(i, (a, b))| (i.to_string(), a.clone(), b.clone()))
                    .collect();
                let (kind, shapes, shaped) = self.fields(&fields);
                Part {
                    kind,
                    shape: shaped.then(|| self.push(Shape::Fields(shapes))),
                }
            }
            (Type::Struct(an, aa), Type::Struct(bn, ba)) => {
                if an != bn || aa.len() != ba.len() {
                    return Part::of(Kind::Unrelated);
                }
                let Some(declared) = self.cx.structs.get(an) else {
                    return Part::of(Kind::Unrelated);
                };
                let key = (from.clone(), to.clone());
                // A pair met before, a type that holds itself among them.
                if let Some(index) = self.seen.iter().position(|seen| seen.pair == key) {
                    return self.met(index);
                }
                let own = self.push(Shape::Any);
                let begun = self.begin(key, own);
                let (sa, sb) = (self.cx.args_subst(an, aa), self.cx.args_subst(an, ba));
                let fields: Vec<(String, Type, Type)> = declared
                    .iter()
                    .map(|(name, ty)| (name.clone(), substitute(ty, &sa), substitute(ty, &sb)))
                    .collect();
                let (kind, shapes, shaped) = self.fields(&fields);
                self.shapes[own] = Shape::Fields(shapes);
                self.end(begun, kind);
                Part {
                    kind,
                    shape: shaped.then_some(own),
                }
            }
            (Type::Enum(an, aa), Type::Enum(bn, ba)) => {
                if an != bn || aa.len() != ba.len() {
                    return Part::of(Kind::Unrelated);
                }
                let Some(declared) = self.cx.enums.get(an) else {
                    return Part::of(Kind::Unrelated);
                };
                let key = (from.clone(), to.clone());
                if let Some(index) = self.seen.iter().position(|seen| seen.pair == key) {
                    return self.met(index);
                }
                let own = self.push(Shape::Any);
                let begun = self.begin(key, own);
                let (sa, sb) = (self.cx.args_subst(an, aa), self.cx.args_subst(an, ba));
                let mut worst = Kind::Same;
                let mut any_shaped = false;
                let mut variants = Vec::with_capacity(declared.len());
                for (variant, fields) in declared {
                    let fields: Vec<(String, Type, Type)> = fields
                        .iter()
                        .map(|(name, ty)| (name.clone(), substitute(ty, &sa), substitute(ty, &sb)))
                        .collect();
                    let (kind, shapes, shaped) = self.fields(&fields);
                    worst = worst.max(kind);
                    any_shaped |= shaped;
                    variants.push((variant_key(an, variant), shapes));
                }
                self.shapes[own] = Shape::Variants(variants);
                self.end(begun, worst);
                Part {
                    kind: worst,
                    shape: any_shaped.then_some(own),
                }
            }
            _ => Part::of(Kind::Unrelated),
        }
    }
}

impl Checker {
    /// How a value of type `from` goes to a place of type `to`.
    pub(super) fn flow(&self, from: &Type, to: &Type) -> Flow {
        if from == to {
            return Flow::Same;
        }
        // Only currencies may differ, and nothing may be unknown.
        if from.contains_error()
            || to.contains_error()
            || from.without_currency() != to.without_currency()
        {
            return Flow::Unrelated;
        }
        let mut walk = Walk {
            cx: self,
            shapes: Vec::new(),
            seen: Vec::new(),
            inside_fn: 0,
            guessed: usize::MAX,
        };
        let part = walk.part(from, to);
        match (part.kind, part.shape) {
            (Kind::Free, _) => Flow::Free,
            (Kind::Checked, Some(root)) => Flow::Checked(walk.shapes, root),
            (Kind::Clash(a, b), _) => Flow::Clash(a, b),
            (Kind::Exact(why), _) => Flow::Exact(why),
            // Two types that differ and whose parts do not: not a
            // difference this module knows.
            (Kind::Same | Kind::Checked | Kind::Unrelated, _) => Flow::Unrelated,
        }
    }

    /// The value of `expr`, of type `actual`, where `expected` is wanted
    /// and the two are different types. True when the difference is one
    /// of currencies and has been dealt with: the value goes freely, or
    /// its check is recorded, or the diagnostic is reported (`*failed`).
    /// False when the types differ in something else, which the caller
    /// reports.
    pub(super) fn currency_flow(
        &mut self,
        expr: &Expr,
        actual: &Type,
        expected: &Type,
        place: Option<Place>,
        failed: &mut bool,
    ) -> bool {
        let place = place.unwrap_or_else(|| Place::other("the place it goes to"));
        match self.flow(actual, expected) {
            Flow::Same | Flow::Unrelated => false,
            Flow::Free => true,
            Flow::Checked(shapes, root) => {
                self.currency_checks.insert(
                    expr.span(),
                    CurrencyCheck {
                        shapes,
                        root,
                        place: place.what.clone(),
                        wanted: expected.referent().to_string(),
                        value: expr_text(expr),
                        plain: place.plain(expected.referent()),
                    },
                );
                true
            }
            Flow::Clash(from, to) => {
                *failed = true;
                self.currency_clash(expr, actual, expected, &place, from, to);
                true
            }
            Flow::Exact(why) => {
                *failed = true;
                self.currency_exact(expr, actual, expected, why);
                true
            }
        }
    }

    /// `SFR-E0107`: a value in one known currency where a place of another
    /// is wanted.
    fn currency_clash(
        &mut self,
        expr: &Expr,
        actual: &Type,
        expected: &Type,
        place: &Place,
        from: &'static str,
        to: &'static str,
    ) {
        let value = expr_text(expr);
        let whole = actual.referent().is_money();
        let convert = if whole {
            format!(
                "SARFAR never converts on its own. Convert the amount with a rate you supply: {}.",
                conversions(&value, from, to, |call| call)
            )
        } else {
            format!(
                "SARFAR never converts on its own. Convert each amount `m` of `{value}` with a rate you supply: {}.",
                conversions("m", from, to, |call| call)
            )
        };
        let plain = match place.plain(expected.referent()) {
            Some(plain) => format!(
                " If {} is meant to hold any currency, declare it {plain}.",
                place.what
            ),
            None => String::new(),
        };
        self.emit(
            ErrorId::CurrencyTypes,
            expr.span(),
            format!(
                "wrong currency: {} is `{}`, found `{}`",
                place.what,
                expected.referent(),
                actual.referent()
            ),
            Some(format!("{convert}{plain}")),
            Some(expected.to_string()),
            Some(actual.to_string()),
        );
    }

    /// `SFR-E0008` for two types that differ in a currency inside a `&mut`
    /// loan or a function type. The fix names what to write on each side.
    fn currency_exact(&mut self, expr: &Expr, actual: &Type, expected: &Type, why: Exact) {
        let fix = match why {
            Exact::MutLoan => {
                let (got, want) = (actual.referent(), expected.referent());
                let local = match expr {
                    Expr::Borrow { expr: place, .. } => place_parts(place).map(|(root, _, _)| root),
                    other => place_parts(other).map(|(root, _, _)| root),
                };
                let whole = matches!(
                    expr,
                    Expr::Borrow { expr: place, .. } if matches!(**place, Expr::Name { .. })
                );
                let declare = match local {
                    Some(name) if whole => format!(
                        "declare the local with the type the loan wants, `mut {name}: {want} := ...`"
                    ),
                    _ => format!("give the place that is lent the type `{want}`"),
                };
                format!(
                    "What is written through a `&mut` loan is read again by its owner, so the two types must name the same currencies: `{got}` cannot be lent as `&mut {want}`. Either {declare}, or declare the parameter `&mut {got}`."
                )
            }
            // The function is a part of a larger value, a field of a
            // struct: there is no closure to write around the value.
            Exact::FnType if !matches!(expected.referent(), Type::Fn(..)) => {
                let (got, want) = (actual.referent(), expected.referent());
                format!(
                    "A `{got}` holds a function value, and what a function takes and gives cannot be checked from outside it, so a `{got}` is never a `{want}`: not even a check of every amount in it now would cover what its functions return later. Build the value as a `{want}` from the start, with functions declared for the currencies it names (a result `money[EUR]` where the type has `money[EUR]`), or declare the place `{got}`."
                )
            }
            Exact::FnType => {
                let closure = match (expected.referent(), expr) {
                    (Type::Fn(params, ret), Expr::Name { name, .. })
                        if self.functions.contains_key(name) =>
                    {
                        let names = free_names(params.len(), name);
                        let written: Vec<String> = names
                            .iter()
                            .zip(params)
                            .map(|(name, ty)| format!("{name}: {ty}"))
                            .collect();
                        let passed: Vec<String> = names
                            .iter()
                            .zip(params)
                            .map(|(name, ty)| match ty {
                                Type::RefMut(_) => format!("&mut {name}"),
                                _ => name.clone(),
                            })
                            .collect();
                        Some(format!(
                            "`fn({}) -> {ret} {{ {name}({}) }}`",
                            written.join(", "),
                            passed.join(", ")
                        ))
                    }
                    // A bound method, `b.set`, which the checker wrote as
                    // a closure with names no program can write: the
                    // call it makes, with names of its own.
                    (
                        Type::Fn(params, ret),
                        Expr::Lambda {
                            params: hidden,
                            body,
                            ..
                        },
                    ) if hidden.len() == params.len()
                        && hidden.iter().all(|p| p.name.starts_with('$')) =>
                    {
                        match body.stmts.as_slice() {
                            [Stmt::Expr { expr: call, .. }] => {
                                let mut call = expr_text(call);
                                let names = free_names(params.len(), &call);
                                // The longest first: `$x` starts `$xs`.
                                let mut order: Vec<usize> = (0..hidden.len()).collect();
                                order.sort_by_key(|i| std::cmp::Reverse(hidden[*i].name.len()));
                                for i in order {
                                    call = call.replace(&hidden[i].name, &names[i]);
                                }
                                let written: Vec<String> = names
                                    .iter()
                                    .zip(params)
                                    .map(|(name, ty)| format!("{name}: {ty}"))
                                    .collect();
                                Some(format!(
                                    "`fn({}) -> {ret} {{ {call} }}`",
                                    written.join(", ")
                                ))
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                };
                let how = match closure {
                    Some(closure) => format!(
                        "Wrap the call in a closure of the type that is wanted, {closure}: its arguments and its result are then checked where they pass."
                    ),
                    _ => format!(
                        "Write a closure of the type `{}` that calls the function: its arguments and its result are then checked where they pass.",
                        expected.referent()
                    ),
                };
                format!(
                    "A function type names the currencies of its parameters and its result exactly: a `{}` is not a `{}`. {how}",
                    actual.referent(),
                    expected.referent()
                )
            }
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

    /// One more element of a literal, or one more value of a map literal,
    /// whose elements so far have the type `so_far`: the type they all
    /// have with this one. An element that differs in a currency makes
    /// that part plain `money`, into which every element goes freely.
    pub(super) fn check_joined(&mut self, elem: &Expr, so_far: &Type) -> Type {
        self.currency_soft = true;
        let ty = self.check_expr(elem, Some(so_far));
        self.currency_soft = false;
        if ty == Type::Error || ty == *so_far {
            return so_far.clone();
        }
        match self.join(so_far, &ty) {
            Some(joined) => joined,
            None => {
                self.type_mismatch(elem.span(), so_far, &ty);
                so_far.clone()
            }
        }
    }

    /// The type that values of the types `a` and `b`, which differ in
    /// currencies at most, both go into freely: where they name different
    /// currencies, or only one does, plain `money`. `None` when there is
    /// none, as for two function types.
    pub(super) fn join(&self, a: &Type, b: &Type) -> Option<Type> {
        let joined = merge(a, b)?;
        let free = |from: &Type| from == &joined || self.flow(from, &joined) == Flow::Free;
        (free(a) && free(b)).then_some(joined)
    }

    /// Two amounts that an operation needs in one currency (`+`, a
    /// comparison, `min`, `ratio`): the currency the result is known to
    /// have, the one either type names. The run time checks the pair
    /// (`SFR-E0070`), so one name is enough. `Err` when the types name
    /// two.
    pub(super) fn one_currency(
        a: Option<&'static str>,
        b: Option<&'static str>,
    ) -> Result<Option<&'static str>, (&'static str, &'static str)> {
        match (a, b) {
            (Some(a), Some(b)) if a != b => Err((a, b)),
            (Some(code), _) | (_, Some(code)) => Ok(Some(code)),
            (None, None) => Ok(None),
        }
    }

    /// Whether two values of the types `l` and `r` may be compared: the
    /// types are one type, or differ in currencies at most, which the
    /// comparison checks while the program runs. `Err` when they name
    /// two different currencies for one part.
    pub(super) fn comparable(
        &self,
        l: &Type,
        r: &Type,
    ) -> Result<bool, (&'static str, &'static str)> {
        if l == r {
            return Ok(true);
        }
        match self.flow(l, r) {
            Flow::Clash(a, b) => Err((a, b)),
            Flow::Unrelated | Flow::Exact(_) => Ok(false),
            Flow::Same | Flow::Free | Flow::Checked(..) => Ok(true),
        }
    }

    /// `SFR-E0107` for an operation `what` on amounts in the currencies
    /// `left` and `right`, at `span`. `fixed` writes the whole operation
    /// with its `right` side replaced by a conversion.
    pub(super) fn currencies_mixed(
        &mut self,
        what: &str,
        span: Span,
        right: &Expr,
        (left_code, right_code): (&'static str, &'static str),
        fixed: impl Fn(String) -> String,
    ) {
        let value = expr_text(right);
        self.emit(
            ErrorId::CurrencyTypes,
            span,
            format!("`{what}` mixes two currencies: `{left_code}` and `{right_code}`"),
            Some(format!(
                "SARFAR never converts on its own. Convert one side with a rate you supply: {}.",
                conversions(&value, right_code, left_code, fixed)
            )),
            Some(format!("money[{left_code}]")),
            Some(format!("money[{right_code}]")),
        );
    }

    /// The currency in the type of `arg`, an argument already checked as
    /// money of any currency.
    pub(super) fn currency_of(&self, arg: &Expr) -> Option<&'static str> {
        match self.types_by_span.get(&arg.span()).map(Type::referent) {
            Some(Type::Money(code)) => *code,
            _ => None,
        }
    }

    /// The code a `money(d, code)` or `convert(m, code, ...)` names when
    /// it is written as a literal: the currency the result is known to
    /// have. A code that is computed, a constant included, is known only
    /// while the program runs.
    pub(super) fn literal_code(code: &Expr) -> Option<&'static str> {
        let Expr::Str { parts, .. } = code else {
            return None;
        };
        match parts.as_slice() {
            [StrPart::Text(text)] => crate::money::find_currency(text).map(|c| c.code),
            _ => None,
        }
    }
}

/// The parameter at `index` of the function `callee`, whose parameters
/// are named `names`, as a place.
pub(super) fn param_place(callee: &str, names: &[String], index: usize) -> Place {
    match names.get(index) {
        Some(name) => Place::new(
            format!("parameter `{name}` of `{}`", declared_name(callee)),
            Declared::Named(name.clone()),
        ),
        None => Place::other(format!(
            "parameter {} of `{}`",
            index + 1,
            declared_name(callee)
        )),
    }
}

/// `a` and `b` with every part where they differ in a currency made plain
/// `money`. [`Checker::join`] decides whether both go into the result.
fn merge(a: &Type, b: &Type) -> Option<Type> {
    if a == b {
        return Some(a.clone());
    }
    let each = |xs: &[Type], ys: &[Type]| -> Option<Vec<Type>> {
        if xs.len() != ys.len() {
            return None;
        }
        xs.iter().zip(ys).map(|(x, y)| merge(x, y)).collect()
    };
    match (a, b) {
        (Type::Money(_), Type::Money(_)) => Some(Type::MONEY),
        (Type::Array(x), Type::Array(y)) => Some(Type::Array(Box::new(merge(x, y)?))),
        (Type::Ref(x), Type::Ref(y)) => Some(Type::Ref(Box::new(merge(x, y)?))),
        (Type::Map(xk, xv), Type::Map(yk, yv)) if xk == yk => {
            Some(Type::Map(xk.clone(), Box::new(merge(xv, yv)?)))
        }
        (Type::Tuple(xs), Type::Tuple(ys)) => Some(Type::Tuple(each(xs, ys)?)),
        (Type::Struct(x, xs), Type::Struct(y, ys)) if x == y => {
            Some(Type::Struct(x.clone(), each(xs, ys)?))
        }
        (Type::Enum(x, xs), Type::Enum(y, ys)) if x == y => {
            Some(Type::Enum(x.clone(), each(xs, ys)?))
        }
        // Two function types: the one that takes and returns plain
        // money, when both go there freely, which `join` decides.
        (Type::Fn(..), Type::Fn(..)) if a.without_currency() == b.without_currency() => {
            Some(a.without_currency())
        }
        _ => None,
    }
}

/// The place a `&mut place` argument lends, as written.
pub(super) fn lent_text(arg: &Expr) -> String {
    match arg {
        Expr::Borrow { expr, .. } => expr_text(expr),
        other => expr_text(other),
    }
}

/// `count` names for the parameters of a closure a fix writes around the
/// call `call`: letters the call does not use itself.
fn free_names(count: usize, call: &str) -> Vec<String> {
    let used: Vec<&str> = call
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .collect();
    let mut names: Vec<String> = ('a'..='z')
        .map(|c| c.to_string())
        .filter(|name| !used.contains(&name.as_str()))
        .take(count)
        .collect();
    while names.len() < count {
        names.push(format!("arg_{}", names.len() + 1));
    }
    names
}
