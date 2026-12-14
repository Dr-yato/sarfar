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


def _check_amount(value: Decimal, name: str) -> Decimal:
    if not isinstance(value, Decimal) or not value.is_finite():
        raise ValueError(f"{name} must be a finite Decimal")
    cents = value.quantize(_CENT, rounding=ROUND_HALF_UP)
    if cents != value:
        raise ValueError(f"{name} must not have more than 2 decimal places")
    return cents


def _split(amount: Decimal, key: list[CostShare], largest: int) -> list[Decimal]:
    with localcontext() as ctx:
        ctx.prec = 60
        parts = [
            (amount * s.percent / Decimal(100)).quantize(_CENT, rounding=ROUND_HALF_UP)
            for s in key
        ]
        diff = amount - sum(parts, Decimal(0))
        parts[largest] = parts[largest] + diff
    return parts


def split_invoice(net: Decimal, vat: Decimal, key: list[CostShare]) -> CostSplit:
    """`net` and `vat` are the invoice's amounts in EUR, negative on a credit note.
    Every amount in the result is in EUR. Raise ValueError for an error."""
    net = _check_amount(net, "net")
    vat = _check_amount(vat, "vat")
    if not key:
        raise ValueError("key must not be empty")
    for s in key:
        if not isinstance(s.percent, Decimal) or not s.percent.is_finite():
            raise ValueError("percent must be a finite Decimal")
        if s.percent < 0:
            raise ValueError("percent must not be negative")
    with localcontext() as ctx:
        ctx.prec = 60
        total = sum((s.percent for s in key), Decimal(0))
    if total != Decimal(100):
        raise ValueError("key percentages must add up to exactly 100")

    largest = 0
    for i, s in enumerate(key):
        if s.percent > key[largest].percent:
            largest = i

    nets = _split(net, key, largest)
    vats = _split(vat, key, largest)

    bookings: list[Booking] = []
    recoverable = Decimal("0.00")
    for s, n, v in zip(key, nets, vats):
        if s.vat_exempt:
            cost = n + v
        else:
            cost = n
            recoverable += v
        bookings.append(Booking(code=s.code, net=n, vat=v, cost=cost))
    return CostSplit(bookings=bookings, recoverable_vat=recoverable)
