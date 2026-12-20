from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class SalesReturn:
    amount: Decimal   # EUR net value of the returned goods, positive
    sold_in: str      # the quarter the goods were sold in, e.g. "2025-Q1"


@dataclass
class Statement:
    net_sales: Decimal         # this quarter's sales less returns of this quarter's goods
    commission: Decimal        # on this quarter's net sales, after the cap
    clawback: Decimal          # total for returns of goods sold in earlier quarters, 0 or positive
    payout: Decimal
    carried_forward: Decimal   # shortfall for the next statement, 0 or positive


_CENT = Decimal("0.01")
_T1 = Decimal("100000")
_T2 = Decimal("250000")
_CAP = Decimal("12000.00")


def _commission(net: Decimal) -> Decimal:
    if net <= 0:
        return Decimal("0.00")
    total = Decimal(0)
    total += min(net, _T1) * Decimal("0.02")
    if net > _T1:
        total += (min(net, _T2) - _T1) * Decimal("0.035")
    if net > _T2:
        total += (net - _T2) * Decimal("0.05")
    total = total.quantize(_CENT, rounding=ROUND_HALF_UP)
    return min(total, _CAP)


def commission_statement(quarter: str, sales: list[Decimal], returns: list[SalesReturn],
                         earlier_sales: dict[str, Decimal], brought_forward: Decimal) -> Statement:
    """`quarter` is the statement's quarter, e.g. "2025-Q3". `sales` are the net amounts of the
    quarter's invoices. `earlier_sales` gives, for each earlier quarter that has returns, the net
    sales its commission was last worked out on. `brought_forward` is the shortfall from the last
    statement, 0 or positive. All amounts are in EUR. Returns are never more than the sales of
    their quarter."""
    same = Decimal(0)
    earlier_returns: dict[str, Decimal] = {}
    for r in returns:
        if r.sold_in == quarter:
            same += r.amount
        else:
            earlier_returns[r.sold_in] = earlier_returns.get(r.sold_in, Decimal(0)) + r.amount

    net_sales = sum(sales, Decimal(0)) - same
    commission = _commission(net_sales)

    clawback = Decimal(0)
    for q, ret in earlier_returns.items():
        base = earlier_sales[q]
        clawback += _commission(base) - _commission(base - ret)
    clawback = clawback.quantize(_CENT, rounding=ROUND_HALF_UP)

    deductions = clawback + brought_forward
    payout = commission - deductions
    if payout >= 0:
        carried = Decimal("0.00")
    else:
        carried = -payout
        payout = Decimal("0.00")

    return Statement(
        net_sales=net_sales.quantize(_CENT, rounding=ROUND_HALF_UP),
        commission=commission,
        clawback=clawback,
        payout=payout.quantize(_CENT, rounding=ROUND_HALF_UP),
        carried_forward=carried.quantize(_CENT, rounding=ROUND_HALF_UP),
    )
