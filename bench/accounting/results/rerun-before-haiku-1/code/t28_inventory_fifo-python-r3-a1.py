import math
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
    """A stock lot. Unit cost is original_amount / original_quantity (never rounded)."""

    def __init__(self, original_amount: Decimal, original_quantity: int) -> None:
        self.original_amount = original_amount
        self.original_quantity = original_quantity
        self.units_left = original_quantity
        self.value_left = original_amount


class _Sale:
    def __init__(self, quantity: int, cost: Decimal) -> None:
        self.quantity = quantity
        self.cost = cost
        self.returned = 0


def _round_commercial(x: Fraction) -> Decimal:
    """Round to the cent, halves away from zero."""
    scaled = abs(x) * 100
    n = math.floor(scaled + Fraction(1, 2))
    if x < 0:
        n = -n
    return Decimal(n).scaleb(-2)


def _check_quantity(movement: Movement) -> None:
    if not isinstance(movement.quantity, int) or movement.quantity <= 0:
        raise ValueError(
            f"quantity must be a positive integer for {movement.kind} {movement.reference!r}"
        )


def fifo_month(movements: list[Movement]) -> FifoMonth:
    """`movements` are one article's stock movements for the month, in the order they happened.
    Raise ValueError for an error."""
    lots: list[_Lot] = []
    sales: dict[str, _Sale] = {}
    sale_costs: list[Decimal] = []
    total_returns = Decimal("0")

    for movement in movements:
        kind = movement.kind
        _check_quantity(movement)

        if kind == "purchase":
            amount = Decimal(movement.invoice_amount)
            if amount < 0:
                raise ValueError(f"negative invoice amount on purchase {movement.reference!r}")
            lots.append(_Lot(amount, movement.quantity))

        elif kind == "sale":
            if movement.reference in sales:
                raise ValueError(f"duplicate sale reference {movement.reference!r}")
            remaining = movement.quantity
            cost = Decimal("0")
            for lot in lots:
                if remaining == 0:
                    break
                if lot.units_left == 0:
                    continue
                take = min(remaining, lot.units_left)
                if take == lot.units_left:
                    # Last units of the lot: take whatever value is left.
                    lot_cost = lot.value_left
                else:
                    lot_cost = _round_commercial(
                        Fraction(lot.original_amount) * take / lot.original_quantity
                    )
                lot.units_left -= take
                lot.value_left -= lot_cost
                remaining -= take
                cost += lot_cost
            if remaining > 0:
                raise ValueError(
                    f"sale {movement.reference!r} takes more units than are in stock"
                )
            sales[movement.reference] = _Sale(movement.quantity, cost)
            sale_costs.append(cost)

        elif kind == "return":
            sale = sales.get(movement.reference)
            if sale is None:
                raise ValueError(f"return refers to unknown sale {movement.reference!r}")
            if sale.returned + movement.quantity > sale.quantity:
                raise ValueError(
                    f"returns exceed units sold on sale {movement.reference!r}"
                )
            sale.returned += movement.quantity
            value = _round_commercial(
                Fraction(sale.cost) * movement.quantity / sale.quantity
            )
            # The returned units go back on the shelf as a new lot at the return value.
            lots.append(_Lot(value, movement.quantity))
            total_returns += value

        else:
            raise ValueError(f"unknown movement kind {kind!r}")

    cost_of_sales = sum(sale_costs, Decimal("0")) - total_returns
    closing_quantity = sum(lot.units_left for lot in lots)
    closing_value = sum((lot.value_left for lot in lots), Decimal("0"))

    return FifoMonth(
        sale_costs=sale_costs,
        cost_of_sales=cost_of_sales,
        closing_quantity=closing_quantity,
        closing_value=closing_value,
    )
