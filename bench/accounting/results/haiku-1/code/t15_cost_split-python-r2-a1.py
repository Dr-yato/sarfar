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


def _split_amount(amount: Decimal, key: list[CostShare]) -> list[Decimal]:
    """Split one amount by the key's percentages, rounded commercially to the cent.
    The rounding difference goes to the largest percentage (first in key on ties)."""
    parts = [
        (amount * share.percent / _HUNDRED).quantize(_CENT, rounding=ROUND_HALF_UP)
        for share in key
    ]
    difference = amount - sum(parts, Decimal(0))
    if difference != 0:
        index = max(range(len(key)), key=lambda i: (key[i].percent, -i))
        parts[index] += difference
    return parts


def split_invoice(net: Decimal, vat: Decimal, key: list[CostShare]) -> CostSplit:
    """`net` and `vat` are the invoice's amounts in EUR, negative on a credit note.
    Every amount in the result is in EUR. Raise ValueError for an error."""
    if not key:
        raise ValueError("cost key is empty")

    for share in key:
        if share.percent < 0:
            raise ValueError(f"negative percentage for cost centre {share.code}")

    with localcontext() as ctx:
        ctx.prec = 50

        total_percent = sum((share.percent for share in key), Decimal(0))
        if total_percent != _HUNDRED:
            raise ValueError(
                f"cost key percentages add up to {total_percent}, not 100"
            )

        net_parts = _split_amount(net, key)
        vat_parts = _split_amount(vat, key)

        bookings: list[Booking] = []
        recoverable_vat = Decimal(0)

        for share, share_net, share_vat in zip(key, net_parts, vat_parts):
            if share.vat_exempt:
                cost = share_net + share_vat
            else:
                cost = share_net
                recoverable_vat += share_vat
            bookings.append(
                Booking(code=share.code, net=share_net, vat=share_vat, cost=cost)
            )

        return CostSplit(bookings=bookings, recoverable_vat=recoverable_vat)
