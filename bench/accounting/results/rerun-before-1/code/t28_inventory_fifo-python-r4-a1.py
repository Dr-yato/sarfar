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


_CENT = Decimal("0.01")


def _to_cents(x: Fraction) -> int:
    """Round a non-negative exact amount (EUR) to whole cents, half up."""
    return math.floor(x * 100 + Fraction(1, 2))


def _dec(cents: int) -> Decimal:
    return (Decimal(cents) / 100).quantize(_CENT)


class _Lot:
    __slots__ = ("units", "value", "orig_units", "orig_cents")

    def __init__(self, units: int, cents: int):
        self.units = units
        self.value = cents          # remaining value in cents
        self.orig_units = units
        self.orig_cents = cents


def fifo_month(movements: list[Movement]) -> FifoMonth:
    lots: list[_Lot] = []
    sales: dict[str, list[int]] = {}   # ref -> [units sold, cost cents, units returned]
    sale_order: list[str] = []
    total_returns = 0

    for m in movements:
        if not isinstance(m.quantity, int) or isinstance(m.quantity, bool) or m.quantity <= 0:
            raise ValueError("quantity must be a positive integer")
        if m.kind == "purchase":
            amt = Fraction(m.invoice_amount)
            if amt < 0:
                raise ValueError("negative invoice amount")
            cents = amt * 100
            if cents.denominator != 1:
                raise ValueError("invoice amount has fractions of a cent")
            lots.append(_Lot(m.quantity, int(cents)))
        elif m.kind == "sale":
            if m.reference in sales:
                raise ValueError("duplicate sale reference")
            if m.quantity > sum(l.units for l in lots):
                raise ValueError("sale exceeds stock")
            need = m.quantity
            cost = 0
            for lot in lots:
                if need == 0:
                    break
                if lot.units == 0:
                    continue
                take = min(need, lot.units)
                if take == lot.units:
                    c = lot.value
                else:
                    c = _to_cents(Fraction(take * lot.orig_cents, lot.orig_units * 100))
                    c = min(c, lot.value)
                lot.units -= take
                lot.value -= c
                cost += c
                need -= take
            sales[m.reference] = [m.quantity, cost, 0]
            sale_order.append(m.reference)
        elif m.kind == "return":
            s = sales.get(m.reference)
            if s is None:
                raise ValueError("return refers to unknown sale")
            if s[2] + m.quantity > s[0]:
                raise ValueError("return exceeds units sold")
            s[2] += m.quantity
            val = _to_cents(Fraction(s[1] * m.quantity, s[0] * 100))
            lots.append(_Lot(m.quantity, val))
            total_returns += val
        else:
            raise ValueError("unknown movement kind")

    total_sales = sum(sales[r][1] for r in sale_order)
    closing_units = sum(l.units for l in lots)
    closing_value = sum(l.value for l in lots)
    return FifoMonth(
        sale_costs=[_dec(sales[r][1]) for r in sale_order],
        cost_of_sales=_dec(total_sales - total_returns),
        closing_quantity=closing_units,
        closing_value=_dec(closing_value),
    )
