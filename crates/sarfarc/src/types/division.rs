//! Decimal division that says how it rounds (v0.71). `a / b` of two
//! decimals compiles only when the checker can see the quotient is exact:
//! the divisor is a decimal literal, or a constant whose value is one,
//! that is not zero and whose digits have no prime factor but 2 and 5
//! (`100d`, `4d`, `0.5d`, `2.5d`, `0.25d`). Such a quotient always ends;
//! if it needs more than 18 places when the program runs, the program
//! stops (`SFR-E0100`), it never rounds. Every other decimal `/` is
//! `SFR-E0099`.
//!
//! A chain of decimal factors and divisors, `a / b / c`, `a / b * c`, or
//! `c * a / b`, is one diagnostic, whose fix divides the product of the
//! factors by the product of the divisors and so rounds once. Its fix is
//! the call that means the same where the checker can see one: `prorate`
//! in place of `mul(m, a / b, r)`, `prorate` or `div` of the money in
//! place of `money(amount(x) * a / b, currency(x), r)`, `money(div(...))`
//! for a code written as a literal, or `prorate` in place of a `mul` that
//! reads a local that is only the quotient, when the operands are names
//! that still mean the same values there. Elsewhere the fix names both
//! ways out, `prorate` with a placeholder that cannot be a name, and
//! `div(a, b, 18, Rounding.HalfUp)`.

use std::collections::HashMap;

use super::Checker;
use crate::ast::*;
use crate::decimal::{Dec, DecError, Rounding, MAX_SCALE};
use crate::diagnostics::{Diagnostic, ErrorId, MAX_DIAGNOSTICS};
use crate::pretty::{expr_text, factor_text};
use crate::span::Span;

/// Where the generic fix puts the money: a placeholder no name can be.
const AMOUNT: &str = "<amount of money>";

/// What the checker remembers for the fixes of `SFR-E0099`.
#[derive(Default)]
pub(super) struct Division {
    /// The value of each constant that is a decimal literal, or `-` before
    /// one, or another such constant, or `-` before one: what a divisor
    /// may name.
    pub(super) const_decimals: HashMap<String, Dec>,
    /// The value of each decimal constant the checker can work out:
    /// literals, other constants, and exact arithmetic of them.
    const_values: HashMap<String, Dec>,
    /// Each `SFR-E0097` product by the span of the product: its
    /// diagnostic, the money, and the factor as written, so that a chain,
    /// `m * 0.5d * 2d`, becomes one diagnostic with one `mul` (v0.71).
    pub(super) products: HashMap<Span, (usize, String, String)>,
    /// The refused chain that is the whole initializer of the `:=` being
    /// checked. The `Let` takes it.
    pub(super) let_init: Option<Refused>,
    /// Immutable locals that are only a refused quotient, by the span of
    /// their name.
    locals: HashMap<Span, QuotientLocal>,
    /// Refused chains by the span of the expression: their diagnostic.
    chains: HashMap<Span, usize>,
    /// Diagnostics of chains merged into a larger one, removed at the end.
    dropped: Vec<usize>,
    /// The expression being checked as the factor of `mul(m, by, r)` or as
    /// the amount of `money(d, code, r)`, by its span.
    context: Option<(Span, Context)>,
}

#[derive(Clone)]
pub(super) enum Context {
    /// `mul(m, here, r)`: the amount and the rounding as written.
    Mul { m: String, r: String },
    /// `money(here, code, r)`.
    Money { code: Expr, r: String },
}

/// A refused chain: the index of its diagnostic, and the chain.
pub(super) struct Refused {
    diag: usize,
    chain: Chain,
}

/// `num[0] * num[1] * ... / (den[0] * den[1] * ...)`, as written.
#[derive(Clone)]
struct Chain {
    num: Vec<Expr>,
    den: Vec<Expr>,
    /// The spans of the operands in the order the source evaluates them.
    order: Vec<Span>,
    /// The names the operands read, each with the immutable binding it
    /// means there; `None` when an operand calls a function, or reads a
    /// binding that can change.
    names: Option<Vec<(String, Option<Span>)>>,
    /// Loops and closures around the chain.
    loops: u32,
    lambdas: usize,
}

impl Chain {
    /// `num` then `den` is not the order the source evaluates them in.
    fn reordered(&self) -> bool {
        let written = self.num.iter().chain(&self.den).map(Expr::span);
        !written.eq(self.order.iter().copied())
    }

    fn num_text(&self) -> String {
        product_text(&self.num)
    }

    fn den_text(&self) -> String {
        product_text(&self.den)
    }

    /// Before a fix that changes the order of operands that call
    /// functions.
    fn order_note(&self) -> &'static str {
        if self.names.is_none() && self.reordered() {
            "Bind each call to a local first, so that the calls still run in the order written, then use the locals in the call that follows. "
        } else {
            ""
        }
    }
}

struct QuotientLocal {
    name: String,
    refused: Refused,
    reads: usize,
    /// The amount and the rounding of `mul(m, local, r)`, when the
    /// operands mean there what they meant where the local was bound.
    mul: Option<(String, String)>,
}

impl Checker {
    /// `left / right` of two decimals: accepted when the divisor is exact
    /// in general, else `SFR-E0099`. `whole_init` is true when the
    /// division is the whole initializer of a `:=`.
    pub(super) fn decimal_quotient(
        &mut self,
        expr: &Expr,
        left: &Expr,
        right: &Expr,
        whole_init: bool,
    ) {
        let divisor = self.literal_divisor(right);
        if divisor.is_some_and(|d| d.coeff == 0) {
            // A literal zero: no quotient at all.
            let (a, b) = (expr_text(left), expr_text(right));
            self.emit(
                ErrorId::InexactDivision,
                expr.span(),
                format!(
                    "decimal division by zero: `{}` has no quotient",
                    expr_text(expr)
                ),
                Some(format!("Divide by a number that is not zero. For a divisor known only when the program runs, write `div({a}, divisor, 18, Rounding.HalfUp)`, which stops with `SFR-E0019` on a zero.")),
                Some("a divisor other than zero".into()),
                Some(b),
            );
            return;
        }
        let refused = !divisor.is_some_and(Dec::is_exact_divisor);
        self.decimal_chain(expr, refused, whole_init);
    }

    /// `left * right` of two decimals: one link of a chain that may hold
    /// a refused division.
    pub(super) fn decimal_product(&mut self, expr: &Expr, whole_init: bool) {
        self.decimal_chain(expr, false, whole_init);
    }

    /// A decimal `*` or `/` whose operands are checked. When it or a `*` or
    /// `/` inside it is a refused division, the chain has one diagnostic,
    /// at the whole chain.
    fn decimal_chain(&mut self, expr: &Expr, refused_here: bool, whole_init: bool) {
        let mut chain = Chain {
            num: Vec::new(),
            den: Vec::new(),
            order: Vec::new(),
            names: Some(Vec::new()),
            loops: self.loops,
            lambdas: self.lambdas.borrow().len(),
        };
        let mut inner = Vec::new();
        flatten(expr, false, true, &mut chain, &mut inner);
        let merged: Vec<usize> = inner
            .iter()
            .filter_map(|span| self.division.chains.remove(span))
            .collect();
        if !refused_here && merged.is_empty() {
            return;
        }
        let mut names = Some(Vec::new());
        for operand in chain.num.iter().chain(&chain.den) {
            if let Some(list) = &mut names {
                if !self.stable_operand(operand, list) {
                    names = None;
                }
            }
        }
        chain.names = names;
        let context = match &self.division.context {
            Some((at, context)) if *at == expr.span() => Some(context.clone()),
            _ => None,
        };
        let fix = self.chain_fix(&chain, context.as_ref());
        let diagnostic = Diagnostic::new(
            &self.file,
            &self.source,
            ErrorId::InexactDivision,
            expr.span(),
            format!(
                "decimal division must say how it rounds: `{}` is exact only for a divisor such as `100d` or `4d`",
                expr_text(expr)
            ),
            Some(fix),
        )
        .with_types(
            Some("div(decimal, decimal, int, Rounding)".into()),
            Some("decimal / decimal".into()),
        );
        let index = match merged.split_first() {
            Some((first, rest)) => {
                self.diagnostics[*first] = diagnostic;
                self.division.dropped.extend_from_slice(rest);
                *first
            }
            None => {
                if self.diagnostics.len() >= MAX_DIAGNOSTICS {
                    return;
                }
                self.diagnostics.push(diagnostic);
                self.diagnostics.len() - 1
            }
        };
        self.division.chains.insert(expr.span(), index);
        if whole_init {
            self.division.let_init = Some(Refused { diag: index, chain });
        }
    }

    /// True when `expr` reads only literals, constants, and immutable
    /// bindings that are not `&mut` loans, through fields and operators,
    /// and calls no function but `amount`, `currency`, and `to_decimal`:
    /// evaluated again later, it gives the same value. The names it reads
    /// go to `names` with the binding each one means here.
    fn stable_operand(&self, expr: &Expr, names: &mut Vec<(String, Option<Span>)>) -> bool {
        match expr {
            Expr::Int { .. } | Expr::Decimal { .. } | Expr::Float { .. } | Expr::Bool { .. } => {
                true
            }
            Expr::Str { parts, .. } => parts.iter().all(|part| match part {
                StrPart::Text(_) => true,
                StrPart::Expr(e) => self.stable_operand(e, names),
            }),
            Expr::Name { name, .. } => match self.lookup_quiet(name) {
                Some(binding) => {
                    if binding.mutable || matches!(binding.ty, Type::RefMut(_)) {
                        return false;
                    }
                    names.push((name.clone(), Some(binding.span)));
                    true
                }
                None if self.consts.contains_key(name) => {
                    names.push((name.clone(), None));
                    true
                }
                None => false,
            },
            Expr::Unary { expr, .. } => self.stable_operand(expr, names),
            Expr::Binary { left, right, .. } => {
                self.stable_operand(left, names) && self.stable_operand(right, names)
            }
            Expr::Field { recv, .. } => self.stable_operand(recv, names),
            Expr::Call { callee, args, .. } => match &**callee {
                Expr::Name { name, .. }
                    if matches!(name.as_str(), "amount" | "currency" | "to_decimal")
                        && self.lookup_quiet(name).is_none()
                        && !self.functions.contains_key(name) =>
                {
                    args.iter().all(|a| self.stable_operand(a, names))
                }
                _ => false,
            },
            _ => false,
        }
    }

    /// The operands of `chain` still mean, here, what they meant where
    /// the chain was written, with no loop or closure between.
    fn same_operands(&self, chain: &Chain) -> bool {
        let Some(names) = &chain.names else {
            return false;
        };
        chain.loops == self.loops
            && chain.lambdas == self.lambdas.borrow().len()
            && names.iter().all(|(name, at)| {
                let now = self.lookup_quiet(name).map(|b| b.span);
                match at {
                    Some(at) => now == Some(*at),
                    None => now.is_none() && self.consts.contains_key(name),
                }
            })
    }

    /// The fix of a refused chain, with the call that replaces the
    /// `mul` or the `money(...)` it is written in, where there is one.
    fn chain_fix(&self, chain: &Chain, context: Option<&Context>) -> String {
        let (n, d) = (chain.num_text(), chain.den_text());
        let note = chain.order_note();
        match context {
            Some(Context::Mul { m, r }) => format!(
                "{note}Write `prorate({m}, {n}, {d}, {r})` in place of the `mul`: it multiplies `{m}` by `{n}` and divides by `{d}` exactly, then rounds once. The quotient alone would have to round before the product, and lose part of a minor unit. {}",
                rounded_quotient(&n, &d)
            ),
            Some(Context::Money { code, r }) => {
                if let Some((x, rest)) = amount_of(chain, code) {
                    let call = if rest.is_empty() {
                        format!("div({x}, {d}, {r})")
                    } else {
                        format!("prorate({x}, {}, {d}, {r})", product_text(&rest))
                    };
                    return format!("{note}Write `{call}` in place of the `money(...)` call: it divides `{x}` exactly and rounds once to its currency's minor unit, which is the currency `currency({x})` names. The quotient alone would have to round before `money` rounds it again.");
                }
                if let Some(places) = literal_code_places(code) {
                    let code = expr_text(code);
                    return format!("{note}Write `money(div({n}, {d}, {places}, {r}), {code})` in place of the `money(...)` call: `div` forms the exact quotient and rounds it once to the {places} places of {code}, which `money` then keeps as they are. The quotient alone would have to round before `money` rounds it again.");
                }
                generic_fix(chain)
            }
            None => generic_fix(chain),
        }
    }

    /// The value of `expr` when it is a decimal literal, `-` before one,
    /// or a constant (not shadowed by a local) whose value is one.
    fn literal_divisor(&self, expr: &Expr) -> Option<Dec> {
        match expr {
            Expr::Decimal { value, .. } => Some(*value),
            Expr::Unary {
                op: UnaryOp::Neg,
                expr,
                ..
            } => self.literal_divisor(expr),
            Expr::Name { name, .. } if self.lookup_quiet(name).is_none() => {
                self.division.const_decimals.get(name).copied()
            }
            _ => None,
        }
    }

    /// Note a decimal constant, after its value is checked: constants are
    /// checked in the order they depend on each other, so one that names
    /// another finds it here. Its arithmetic is worked out now, so that a
    /// product or quotient that needs more than 18 places is reported
    /// before the program runs (`SFR-E0100`).
    pub(super) fn note_const_decimal(&mut self, decl: &ConstDecl) {
        if let Some(value) = self.const_literal(&decl.init) {
            self.division
                .const_decimals
                .insert(decl.name.clone(), value);
        }
        if let Some(value) = self.const_value(&decl.init) {
            self.division.const_values.insert(decl.name.clone(), value);
        }
    }

    /// A constant's value when it is a decimal literal, another such
    /// constant, or `-` before either.
    fn const_literal(&self, expr: &Expr) -> Option<Dec> {
        match expr {
            Expr::Decimal { value, .. } => Some(*value),
            Expr::Name { name, .. } => self.division.const_decimals.get(name).copied(),
            Expr::Unary {
                op: UnaryOp::Neg,
                expr,
                ..
            } => self.const_literal(expr).and_then(|d| d.checked_neg().ok()),
            _ => None,
        }
    }

    /// The value of a constant decimal expression, where every part is
    /// known and exact; `SFR-E0100` for a `*` or `/` that would need more
    /// than 18 places.
    fn const_value(&mut self, expr: &Expr) -> Option<Dec> {
        match expr {
            Expr::Decimal { value, .. } => Some(*value),
            Expr::Name { name, .. } => self.division.const_values.get(name).copied(),
            Expr::Unary {
                op: UnaryOp::Neg,
                expr,
                ..
            } => self.const_value(expr)?.checked_neg().ok(),
            Expr::Binary {
                op,
                left,
                right,
                span,
            } => {
                let a = self.const_value(left)?;
                let b = self.const_value(right)?;
                let result = match op {
                    BinOp::Add => a.checked_add(b),
                    BinOp::Sub => a.checked_sub(b),
                    BinOp::Mul => a.checked_mul(b),
                    // A refused division is `SFR-E0099` already.
                    BinOp::Div if b.is_exact_divisor() => a.checked_div(b),
                    _ => return None,
                };
                match result {
                    Ok(value) => Some(value),
                    Err(DecError::Inexact) => {
                        let rounded = if *op == BinOp::Mul {
                            a.mul_rounded(b, MAX_SCALE, Rounding::HalfUp)
                        } else {
                            a.div_rounded(b, MAX_SCALE, Rounding::HalfUp)
                        };
                        let what = if *op == BinOp::Mul {
                            "product of `*`"
                        } else {
                            "quotient of `/`"
                        };
                        let literal = rounded
                            .map(|d| {
                                format!(
                                    ", such as `{}d`, the exact value rounded half up",
                                    d.to_text()
                                )
                            })
                            .unwrap_or_default();
                        let call = if *op == BinOp::Mul { "mul" } else { "div" };
                        self.emit(
                            ErrorId::PlacesLost,
                            *span,
                            format!("the exact {what} needs more than 18 places after the point"),
                            Some(format!("A `decimal` keeps at most 18 places, and SARFAR never drops one on its own. A constant cannot call `{call}`: write its value as a literal of at most 18 places{literal}, or compute it in a function with `{call}({}, {}, 18, Rounding.HalfUp)`.", expr_text(left), expr_text(right))),
                            None,
                            None,
                        );
                        None
                    }
                    Err(_) => None,
                }
            }
            _ => None,
        }
    }

    /// After `name := ...` is bound: an immutable local that is only a
    /// refused chain, whose use in a `mul` may turn its fix into
    /// `prorate`.
    pub(super) fn bound_quotient(&mut self, name: &str, name_span: Span, mutable: bool) {
        let Some(refused) = self.division.let_init.take() else {
            return;
        };
        if mutable {
            return;
        }
        self.division.locals.insert(
            name_span,
            QuotientLocal {
                name: name.to_string(),
                refused,
                reads: 0,
                mul: None,
            },
        );
    }

    /// A read of the local declared at `declared`.
    pub(super) fn read_local(&mut self, declared: Span) {
        if let Some(local) = self.division.locals.get_mut(&declared) {
            local.reads += 1;
        }
    }

    /// Before the factor of `mul(m, by, r)` is checked: a chain written
    /// there, or a local that is only one, gets `prorate` as its fix.
    /// Returns what to give back to [`Checker::after_context`].
    pub(super) fn before_mul_factor(&mut self, args: &[Expr]) -> Option<(Span, Context)> {
        let m = expr_text(&args[0]);
        let r = args
            .get(2)
            .map(expr_text)
            .unwrap_or_else(|| "Rounding.HalfUp".to_string());
        if let Expr::Name { name, .. } = &args[1] {
            if let Some(declared) = self.lookup_quiet(name).map(|b| b.span) {
                let same = self
                    .division
                    .locals
                    .get(&declared)
                    .is_some_and(|local| self.same_operands(&local.refused.chain));
                if let Some(local) = self.division.locals.get_mut(&declared) {
                    local.mul = same.then(|| (m.clone(), r.clone()));
                }
            }
        }
        self.division
            .context
            .replace((args[1].span(), Context::Mul { m, r }))
    }

    /// Before the amount of `money(d, code, r)` is checked.
    pub(super) fn before_money_amount(&mut self, args: &[Expr]) -> Option<(Span, Context)> {
        let context = match args {
            [d, code, r] => Some((
                d.span(),
                Context::Money {
                    code: code.clone(),
                    r: expr_text(r),
                },
            )),
            _ => None,
        };
        std::mem::replace(&mut self.division.context, context)
    }

    /// After the factor of `mul` or the amount of `money` is checked.
    pub(super) fn after_context(&mut self, saved: Option<(Span, Context)>) {
        self.division.context = saved;
    }

    /// Once every function is checked: a local that is only a refused
    /// chain, read once, by a `mul` where its operands still mean the
    /// same, gets the `prorate` call that replaces both as its fix. Then
    /// the diagnostics of chains merged into larger ones go.
    pub(super) fn finish_division_fixes(&mut self) {
        for local in std::mem::take(&mut self.division.locals).into_values() {
            let Some((m, r)) = local.mul else {
                continue;
            };
            if local.reads != 1 {
                continue;
            }
            let Refused { diag, chain } = local.refused;
            let Some(d) = self.diagnostics.get_mut(diag) else {
                continue;
            };
            if d.id != ErrorId::InexactDivision.code() {
                continue;
            }
            let name = local.name;
            let (a, b) = (chain.num_text(), chain.den_text());
            d.suggested_fix = Some(format!(
                "Write `prorate({m}, {a}, {b}, {r})` in place of `mul({m}, {name}, {r})`, and drop `{name}`: it multiplies `{m}` by `{a}` and divides by `{b}` exactly, then rounds once. A quotient worked out first, such as `{name}`, would have to round before the product, and lose part of a minor unit. {}",
                rounded_quotient(&a, &b)
            ));
        }
        let mut dropped = std::mem::take(&mut self.division.dropped);
        dropped.sort_unstable();
        dropped.dedup();
        for index in dropped.into_iter().rev() {
            if index < self.diagnostics.len() {
                self.diagnostics.remove(index);
            }
        }
    }
}

/// Split a decimal `*` / `/` chain into the factors and the divisors.
/// A `/` in a divisor stays one operand: `a / (b / c)` stops on a zero `c`,
/// which `a * c / b` would not. The spans of the `*` and `/` inside the
/// chain go to `inner`.
fn flatten(expr: &Expr, inverted: bool, top: bool, chain: &mut Chain, inner: &mut Vec<Span>) {
    match expr {
        Expr::Binary {
            op: BinOp::Mul,
            left,
            right,
            span,
        } => {
            if !top {
                inner.push(*span);
            }
            flatten(left, inverted, false, chain, inner);
            flatten(right, inverted, false, chain, inner);
        }
        Expr::Binary {
            op: BinOp::Div,
            left,
            right,
            span,
        } if !inverted => {
            if !top {
                inner.push(*span);
            }
            flatten(left, false, false, chain, inner);
            flatten(right, true, false, chain, inner);
        }
        operand => {
            chain.order.push(operand.span());
            if inverted {
                chain.den.push(operand.clone());
            } else {
                chain.num.push(operand.clone());
            }
        }
    }
}

/// Operands multiplied, as an argument: `a`, `a * b`, `(a + b) * c`.
fn product_text(operands: &[Expr]) -> String {
    match operands {
        [one] => expr_text(one),
        _ => operands
            .iter()
            .enumerate()
            .map(|(i, e)| factor_text(e, i > 0))
            .collect::<Vec<_>>()
            .join(" * "),
    }
}

/// For `money(amount(x) * a / b, currency(x), r)`: `x` as written and the
/// other factors, when `amount(x)` is a factor exactly once and `x` is a
/// name or a field of one.
fn amount_of(chain: &Chain, code: &Expr) -> Option<(String, Vec<Expr>)> {
    let x = call_arg(code, "currency")?;
    if !plain(x) {
        return None;
    }
    let x_text = expr_text(x);
    let is_amount = |e: &Expr| call_arg(e, "amount").is_some_and(|y| expr_text(y) == x_text);
    if chain.num.iter().filter(|e| is_amount(e)).count() != 1 {
        return None;
    }
    let rest = chain
        .num
        .iter()
        .filter(|e| !is_amount(e))
        .cloned()
        .collect();
    Some((x_text, rest))
}

/// The one argument of `name(arg)`.
fn call_arg<'a>(expr: &'a Expr, name: &str) -> Option<&'a Expr> {
    match expr {
        Expr::Call { callee, args, .. } if args.len() == 1 => match &**callee {
            Expr::Name { name: called, .. } if called == name => Some(&args[0]),
            _ => None,
        },
        _ => None,
    }
}

/// A name, or a field of one.
fn plain(expr: &Expr) -> bool {
    match expr {
        Expr::Name { .. } => true,
        Expr::Field { recv, .. } => plain(recv),
        _ => false,
    }
}

/// The places of a currency code written as a literal of the table.
fn literal_code_places(code: &Expr) -> Option<u32> {
    match code {
        Expr::Str { parts, .. } => match parts.as_slice() {
            [StrPart::Text(text)] => crate::money::find_currency(text).map(|c| c.places),
            _ => None,
        },
        _ => None,
    }
}

/// The second half of a fix: the rounded quotient.
fn rounded_quotient(a: &str, b: &str) -> String {
    format!("For the quotient itself, write `div({a}, {b}, 18, Rounding.HalfUp)`: the exact quotient rounded once to 18 places, as `/` did before v0.71; a rate or a share usually keeps fewer places.")
}

/// The fix of a chain the checker cannot follow into a `mul` or a
/// `money(...)`.
fn generic_fix(chain: &Chain) -> String {
    let (a, b) = (chain.num_text(), chain.den_text());
    let note = chain.order_note();
    format!("{note}If this quotient is going to multiply an amount of money, write `prorate({AMOUNT}, {a}, {b}, Rounding.HalfUp)` in place of that product, with the amount where `{AMOUNT}` stands: it multiplies the amount by `{a}` and divides by `{b}` exactly, then rounds once to the minor unit. Otherwise say how the quotient rounds: `div({a}, {b}, 18, Rounding.HalfUp)` is the exact quotient rounded once to 18 places, as `/` did before v0.71; a rate or a share usually keeps fewer places. Only a divisor whose digits have no prime factor but 2 and 5, written as a literal such as `100d`, `4d`, or `0.5d`, keeps `/`, because the quotient is exact.")
}
