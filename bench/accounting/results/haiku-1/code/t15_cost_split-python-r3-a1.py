from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class CostShare:
    code: str
    percent: Decimal   # e.g. 33.33
    vat_exempt: bool   # True for the training academy's cost centres


@dataclass
class Booking:
    code: str
    net: Decimal
    vat: Decimal
    cost: Decimal


@dataclass
class CostSplit:
    bookings: list[Booking]
    recoverable_vat: Decimal


_CENT = Decimal("0.01")
_HUNDRED = Decimal("100")
_ZERO = Decimal("0.00")


def _split_amount(amount: Decimal, percents: list[Decimal]) -> list[Decimal]:
    """Split `amount` by `percents`, rounding each part to the cent (half up).
    The rounding difference goes to the largest percentage (first in key on ties)."""
    with localcontext() as ctx:
        ctx.prec = 60
        parts = [
            (amount * p / _HUNDRED).quantize(_CENT, rounding=ROUND_HALF_UP)
            for p in percents
        ]
        diff = amount - sum(parts, _ZERO)
        big = max(range(len(percents)), key=lambda i: (percents[i], -i))
        parts[big] = parts[big] + diff
    # Normalise negative zeros so credit notes do not show "-0.00".
    return [x + _ZERO for x in parts]


def split_invoice(net: Decimal, vat: Decimal, key: list[CostShare]) -> CostSplit:
    """`net` and `vat` are the invoice's amounts in EUR, negative on a credit note.
    Every amount in the result is in EUR. Raise ValueError for an error."""
    if not key:
        raise ValueError("cost key is empty")

    percents: list[Decimal] = []
    for share in key:
        p = Decimal(str(share.percent))
        if p < 0:
            raise ValueError(f"negative percentage for cost centre {share.code}")
        percents.append(p)

    if sum(percents, Decimal(0)) != _HUNDRED:
        raise ValueError("cost key percentages must add up to exactly 100")

    net_shares = _split_amount(net, percents)
    vat_shares = _split_amount(vat, percents)

    bookings: list[Booking] = []
    recoverable_vat = _ZERO
    for share, n, v in zip(key, net_shares, vat_shares):
        if share.vat_exempt:
            cost = n + v
        else:
            cost = n
            recoverable_vat += v
        bookings.append(Booking(code=share.code, net=n, vat=v, cost=cost + _ZERO))

    return CostSplit(bookings=bookings, recoverable_vat=recoverable_vat + _ZERO)
