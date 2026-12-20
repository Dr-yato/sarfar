from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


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


def r2(x: Decimal) -> Decimal:
    return x.quantize(CENT, rounding=ROUND_HALF_UP)


def fifo_month(movements: list[Movement]) -> FifoMonth:
    """`movements` are one article's stock movements for the month, in the order they happened.
    Raise ValueError for an error."""
    # a lot: [units bought, value bought, units left, value left]
    lots = []
    sales = {}  # reference -> (units sold, cost)
    costs = []
    cogs = Decimal("0.00")
    for mv in movements:
        if mv.kind == "purchase":
            lots.append([mv.quantity, mv.invoice_amount, mv.quantity, mv.invoice_amount])
        elif mv.kind == "sale":
            need = mv.quantity
            if need > sum(l[2] for l in lots):
                raise ValueError("sale exceeds stock")
            cost = Decimal("0.00")
            for l in lots:
                if need == 0:
                    break
                if l[2] == 0:
                    continue
                take = min(need, l[2])
                if take == l[2]:
                    part = l[3]
                else:
                    part = r2(l[1] * take / l[0])
                l[2] -= take
                l[3] -= part
                cost += part
                need -= take
            costs.append(cost)
            sales[mv.reference] = (mv.quantity, cost)
            cogs += cost
        else:
            sold, cost = sales[mv.reference]
            back = r2(cost * mv.quantity / sold)
            lots.append([mv.quantity, back, mv.quantity, back])
            cogs -= back
    return FifoMonth(costs, cogs, sum(l[2] for l in lots), sum((l[3] for l in lots), Decimal("0.00")))
