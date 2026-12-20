from dataclasses import dataclass
from decimal import Decimal
from fractions import Fraction
from math import floor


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


def _round_cents(x: Fraction) -> int:
    # commercial rounding (half away from zero) of a value in EUR to cents
    c = x * 100
    if c >= 0:
        return floor(c + Fraction(1, 2))
    return -floor(-c + Fraction(1, 2))


def _to_dec(cents: int) -> Decimal:
    return Decimal(cents).scaleb(-2)


class _Lot:
    __slots__ = ("orig_units", "orig_cents", "units", "cents")

    def __init__(self, units: int, cents: int):
        self.orig_units = units
        self.orig_cents = cents
        self.units = units
        self.cents = cents


def fifo_month(movements: list[Movement]) -> FifoMonth:
    lots: list[_Lot] = []
    sales: dict[str, list[int]] = {}  # reference -> [units sold, cost cents, units returned]
    sale_costs: list[int] = []
    total_sales = 0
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
                raise ValueError("invoice amount not in whole cents")
            lots.append(_Lot(m.quantity, int(cents)))
        elif m.kind == "sale":
            if m.reference in sales:
                raise ValueError("duplicate sale reference")
            available = sum(l.units for l in lots)
            if m.quantity > available:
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
                    part = lot.cents
                else:
                    part = _round_cents(Fraction(take * lot.orig_cents, lot.orig_units * 100))
                    part = min(part, lot.cents)
                lot.units -= take
                lot.cents -= part
                need -= take
                cost += part
            lots = [l for l in lots if l.units > 0]
            sales[m.reference] = [m.quantity, cost, 0]
            sale_costs.append(cost)
            total_sales += cost
        elif m.kind == "return":
            s = sales.get(m.reference)
            if s is None:
                raise ValueError("return refers to unknown sale")
            if s[2] + m.quantity > s[0]:
                raise ValueError("returned units exceed units sold")
            s[2] += m.quantity
            value = _round_cents(Fraction(s[1] * m.quantity, s[0] * 100))
            lots.append(_Lot(m.quantity, value))
            total_returns += value
        else:
            raise ValueError("unknown movement kind")

    closing_q = sum(l.units for l in lots)
    closing_v = sum(l.cents for l in lots)
    return FifoMonth(
        sale_costs=[_to_dec(c) for c in sale_costs],
        cost_of_sales=_to_dec(total_sales - total_returns),
        closing_quantity=closing_q,
        closing_value=_to_dec(closing_v),
    )
