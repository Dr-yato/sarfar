from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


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


CENT = Decimal("0.01")


@dataclass
class _Lot:
    units: int               # units still on the shelf
    value: Decimal           # value still in the lot
    original_units: int      # units the lot was created with
    original_value: Decimal  # value the lot was created with


@dataclass
class _Sale:
    units: int
    cost: Decimal
    returned: int


def _commercial(amount: Decimal) -> Decimal:
    return amount.quantize(CENT, rounding=ROUND_HALF_UP)


def _portion_cost(take: int, lot: _Lot) -> Decimal:
    """Cost of `take` units from `lot`. Taking the last units of a lot yields the value left in it."""
    if take == lot.units:
        return lot.value
    with localcontext() as ctx:
        ctx.prec = 50
        return _commercial(lot.original_value * take / lot.original_units)


def fifo_month(movements: list[Movement]) -> FifoMonth:
    """`movements` are one article's stock movements for the month, in the order they happened.
    Raise ValueError for an error."""
    lots: list[_Lot] = []
    sale_costs: list[Decimal] = []
    sales: dict[str, _Sale] = {}
    return_total = Decimal("0")

    for m in movements:
        if m.quantity <= 0:
            raise ValueError(f"{m.reference}: quantity must be above zero")

        if m.kind == "purchase":
            if m.invoice_amount < 0:
                raise ValueError(f"{m.reference}: invoice amount cannot be negative")
            lots.append(_Lot(m.quantity, m.invoice_amount, m.quantity, m.invoice_amount))

        elif m.kind == "sale":
            if m.reference in sales:
                raise ValueError(f"{m.reference}: duplicate sale reference")
            available = sum(lot.units for lot in lots)
            if m.quantity > available:
                raise ValueError(
                    f"{m.reference}: sale of {m.quantity} units exceeds stock of {available}"
                )
            remaining = m.quantity
            cost = Decimal("0")
            for lot in lots:
                if remaining == 0:
                    break
                if lot.units == 0:
                    continue
                take = min(lot.units, remaining)
                part = _portion_cost(take, lot)
                lot.units -= take
                lot.value -= part
                cost += part
                remaining -= take
            sale_costs.append(cost)
            sales[m.reference] = _Sale(units=m.quantity, cost=cost, returned=0)

        elif m.kind == "return":
            sale = sales.get(m.reference)
            if sale is None:
                raise ValueError(f"return refers to unknown sale {m.reference}")
            if sale.returned + m.quantity > sale.units:
                raise ValueError(
                    f"{m.reference}: returns exceed the {sale.units} units sold"
                )
            with localcontext() as ctx:
                ctx.prec = 50
                value = _commercial(sale.cost * m.quantity / sale.units)
            sale.returned += m.quantity
            return_total += value
            lots.append(_Lot(m.quantity, value, m.quantity, value))

        else:
            raise ValueError(f"unknown movement kind: {m.kind}")

    closing_quantity = sum(lot.units for lot in lots)
    closing_value = sum((lot.value for lot in lots), Decimal("0"))
    cost_of_sales = sum(sale_costs, Decimal("0")) - return_total

    return FifoMonth(
        sale_costs=sale_costs,
        cost_of_sales=cost_of_sales,
        closing_quantity=closing_quantity,
        closing_value=closing_value,
    )
