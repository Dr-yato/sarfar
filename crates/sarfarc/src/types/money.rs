//! Types of `money` arithmetic (v0.46). Money adds to and subtracts from
//! money, and is multiplied by an `int` or a `decimal`, on either side.
//! Nothing else: no `money * money`, no number added to money, and no `/`
//! or `%`, which `split` and `allocate` replace. Currencies are values, so
//! two currencies meeting is a run-time error (`SFR-E0070`), not a type
//! error.

use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::pretty::{expr_text, operand_text};

impl Checker {
    /// `left op right` where `left` is `money`.
    pub(super) fn money_operand(&mut self, op: BinOp, left: &Expr, right: &Expr) -> Type {
        let r = self.check_expr(right, None);
        if r == Type::Error {
            return Type::Error;
        }
        let fits = match op {
            BinOp::Add | BinOp::Sub => r == Type::Money,
            BinOp::Mul => matches!(r, Type::Int | Type::Decimal),
            _ => false,
        };
        if fits {
            return Type::Money;
        }
        let symbol = op.symbol();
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
                format!("`*` multiplies `money` by an `int` or a `decimal`, found `{r}`"),
                match r {
                    Type::Money => "Money times money has no meaning. Multiply by a number, for example a quantity or a `decimal` rate.".to_string(),
                    Type::Float => "Write the factor as a decimal literal, such as `1.5d`: a `float` is not exact.".to_string(),
                    _ => "Multiply by an `int`, such as a quantity, or a `decimal`, such as a rate.".to_string(),
                },
                "int or decimal",
            ),
            _ => (
                format!("`{symbol}` does not take `money`, since a quotient could lose part of a minor unit"),
                "Divide with `split(m, n)` for equal parts or `allocate(m, ratios)` for shares, which hand out every minor unit, or multiply by a `decimal`, which rounds half to even.".to_string(),
                "",
            ),
        };
        self.emit(
            ErrorId::TypeMismatch,
            left.span().merge(right.span()),
            message,
            Some(fix),
            (!expected.is_empty()).then(|| expected.to_string()),
            Some(format!("money and {r}")),
        );
        Type::Error
    }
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
        _ => "Money adds to and subtracts from money, and is multiplied by an `int` or a `decimal`. Divide it with `split` or `allocate`.".to_string(),
    }
}
