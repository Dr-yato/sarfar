from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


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
_CAP = Decimal("12000")
_BAND1_TOP = Decimal("100000")
_BAND2_TOP = Decimal("250000")
_RATE1 = Decimal("0.02")
_RATE2 = Decimal("0.035")
_RATE3 = Decimal("0.05")
_ZERO = Decimal("0")


def _commission(net: Decimal) -> Decimal:
    """Commission on a quarter's net sales under the banded plan, capped and rounded to the cent."""
    if net <= 0:
        return Decimal("0.00")
    band1 = min(net, _BAND1_TOP)
    band2 = min(max(net - _BAND1_TOP, _ZERO), _BAND2_TOP - _BAND1_TOP)
    band3 = max(net - _BAND2_TOP, _ZERO)
    raw = band1 * _RATE1 + band2 * _RATE2 + band3 * _RATE3
    capped = min(raw, _CAP)
    return capped.quantize(_CENT, rounding=ROUND_HALF_UP)


def commission_statement(quarter: str, sales: list[Decimal], returns: list[SalesReturn],
                         earlier_sales: dict[str, Decimal], brought_forward: Decimal) -> Statement:
    """`quarter` is the statement's quarter, e.g. "2025-Q3". `sales` are the net amounts of the
    quarter's invoices. `earlier_sales` gives, for each earlier quarter that has returns, the net
    sales its commission was last worked out on. `brought_forward` is the shortfall from the last
    statement, 0 or positive. All amounts are in EUR. Returns are never more than the sales of
    their quarter."""
    with localcontext() as ctx:
        ctx.prec = 50

        sales_total = sum(sales, _ZERO)

        returns_this_quarter = _ZERO
        returns_by_quarter: dict[str, Decimal] = {}
        for r in returns:
            if r.sold_in == quarter:
                returns_this_quarter += r.amount
            else:
                returns_by_quarter[r.sold_in] = returns_by_quarter.get(r.sold_in, _ZERO) + r.amount

        net_sales = sales_total - returns_this_quarter
        commission = _commission(net_sales)

        clawback = _ZERO
        for earlier_quarter, returned in returns_by_quarter.items():
            if earlier_quarter not in earlier_sales:
                raise ValueError(f"no earlier sales given for quarter {earlier_quarter}")
            original = earlier_sales[earlier_quarter]
            paid = _commission(original)
            recalculated = _commission(original - returned)
            clawback += paid - recalculated
        clawback = clawback.quantize(_CENT, rounding=ROUND_HALF_UP)

        deductions = clawback + brought_forward
        balance = commission - deductions
        if balance >= 0:
            payout = balance
            carried = _ZERO
        else:
            payout = _ZERO
            carried = -balance

        return Statement(
            net_sales=net_sales,
            commission=commission,
            clawback=clawback,
            payout=payout.quantize(_CENT, rounding=ROUND_HALF_UP),
            carried_forward=carried.quantize(_CENT, rounding=ROUND_HALF_UP),
        )
