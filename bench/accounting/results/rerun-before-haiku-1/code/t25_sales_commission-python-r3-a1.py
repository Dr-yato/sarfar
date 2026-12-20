from dataclasses import dataclass
from decimal import Decimal
from decimal import ROUND_HALF_UP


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


_ZERO = Decimal("0")
_ZERO_CENTS = Decimal("0.00")
_CENT = Decimal("0.01")
_CAP = Decimal("12000.00")
_BAND1_LIMIT = Decimal("100000.00")
_BAND2_LIMIT = Decimal("250000.00")
_RATE1 = Decimal("0.02")
_RATE2 = Decimal("0.035")
_RATE3 = Decimal("0.05")


def _commission(net: Decimal) -> Decimal:
    """Banded commission on net sales, rounded to the cent and capped per quarter."""
    if net <= _ZERO:
        return _ZERO_CENTS
    band1 = min(net, _BAND1_LIMIT)
    band2 = min(max(net - _BAND1_LIMIT, _ZERO), _BAND2_LIMIT - _BAND1_LIMIT)
    band3 = max(net - _BAND2_LIMIT, _ZERO)
    raw = band1 * _RATE1 + band2 * _RATE2 + band3 * _RATE3
    rounded = raw.quantize(_CENT, rounding=ROUND_HALF_UP)
    return min(rounded, _CAP)


def commission_statement(quarter: str, sales: list[Decimal], returns: list[SalesReturn],
                         earlier_sales: dict[str, Decimal], brought_forward: Decimal) -> Statement:
    """`quarter` is the statement's quarter, e.g. "2025-Q3". `sales` are the net amounts of the
    quarter's invoices. `earlier_sales` gives, for each earlier quarter that has returns, the net
    sales its commission was last worked out on. `brought_forward` is the shortfall from the last
    statement, 0 or positive. All amounts are in EUR. Returns are never more than the sales of
    their quarter."""
    current_returns = sum((r.amount for r in returns if r.sold_in == quarter), _ZERO)
    net_sales = sum(sales, _ZERO) - current_returns
    commission = _commission(net_sales)

    # Total returned per earlier quarter.
    returned_by_quarter: dict[str, Decimal] = {}
    for r in returns:
        if r.sold_in == quarter:
            continue
        returned_by_quarter[r.sold_in] = returned_by_quarter.get(r.sold_in, _ZERO) + r.amount

    clawback = _ZERO_CENTS
    for earlier_quarter, returned in returned_by_quarter.items():
        if earlier_quarter not in earlier_sales:
            raise ValueError(f"no earlier sales recorded for {earlier_quarter}")
        original = earlier_sales[earlier_quarter]
        paid = _commission(original)
        recalculated = _commission(original - returned)
        clawback += paid - recalculated

    available = commission - clawback - brought_forward
    if available >= _ZERO:
        payout = available
        carried_forward = _ZERO_CENTS
    else:
        payout = _ZERO_CENTS
        carried_forward = -available

    return Statement(
        net_sales=net_sales,
        commission=commission,
        clawback=clawback,
        payout=payout,
        carried_forward=carried_forward,
    )
