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


def _validate_key(key: list[CostShare]) -> None:
    if not key:
        raise ValueError("cost key is empty")
    for share in key:
        if share.percent < 0:
            raise ValueError(f"negative percentage for cost centre {share.code}")
    total = sum((share.percent for share in key), Decimal(0))
    if total != _HUNDRED:
        raise ValueError(f"cost key percentages add up to {total}, not 100")


def _split_amount(amount: Decimal, key: list[CostShare]) -> list[Decimal]:
    with localcontext() as ctx:
        ctx.prec = 50
        raw = [amount * share.percent / _HUNDRED for share in key]
    parts = [r.quantize(_CENT, rounding=ROUND_HALF_UP) for r in raw]

    # Put the rounding difference on the largest share (first one in key order on ties).
    largest = 0
    for i, share in enumerate(key):
        if share.percent > key[largest].percent:
            largest = i
    difference = amount - sum(parts, Decimal(0))
    parts[largest] += difference
    return parts


def split_invoice(net: Decimal, vat: Decimal, key: list[CostShare]) -> CostSplit:
    """`net` and `vat` are the invoice's amounts in EUR, negative on a credit note.
    Every amount in the result is in EUR. Raise ValueError for an error."""
    _validate_key(key)

    net_parts = _split_amount(net, key)
    vat_parts = _split_amount(vat, key)

    bookings: list[Booking] = []
    recoverable_vat = Decimal(0)
    for share, net_part, vat_part in zip(key, net_parts, vat_parts):
        if share.vat_exempt:
            cost = net_part + vat_part
        else:
            cost = net_part
            recoverable_vat += vat_part
        bookings.append(
            Booking(code=share.code, net=net_part, vat=vat_part, cost=cost)
        )

    return CostSplit(bookings=bookings, recoverable_vat=recoverable_vat)
