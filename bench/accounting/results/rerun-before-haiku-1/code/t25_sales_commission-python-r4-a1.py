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
_ZERO = Decimal("0.00")
_CAP = Decimal("12000.00")
_BAND1_LIMIT = Decimal("100000.00")
_BAND2_LIMIT = Decimal("250000.00")
_RATE1 = Decimal("0.02")
_RATE2 = Decimal("0.035")
_RATE3 = Decimal("0.05")


def _commission(net: Decimal) -> Decimal:
    """Commission on a quarter's net sales under the banded plan, capped and rounded to the cent."""
    if net <= 0:
        return _ZERO
    with localcontext() as ctx:
        ctx.prec = 50
        band1 = min(net, _BAND1_LIMIT)
        band2 = min(max(net - _BAND1_LIMIT, _ZERO), _BAND2_LIMIT - _BAND1_LIMIT)
        band3 = max(net - _BAND2_LIMIT, _ZERO)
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

        gross_sales = sum(sales, _ZERO)

        same_quarter_returns = _ZERO
        earlier_returns: dict[str, Decimal] = {}
        for ret in returns:
            if ret.sold_in == quarter:
                same_quarter_returns += ret.amount
            else:
                earlier_returns[ret.sold_in] = earlier_returns.get(ret.sold_in, _ZERO) + ret.amount

        net_sales = gross_sales - same_quarter_returns
        commission = _commission(net_sales)

        clawback = _ZERO
        for sold_in, returned in earlier_returns.items():
            if sold_in not in earlier_sales:
                raise ValueError(f"no earlier sales figure given for quarter {sold_in}")
            paid_basis = earlier_sales[sold_in]
            paid = _commission(paid_basis)
            recalculated = _commission(paid_basis - returned)
            clawback += paid - recalculated

        clawback = clawback.quantize(_CENT, rounding=ROUND_HALF_UP)

        deductions = brought_forward + clawback
        remaining = commission - deductions

        if remaining >= 0:
            payout = remaining.quantize(_CENT, rounding=ROUND_HALF_UP)
            carried = _ZERO
        else:
            payout = _ZERO
            carried = (-remaining).quantize(_CENT, rounding=ROUND_HALF_UP)

        return Statement(
            net_sales=net_sales.quantize(_CENT, rounding=ROUND_HALF_UP),
            commission=commission,
            clawback=clawback,
            payout=payout,
            carried_forward=carried,
        )
