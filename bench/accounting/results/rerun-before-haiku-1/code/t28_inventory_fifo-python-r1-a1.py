from dataclasses import dataclass
from decimal import Decimal
from fractions import Fraction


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


class _Lot:
    """A stock lot. Values are tracked in cents as exact fractions."""

    def __init__(self, quantity: int, value_cents: Fraction) -> None:
        self.orig_quantity = quantity
        self.orig_value_cents = value_cents
        self.quantity = quantity
        self.value_cents = value_cents


def _round_int(x: Fraction) -> int:
    """Round to the nearest integer, halves away from zero (commercial rounding)."""
    sign = -1 if x < 0 else 1
    a = abs(x)
    n = a.numerator // a.denominator
    if a - n >= Fraction(1, 2):
        n += 1
    return sign * n


def _cents_to_decimal(cents: int) -> Decimal:
    return Decimal(cents).scaleb(-2)


def fifo_month(movements: list[Movement]) -> FifoMonth:
    """`movements` are one article's stock movements for the month, in the order they happened.
    Raise ValueError for an error."""
    lots: list[_Lot] = []
    sale_units: dict[str, int] = {}
    sale_cost_cents: dict[str, int] = {}
    returned_units: dict[str, int] = {}
    sale_costs: list[int] = []
    returns_total_cents = 0

    for m in movements:
        if m.quantity <= 0:
            raise ValueError(f"movement {m.reference!r} must have a quantity above zero")

        if m.kind == "purchase":
            lots.append(_Lot(m.quantity, Fraction(m.invoice_amount) * 100))

        elif m.kind == "sale":
            if m.reference in sale_units:
                raise ValueError(f"duplicate sale reference {m.reference!r}")
            available = sum(lot.quantity for lot in lots)
            if m.quantity > available:
                raise ValueError(
                    f"sale {m.reference!r} needs {m.quantity} units but only {available} are in stock"
                )

            cost = 0
            remaining = m.quantity
            for lot in lots:
                if remaining == 0:
                    break
                take = min(remaining, lot.quantity)
                if take == lot.quantity:
                    # Last units of the lot: take whatever value is left.
                    piece = _round_int(lot.value_cents)
                    lot.value_cents = Fraction(0)
                else:
                    piece = _round_int(
                        Fraction(take) * lot.orig_value_cents / lot.orig_quantity
                    )
                    lot.value_cents -= piece
                lot.quantity -= take
                cost += piece
                remaining -= take

            lots = [lot for lot in lots if lot.quantity > 0]
            sale_units[m.reference] = m.quantity
            sale_cost_cents[m.reference] = cost
            sale_costs.append(cost)

        elif m.kind == "return":
            if m.reference not in sale_units:
                raise ValueError(f"return refers to unknown sale {m.reference!r}")
            already = returned_units.get(m.reference, 0)
            if already + m.quantity > sale_units[m.reference]:
                raise ValueError(
                    f"returns for sale {m.reference!r} exceed the units sold"
                )
            returned_units[m.reference] = already + m.quantity

            value = _round_int(
                Fraction(sale_cost_cents[m.reference] * m.quantity, sale_units[m.reference])
            )
            returns_total_cents += value
            # The returned units come back as a new, newest lot.
            lots.append(_Lot(m.quantity, Fraction(value)))

        else:
            raise ValueError(f"unknown movement kind {m.kind!r}")

    cost_of_sales_cents = sum(sale_costs) - returns_total_cents
    closing_quantity = sum(lot.quantity for lot in lots)
    closing_cents = _round_int(sum((lot.value_cents for lot in lots), Fraction(0)))

    return FifoMonth(
        sale_costs=[_cents_to_decimal(c) for c in sale_costs],
        cost_of_sales=_cents_to_decimal(cost_of_sales_cents),
        closing_quantity=closing_quantity,
        closing_value=_cents_to_decimal(closing_cents),
    )
