from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP
from fractions import Fraction

CENT = Decimal("0.01")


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
    # commercial rounding (half away from zero); values here are non-negative
    sign = -1 if x < 0 else 1
    cents = int((abs(x) * 100 + Fraction(1, 2)).__floor__())
    return Decimal(sign * cents).scaleb(-2).quantize(CENT)


def _frac(d: Decimal) -> Fraction:
    return Fraction(d)


class _Lot:
    __slots__ = ("units", "invoice", "remaining", "value")

    def __init__(self, units: int, invoice: Decimal):
        self.units = units
        self.invoice = invoice
        self.remaining = units
        self.value = invoice


def fifo_month(movements: list[Movement]) -> FifoMonth:
    """`movements` are one article's stock movements for the month, in the order they happened.
    Raise ValueError for an error."""
    lots: list[_Lot] = []
    sales: dict[str, list] = {}  # ref -> [units sold, cost, units returned]
    sale_costs: list[Decimal] = []
    total_sales = Decimal("0.00")
    total_returns = Decimal("0.00")

    for m in movements:
        if m.kind not in ("purchase", "sale", "return"):
            raise ValueError(f"unknown movement kind: {m.kind!r}")
        if not isinstance(m.quantity, int) or isinstance(m.quantity, bool) or m.quantity <= 0:
            raise ValueError("quantity must be a positive integer")
        amt = m.invoice_amount
        if m.kind == "purchase":
            if not isinstance(amt, Decimal) or not amt.is_finite():
                raise ValueError("invalid invoice amount")
            if amt < 0:
                raise ValueError("negative invoice amount")
            if amt != amt.quantize(CENT):
                raise ValueError("invoice amount must be in whole cents")
            lots.append(_Lot(m.quantity, amt.quantize(CENT)))
        elif m.kind == "sale":
            if m.reference in sales:
                raise ValueError("duplicate sale reference")
            stock = sum(l.remaining for l in lots)
            if m.quantity > stock:
                raise ValueError("sale exceeds stock")
            need = m.quantity
            cost = Decimal("0.00")
            for lot in lots:
                if need == 0:
                    break
                if lot.remaining == 0:
                    continue
                t = min(need, lot.remaining)
                if t == lot.remaining:
                    c = lot.value
                else:
                    c = _round_cents(_frac(lot.invoice) * t / lot.units)
                lot.remaining -= t
                lot.value -= c
                need -= t
                cost += c
            lots = [l for l in lots if l.remaining > 0]
            cost = cost.quantize(CENT)
            sales[m.reference] = [m.quantity, cost, 0]
            sale_costs.append(cost)
            total_sales += cost
        else:
            s = sales.get(m.reference)
            if s is None:
                raise ValueError("return refers to an unknown sale")
            if s[2] + m.quantity > s[0]:
                raise ValueError("return exceeds units sold")
            s[2] += m.quantity
            value = _round_cents(_frac(s[1]) * m.quantity / s[0])
            lots.append(_Lot(m.quantity, value))
            total_returns += value

    closing_q = sum(l.remaining for l in lots)
    closing_v = sum((l.value for l in lots), Decimal("0.00")).quantize(CENT)
    return FifoMonth(
        sale_costs=sale_costs,
        cost_of_sales=(total_sales - total_returns).quantize(CENT),
        closing_quantity=closing_q,
        closing_value=closing_v,
    )
