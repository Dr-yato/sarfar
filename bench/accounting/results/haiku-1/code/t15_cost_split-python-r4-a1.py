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


def _clean(x: Decimal) -> Decimal:
    # Turns a negative zero such as -0.00 into 0.00.
    return x + Decimal("0")


def _split_amount(amount: Decimal, percents: list[Decimal]) -> list[Decimal]:
    """Split `amount` by `percents` (which sum to 100), rounding each part
    commercially to the cent. The rounding difference goes to the cost centre
    with the largest percentage (first one in the key on a tie)."""
    with localcontext() as ctx:
        ctx.prec = 50
        parts = [
            (amount * p / _HUNDRED).quantize(_CENT, rounding=ROUND_HALF_UP)
            for p in percents
        ]
        difference = amount - sum(parts, Decimal("0"))
        # max() returns the first maximal element, so ties go to the first in the key.
        largest = max(range(len(percents)), key=lambda i: percents[i])
        parts[largest] = parts[largest] + difference
    return [_clean(x) for x in parts]


def split_invoice(net: Decimal, vat: Decimal, key: list[CostShare]) -> CostSplit:
    """`net` and `vat` are the invoice's amounts in EUR, negative on a credit note.
    Every amount in the result is in EUR. Raise ValueError for an error."""
    if not key:
        raise ValueError("cost key is empty")

    percents = [share.percent for share in key]
    total_percent = sum(percents, Decimal("0"))
    if total_percent != _HUNDRED:
        raise ValueError(
            f"cost key percentages add up to {total_percent}, not 100"
        )

    net_parts = _split_amount(net, percents)
    vat_parts = _split_amount(vat, percents)

    bookings: list[Booking] = []
    recoverable = Decimal("0")
    for share, n, v in zip(key, net_parts, vat_parts):
        if share.vat_exempt:
            cost = n + v
        else:
            cost = n
            recoverable += v
        bookings.append(Booking(share.code, n, v, _clean(cost)))

    return CostSplit(bookings, _clean(recoverable))
