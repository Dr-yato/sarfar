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
_CAP = Decimal("12000.00")
_BAND1_TOP = Decimal("100000.00")
_BAND2_TOP = Decimal("250000.00")
_RATE1 = Decimal("0.02")
_RATE2 = Decimal("0.035")
_RATE3 = Decimal("0.05")


def _to_cents(value: Decimal) -> Decimal:
    return value.quantize(_CENT, rounding=ROUND_HALF_UP)


def _banded_commission(net_sales: Decimal) -> Decimal:
    """Uncapped banded commission on net sales. Non-positive sales earn nothing."""
    if net_sales <= 0:
        return Decimal("0")
    commission = min(net_sales, _BAND1_TOP) * _RATE1
    if net_sales > _BAND1_TOP:
        commission += (min(net_sales, _BAND2_TOP) - _BAND1_TOP) * _RATE2
    if net_sales > _BAND2_TOP:
        commission += (net_sales - _BAND2_TOP) * _RATE3
    return commission


def _commission(net_sales: Decimal) -> Decimal:
    """Commission for one quarter under the plan: banded, capped, rounded to the cent."""
    with localcontext() as ctx:
        ctx.prec = 50
        capped = min(_banded_commission(net_sales), _CAP)
        return _to_cents(capped)


def commission_statement(quarter: str, sales: list[Decimal], returns: list[SalesReturn],
                         earlier_sales: dict[str, Decimal], brought_forward: Decimal) -> Statement:
    """`quarter` is the statement's quarter, e.g. "2025-Q3". `sales` are the net amounts of the
    quarter's invoices. `earlier_sales` gives, for each earlier quarter that has returns, the net
    sales its commission was last worked out on. `brought_forward` is the shortfall from the last
    statement, 0 or positive. All amounts are in EUR. Returns are never more than the sales of
    their quarter."""
    with localcontext() as ctx:
        ctx.prec = 50

        # Sum returns per quarter they were sold in.
        returns_by_quarter: dict[str, Decimal] = {}
        for ret in returns:
            returns_by_quarter[ret.sold_in] = (
                returns_by_quarter.get(ret.sold_in, Decimal("0")) + ret.amount
            )

        # This quarter: returns of this quarter's goods simply reduce sales.
        gross_sales = sum(sales, Decimal("0"))
        same_quarter_returns = returns_by_quarter.pop(quarter, Decimal("0"))
        net_sales = gross_sales - same_quarter_returns

        commission = _commission(net_sales)

        # Earlier quarters: claw back the commission that would no longer be due.
        clawback = Decimal("0")
        for earlier_quarter, returned in returns_by_quarter.items():
            if earlier_quarter not in earlier_sales:
                raise ValueError(
                    f"no earlier sales figure given for quarter {earlier_quarter}"
                )
            base = earlier_sales[earlier_quarter]
            paid = _commission(base)
            recalculated = _commission(base - returned)
            clawback += paid - recalculated

        clawback = _to_cents(clawback)
        brought_forward = _to_cents(brought_forward)

        # Clawbacks and any brought-forward shortfall are deducted from the commission.
        total_deduction = clawback + brought_forward
        remaining = commission - total_deduction

        if remaining >= 0:
            payout = remaining
            carried_forward = Decimal("0")
        else:
            payout = Decimal("0")
            carried_forward = -remaining

        return Statement(
            net_sales=_to_cents(net_sales),
            commission=_to_cents(commission),
            clawback=clawback,
            payout=_to_cents(payout),
            carried_forward=_to_cents(carried_forward),
        )
