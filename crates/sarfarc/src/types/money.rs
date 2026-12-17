//! Types of `money` arithmetic (v0.46). Money adds to and subtracts from
//! money, and is multiplied by an `int`, on either side: the operators
//! that are exact. Nothing else: no `money * money`, no number added to
//! money, and no `/` or `%`. Since v0.70 `money * decimal` is not an
//! operator either (`SFR-E0097`), because it would have to round without
//! saying how: `mul`, `div`, `prorate`, and `ratio` take its place, and
//! `split` and `allocate` hand out every minor unit. Two amounts whose
//! currencies are known only while the program runs meet as a run-time
//! error (`SFR-E0070`); two whose types name different currencies
//! (`money[EUR]`, v0.75) are a compile error (`SFR-E0107`).

use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::pretty::{expr_text, operand_text};
use crate::span::Span;

impl Checker {
    /// `left op right` where `left` is `money`.
    pub(super) fn money_operand(
        &mut self,
        op: BinOp,
        left: &Expr,
        right: &Expr,
        span: Span,
        code: Option<&'static str>,
    ) -> Type {
        let r = self.check_expr(right, None);
        if r == Type::Error {
            return Type::Error;
        }
        match (op, &r) {
            // v0.75: the sum is in the currency either type names; the
            // run time checks the other side (`SFR-E0070`). Two names
            // that differ are `SFR-E0107`.
            (BinOp::Add | BinOp::Sub, Type::Money(other)) => {
                return match Self::one_currency(code, *other) {
                    Ok(code) => Type::Money(code),
                    Err(codes) => {
                        let (lt, sym) = (operand_text(left), op.symbol());
                        self.currencies_mixed(sym, span, right, codes, |conv| {
                            format!("{lt} {sym} {conv}")
                        });
                        Type::Error
                    }
                };
            }
            (BinOp::Mul, Type::Int) => return Type::Money(code),
            _ => {}
        }
        if op == BinOp::Mul && r == Type::Decimal {
            return self.unrounded_product(left, left, right, span);
        }
        let symbol = op.symbol();
        let (m, x) = (operand_arg(left), operand_arg(right));
        let (message, fix, expected) = match op {
            BinOp::Add | BinOp::Sub => (
                format!("`{symbol}` takes two `money` values, found `money` and `{r}`"),
                match r {
                    Type::Int | Type::Decimal => {
                        let number = if r == Type::Int {
                            format!("to_decimal({})", expr_text(right))
                        } else {
                            expr_text(right)
                        };
                        format!(
                            "A number has no currency. Make it money in the same one: `{} {symbol} money({number}, currency({}))`.",
                            operand_text(left),
                            expr_text(left)
                        )
                    }
                    _ => "Both sides must be `money`, in one currency.".to_string(),
                },
                "money",
            ),
            BinOp::Mul => (
                format!("`*` multiplies `money` by an `int`, found `{r}`"),
                match r {
                    Type::Money(_) => format!("Money times money has no meaning. For a share of an amount, write `prorate({m}, part, whole, Rounding.HalfUp)`; for the quotient of two amounts, `ratio(a, b, 18, Rounding.HalfUp)`; for a rate, `mul({m}, rate, Rounding.HalfUp)`."),
                    Type::Float => format!("A `float` is not exact. Write the factor as a decimal literal and say how the product rounds: `mul({m}, 1.5d, Rounding.HalfUp)`."),
                    _ => format!("Multiply by an `int`, such as a quantity, which is exact, or by a `decimal` with `mul({m}, rate, Rounding.HalfUp)`."),
                },
                "int",
            ),
            BinOp::Div => (
                format!("`{symbol}` does not take `money`, since a quotient could lose part of a minor unit"),
                match r {
                    Type::Money(_) => format!("For the quotient of two amounts as a `decimal`, write `ratio({m}, {x}, 18, Rounding.HalfUp)`, rounded once to the places it names. For a share of an amount, write `prorate(m, part, whole, Rounding.HalfUp)`."),
                    Type::Int | Type::Decimal => format!("Say how the quotient rounds: `div({m}, {x}, Rounding.HalfUp)`. For parts that add up to the whole, use `split(m, n, Leftover.Spread)` or `allocate(m, weights)`; for a share, `prorate(m, part, whole, Rounding.HalfUp)`."),
                    _ => format!("Divide by a `decimal` or an `int` with `div({m}, by, Rounding.HalfUp)`, which says how the quotient rounds, or use `split(m, n, Leftover.Spread)` or `allocate(m, weights)` for parts that add up to the whole."),
                },
                "",
            ),
            _ => (
                format!("`{symbol}` does not take `money`, since a quotient could lose part of a minor unit"),
                format!("Money has no remainder. `split({m}, n, Leftover.Spread)` and `allocate({m}, weights)` hand out every minor unit, and `div({m}, by, Rounding.Down)` is the quotient rounded toward zero."),
                "",
            ),
        };
        self.emit(
            ErrorId::TypeMismatch,
            span,
            message,
            Some(fix),
            (!expected.is_empty()).then(|| expected.to_string()),
            Some(format!("money and {r}")),
        );
        Type::Error
    }

    /// `SFR-E0097` (v0.70): `money * decimal`, either way round, would
    /// round without saying how. The fix is the same product as a `mul`.
    pub(super) fn unrounded_product(
        &mut self,
        left: &Expr,
        money: &Expr,
        factor: &Expr,
        span: Span,
    ) -> Type {
        let (mut m, mut d) = (operand_arg(money), operand_arg(factor));
        let actual = if std::ptr::eq(left, money) {
            "money and decimal"
        } else {
            "decimal and money"
        };
        // The span of the whole product, with the parentheses of its
        // operands (v0.73): an inner product of a chain is looked up by
        // the span of the operand that holds it.
        // A chain, `m * 0.5d * 2d` (v0.71): the money side is itself an
        // unrounded product, reported already. That diagnostic becomes the
        // one for the whole chain, with the factors multiplied first.
        let earlier = self.division.products.remove(&money.span());
        // The factor as the left side of a further `*`.
        let mut chained = crate::pretty::factor_text(factor, false);
        if let Some((_, inner_m, inner_d)) = &earlier {
            m = inner_m.clone();
            d = format!("{inner_d} * {}", crate::pretty::factor_text(factor, true));
            chained = d.clone();
        }
        let diagnostic = crate::diagnostics::Diagnostic::new(
            &self.file,
            &self.source,
            ErrorId::UnroundedMoney,
            span,
            "money times a `decimal` must say how it rounds",
            Some(format!("Write `mul({m}, {d}, Rounding.HalfUp)`: the exact product, rounded once to the currency's minor unit. `Rounding.HalfUp` rounds a tie away from zero (the commercial rule); `Rounding.HalfEven` is what `*` did before v0.70; the others are `HalfDown`, `Up`, `Down`, `Floor`, and `Ceiling`. Money times an `int` is exact and keeps `*`.")),
        )
        .with_types(
            Some("mul(money, decimal, Rounding)".into()),
            Some(actual.into()),
        );
        let index = match earlier {
            Some((index, _, _)) if index < self.diagnostics.len() => {
                self.diagnostics[index] = diagnostic;
                index
            }
            _ => {
                if self.diagnostics.len() >= crate::diagnostics::MAX_DIAGNOSTICS {
                    return Type::Money(self.currency_of(money));
                }
                self.diagnostics.push(diagnostic);
                self.diagnostics.len() - 1
            }
        };
        self.division.products.insert(span, (index, m, chained));
        // The product is money whatever the rounding, so what uses it is
        // still checked.
        Type::Money(self.currency_of(money))
    }
}

/// An operand as an argument of a call: `(a + b) * rate` passes `a + b`,
/// since the tree keeps no parentheses.
fn operand_arg(expr: &Expr) -> String {
    expr_text(expr)
}

/// The fix for a number on the left of `+`, `-`, `/`, or `%` and `money`
/// on the right.
pub(super) fn money_fix(op: BinOp, left: &Expr, want: &Type, right: &Expr) -> String {
    let symbol = op.symbol();
    match (op, want) {
        (BinOp::Add | BinOp::Sub, Type::Int | Type::Decimal) => {
            let number = if *want == Type::Int {
                format!("to_decimal({})", expr_text(left))
            } else {
                expr_text(left)
            };
            format!(
                "A number has no currency. Make it money in the same one: `money({number}, currency({})) {symbol} {}`.",
                expr_text(right),
                operand_text(right)
            )
        }
        (BinOp::Mul, Type::Float) => format!("A `float` is not exact. Write the factor as a decimal literal and say how the product rounds: `mul({}, 1.5d, Rounding.HalfUp)`.", operand_arg(right)),
        // v0.71: no `div(m, x, r)` here, which is `m / x`, not what was
        // written.
        (BinOp::Div, _) => format!("A number cannot be divided by money: `{}` has no meaning as an amount. For the quotient of two amounts, both sides must be money: `ratio(a, b, 18, Rounding.HalfUp)`.", expr_text(left)),
        _ => "Money adds to and subtracts from money, and is multiplied by an `int`. `mul`, `div`, and `prorate` take a `Rounding`; `split` and `allocate` hand out every minor unit.".to_string(),
    }
}
