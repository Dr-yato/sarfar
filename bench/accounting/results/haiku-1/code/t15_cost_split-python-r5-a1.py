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
_HUNDRED = Decimal(100)


def _split_amount(amount: Decimal, percents: list[Decimal]) -> list[Decimal]:
    """Split `amount` by `percents` (summing to 100), rounding each part
    half-up to the cent. The rounding difference goes to the largest
    percentage (first in the key on a tie)."""
    with localcontext() as ctx:
        ctx.prec = 60
        parts = [
            (amount * p / _HUNDRED).quantize(_CENT, rounding=ROUND_HALF_UP)
            for p in percents
        ]
    # Largest percentage wins; on a tie the earliest entry wins.
    idx = max(range(len(percents)), key=lambda i: (percents[i], -i))
    difference = amount - sum(parts, Decimal(0))
    parts[idx] = parts[idx] + difference
    return parts


def split_invoice(net: Decimal, vat: Decimal, key: list[CostShare]) -> CostSplit:
    """`net` and `vat` are the invoice's amounts in EUR, negative on a credit note.
    Every amount in the result is in EUR. Raise ValueError for an error."""
    if not key:
        raise ValueError("cost key is empty")

    for share in key:
        if share.percent < 0:
            raise ValueError(f"negative percentage for cost centre {share.code}")

    total_percent = sum((share.percent for share in key), Decimal(0))
    if total_percent != _HUNDRED:
        raise ValueError(
            f"cost key percentages add up to {total_percent}, not 100"
        )

    percents = [share.percent for share in key]
    net_parts = _split_amount(net, percents)
    vat_parts = _split_amount(vat, percents)

    bookings: list[Booking] = []
    recoverable_vat = Decimal(0)

    for i, share in enumerate(key):
        net_share = net_parts[i]
        vat_share = vat_parts[i]
        if share.vat_exempt:
            cost = net_share + vat_share
        else:
            cost = net_share
            recoverable_vat += vat_share
        bookings.append(
            Booking(code=share.code, net=net_share, vat=vat_share, cost=cost)
        )

    return CostSplit(bookings=bookings, recoverable_vat=recoverable_vat)
