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


def _round_cents(x: Fraction) -> Decimal:
    """Round a non-negative Fraction to cents, halves away from zero."""
    cents = floor(x * 100 + Fraction(1, 2))
    return Decimal(cents).scaleb(-2)


class _Lot:
    def __init__(self, units: int, value: Decimal):
        self.orig_units = units
        self.orig_value = value
        self.units = units
        self.value = value


def fifo_month(movements: list[Movement]) -> FifoMonth:
    """`movements` are one article's stock movements for the month, in the order they happened.
    Raise ValueError for an error."""
    lots: list[_Lot] = []
    sale_costs: list[Decimal] = []
    sales: dict[str, list] = {}  # reference -> [units sold, cost, units returned]
    total_sales = Decimal("0.00")
    total_returns = Decimal("0.00")

    for m in movements:
        if not isinstance(m.quantity, int) or m.quantity <= 0:
            raise ValueError("quantity must be above zero")
        if m.kind == "purchase":
            amt = m.invoice_amount
            if amt < 0:
                raise ValueError("negative invoice amount")
            lots.append(_Lot(m.quantity, amt))
        elif m.kind == "sale":
            if m.reference in sales:
                raise ValueError("duplicate sale reference")
            if sum(l.units for l in lots) < m.quantity:
                raise ValueError("sale exceeds stock")
            need = m.quantity
            cost = Decimal("0.00")
            for lot in lots:
                if need == 0:
                    break
                if lot.units == 0:
                    continue
                take = min(need, lot.units)
                if take == lot.units:
                    part = lot.value
                else:
                    unit = Fraction(lot.orig_value) / lot.orig_units
                    part = _round_cents(unit * take)
                lot.units -= take
                lot.value -= part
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
                raise ValueError("return exceeds units sold")
            s[2] += m.quantity
            value = _round_cents(Fraction(s[1]) * m.quantity / s[0])
            lots.append(_Lot(m.quantity, value))
            total_returns += value
        else:
            raise ValueError("unknown movement kind")

    closing_q = sum(l.units for l in lots)
    closing_v = sum((l.value for l in lots), Decimal("0.00"))
    return FifoMonth(
        sale_costs=sale_costs,
        cost_of_sales=total_sales - total_returns,
        closing_quantity=closing_q,
        closing_value=closing_v,
    )
