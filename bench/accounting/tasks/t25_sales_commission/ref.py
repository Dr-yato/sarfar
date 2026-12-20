from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP

CAP = Decimal("12000.00")
BANDS = [(Decimal("100000"), Decimal("0.02")), (Decimal("250000"), Decimal("0.035")), (None, Decimal("0.05"))]


@dataclass
class SalesReturn:
    amount: Decimal
    sold_in: str


@dataclass
class Statement:
    net_sales: Decimal
    commission: Decimal
    clawback: Decimal
    payout: Decimal
    carried_forward: Decimal


def commission(net_sales: Decimal) -> Decimal:
    """The commission a quarter's statement shows: bands, rounded to the cent, capped."""
    total, lower = Decimal(0), Decimal(0)
    for upper, rate in BANDS:
        top = net_sales if upper is None else min(net_sales, upper)
        if top > lower:
            total += (top - lower) * rate
        if upper is not None:
            lower = upper
    return min(total.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP), CAP)


def commission_statement(quarter: str, sales: list[Decimal], returns: list[SalesReturn],
                         earlier_sales: dict[str, Decimal], brought_forward: Decimal) -> Statement:
    net = sum(sales, Decimal("0.00"))
    returned: dict[str, Decimal] = {}
    for r in returns:
        if r.sold_in == quarter:
            net -= r.amount
        else:
            returned[r.sold_in] = returned.get(r.sold_in, Decimal(0)) + r.amount
    earned = commission(net)
    clawback = Decimal("0.00")
    for q, back in returned.items():
        clawback += commission(earlier_sales[q]) - commission(earlier_sales[q] - back)
    due = earned - clawback - brought_forward
    zero = Decimal("0.00")
    return Statement(net, earned, clawback, max(due, zero), max(-due, zero))
