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


_ZERO = Decimal("0.00")


@dataclass
class _Lot:
    units_left: int
    value_left: Decimal
    units_total: int
    value_total: Decimal


@dataclass
class _Sale:
    quantity: int
    cost: Decimal
    returned: int = 0


def _round_cents(x: Fraction) -> Decimal:
    """Commercial rounding (half away from zero) of a non-negative exact fraction to the cent."""
    cents = (2 * 100 * x.numerator + x.denominator) // (2 * x.denominator)
    return Decimal(cents).scaleb(-2)


def _check_quantity(q: object) -> int:
    if not isinstance(q, int) or isinstance(q, bool) or q <= 0:
        raise ValueError("quantity must be a whole number above zero")
    return q


def _check_amount(a: object) -> Decimal:
    if isinstance(a, Decimal):
        amount = a
    elif isinstance(a, int) and not isinstance(a, bool):
        amount = Decimal(a)
    else:
        raise ValueError("invoice amount must be a Decimal")
    if not amount.is_finite() or amount < 0:
        raise ValueError("invoice amount must be a finite, non-negative amount")
    return amount


def fifo_month(movements: list[Movement]) -> FifoMonth:
    """`movements` are one article's stock movements for the month, in the order they happened.
    Raise ValueError for an error."""
    lots: list[_Lot] = []
    sales: dict[str, _Sale] = {}
    sale_costs: list[Decimal] = []
    returns_total = _ZERO

    for m in movements:
        q = _check_quantity(m.quantity)

        if m.kind == "purchase":
            amount = _check_amount(m.invoice_amount)
            lots.append(_Lot(units_left=q, value_left=amount, units_total=q, value_total=amount))

        elif m.kind == "sale":
            if m.reference in sales:
                raise ValueError(f"duplicate sale reference {m.reference!r}")
            available = sum(lot.units_left for lot in lots)
            if q > available:
                raise ValueError(
                    f"sale {m.reference!r} of {q} units exceeds stock of {available} units"
                )

            cost = _ZERO
            need = q
            for lot in lots:
                if need == 0:
                    break
                if lot.units_left == 0:
                    continue
                take = min(lot.units_left, need)
                if take == lot.units_left:
                    # Last units of the lot: take whatever value is left in it.
                    portion = lot.value_left
                else:
                    portion = _round_cents(
                        Fraction(take) * Fraction(lot.value_total) / lot.units_total
                    )
                lot.units_left -= take
                lot.value_left -= portion
                need -= take
                cost += portion

            sales[m.reference] = _Sale(quantity=q, cost=cost)
            sale_costs.append(cost)

        elif m.kind == "return":
            sale = sales.get(m.reference)
            if sale is None:
                raise ValueError(f"return refers to unknown sale {m.reference!r}")
            if sale.returned + q > sale.quantity:
                raise ValueError(
                    f"returns for sale {m.reference!r} exceed the {sale.quantity} units sold"
                )
            sale.returned += q
            value = _round_cents(Fraction(sale.cost) * q / sale.quantity)
            lots.append(_Lot(units_left=q, value_left=value, units_total=q, value_total=value))
            returns_total += value

        else:
            raise ValueError(f"unknown movement kind {m.kind!r}")

    closing_quantity = sum(lot.units_left for lot in lots)
    closing_value = _ZERO
    for lot in lots:
        closing_value += lot.value_left

    cost_of_sales = _ZERO
    for c in sale_costs:
        cost_of_sales += c
    cost_of_sales -= returns_total

    return FifoMonth(
        sale_costs=sale_costs,
        cost_of_sales=cost_of_sales,
        closing_quantity=closing_quantity,
        closing_value=closing_value,
    )
