from dataclasses import dataclass
from decimal import Decimal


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


def _div_round(numerator: int, denominator: int) -> int:
    """Round numerator / denominator to the nearest integer, halves up.
    Both arguments are non-negative integers and denominator is above zero."""
    return (2 * numerator + denominator) // (2 * denominator)


def _to_cents(amount, label: str) -> int:
    if not isinstance(amount, Decimal):
        amount = Decimal(str(amount))
    if not amount.is_finite() or amount < 0:
        raise ValueError(f"{label}: amount must be a finite, non-negative number")
    cents = amount * 100
    if cents != cents.to_integral_value():
        raise ValueError(f"{label}: amount has more than two decimal places")
    return int(cents)


def _check_quantity(quantity, label: str) -> int:
    if isinstance(quantity, bool) or not isinstance(quantity, int) or quantity <= 0:
        raise ValueError(f"{label}: quantity must be a whole number above zero")
    return quantity


def _money(cents: int) -> Decimal:
    return Decimal(cents).scaleb(-2)


class _Lot:
    """A lot of stock. Its unit cost is origin_cents / origin_units, unrounded."""

    def __init__(self, origin_units: int, origin_cents: int):
        self.origin_units = origin_units
        self.origin_cents = origin_cents
        self.remaining_units = origin_units
        self.remaining_cents = origin_cents

    def take(self, units: int) -> int:
        """Remove `units` from this lot and return their cost in cents."""
        if units == self.remaining_units:
            # Using up the lot: take whatever value is left, leaving no stray cents.
            cost = self.remaining_cents
        else:
            cost = _div_round(self.origin_cents * units, self.origin_units)
        self.remaining_units -= units
        self.remaining_cents -= cost
        return cost


@dataclass
class _Sale:
    quantity: int
    cost_cents: int
    returned: int


def fifo_month(movements: list[Movement]) -> FifoMonth:
    """`movements` are one article's stock movements for the month, in the order they happened.
    Raise ValueError for an error."""
    lots: list[_Lot] = []
    sales: dict[str, _Sale] = {}
    sale_costs_cents: list[int] = []
    return_total_cents = 0

    for index, m in enumerate(movements):
        label = f"movement {index + 1} ({m.kind} {m.reference})"
        quantity = _check_quantity(m.quantity, label)

        if m.kind == "purchase":
            cents = _to_cents(m.invoice_amount, label)
            lots.append(_Lot(quantity, cents))

        elif m.kind == "sale":
            if m.reference in sales:
                raise ValueError(f"{label}: duplicate sale reference")
            on_hand = sum(lot.remaining_units for lot in lots)
            if quantity > on_hand:
                raise ValueError(
                    f"{label}: sale of {quantity} units exceeds stock of {on_hand} units"
                )
            cost = 0
            needed = quantity
            for lot in lots:
                if needed == 0:
                    break
                if lot.remaining_units == 0:
                    continue
                taken = min(needed, lot.remaining_units)
                cost += lot.take(taken)
                needed -= taken
            sales[m.reference] = _Sale(quantity=quantity, cost_cents=cost, returned=0)
            sale_costs_cents.append(cost)

        elif m.kind == "return":
            sale = sales.get(m.reference)
            if sale is None:
                raise ValueError(f"{label}: return refers to an unknown sale")
            if sale.returned + quantity > sale.quantity:
                raise ValueError(
                    f"{label}: returns would exceed the {sale.quantity} units sold"
                )
            value = _div_round(sale.cost_cents * quantity, sale.quantity)
            sale.returned += quantity
            lots.append(_Lot(quantity, value))
            return_total_cents += value

        else:
            raise ValueError(f"{label}: unknown movement kind {m.kind!r}")

    closing_quantity = sum(lot.remaining_units for lot in lots)
    closing_cents = sum(lot.remaining_cents for lot in lots)
    cost_of_sales_cents = sum(sale_costs_cents) - return_total_cents

    return FifoMonth(
        sale_costs=[_money(c) for c in sale_costs_cents],
        cost_of_sales=_money(cost_of_sales_cents),
        closing_quantity=closing_quantity,
        closing_value=_money(closing_cents),
    )
