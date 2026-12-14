from dataclasses import dataclass
from decimal import Decimal
from fractions import Fraction
import math


@dataclass
class Movement:
    kind: str                # "purchase", "sale" or "return"
    reference: str           # purchase or sale reference; on a return, the reference of the sale it belongs to
    quantity: int            # units, always above zero
    invoice_amount: Decimal  # purchase: EUR paid for the whole lot (net); 0.00 on a sale or a return


@dataclass
class FifoMonth:
    sale_costs: list[Decimal]  # the cost of each sale, in the order of the sales
    cost_of_sales: Decimal     # the sales less the returns
    closing_quantity: int      # units
    closing_value: Decimal


def _round_cents(x: Fraction) -> Fraction:
    """Commercial rounding (half away from zero) to cents; returns a Fraction."""
    sign = -1 if x < 0 else 1
    cents = math.floor(abs(x) * 100 + Fraction(1, 2))
    return Fraction(sign * cents, 100)


def _dec(x: Fraction) -> Decimal:
    cents = x * 100
    if cents.denominator != 1:
        raise ValueError("amount is not a whole number of cents")
    return Decimal(int(cents)).scaleb(-2)


def fifo_month(movements: list[Movement]) -> FifoMonth:
    """`movements` are one article's stock movements for the month, in the order they happened.
    Raise ValueError for an error."""
    # lot: [units_remaining, value_remaining (Fraction), unit_cost (Fraction)]
    lots: list[list] = []
    sales: dict[str, list] = {}  # ref -> [units sold, cost (Fraction), units returned]
    sale_order: list[str] = []
    total_sales = Fraction(0)
    total_returns = Fraction(0)

    for m in movements:
        if not isinstance(m.quantity, int) or isinstance(m.quantity, bool) or m.quantity <= 0:
            raise ValueError("quantity must be a positive integer")
        if m.kind == "purchase":
            amount = Fraction(m.invoice_amount)
            if amount < 0:
                raise ValueError("negative invoice amount")
            if _round_cents(amount) != amount:
                raise ValueError("invoice amount has sub-cent precision")
            lots.append([m.quantity, amount, amount / m.quantity])
        elif m.kind == "sale":
            if m.reference in sales:
                raise ValueError("duplicate sale reference")
            if sum(l[0] for l in lots) < m.quantity:
                raise ValueError("sale exceeds stock")
            need = m.quantity
            cost = Fraction(0)
            for lot in lots:
                if need == 0:
                    break
                if lot[0] == 0:
                    continue
                take = min(need, lot[0])
                if take == lot[0]:
                    part = lot[1]
                else:
                    part = _round_cents(take * lot[2])
                lot[0] -= take
                lot[1] -= part
                cost += part
                need -= take
            lots = [l for l in lots if l[0] > 0]
            sales[m.reference] = [m.quantity, cost, 0]
            sale_order.append(m.reference)
            total_sales += cost
        elif m.kind == "return":
            s = sales.get(m.reference)
            if s is None:
                raise ValueError("return refers to unknown sale")
            if s[2] + m.quantity > s[0]:
                raise ValueError("return exceeds units sold")
            s[2] += m.quantity
            value = _round_cents(s[1] * m.quantity / s[0])
            lots.append([m.quantity, value, value / m.quantity])
            total_returns += value
        else:
            raise ValueError("unknown movement kind")

    sale_costs = [_dec(sales[r][1]) for r in sale_order]
    closing_q = sum(l[0] for l in lots)
    closing_v = sum((l[1] for l in lots), Fraction(0))
    return FifoMonth(
        sale_costs=sale_costs,
        cost_of_sales=_dec(total_sales - total_returns),
        closing_quantity=closing_q,
        closing_value=_dec(closing_v),
    )
