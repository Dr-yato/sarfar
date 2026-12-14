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


def _check_amount(x: Decimal, name: str) -> Decimal:
    if not isinstance(x, Decimal) or not x.is_finite():
        raise ValueError(f"{name} must be a finite Decimal")
    q = x.quantize(_CENT, rounding=ROUND_HALF_UP)
    if q != x:
        raise ValueError(f"{name} must not have more than 2 decimal places")
    return q


def _split(amount: Decimal, key: list[CostShare], top: int) -> list[Decimal]:
    parts = [
        (amount * s.percent / Decimal(100)).quantize(_CENT, rounding=ROUND_HALF_UP)
        for s in key
    ]
    diff = amount - sum(parts, Decimal(0))
    parts[top] += diff
    return parts


def split_invoice(net: Decimal, vat: Decimal, key: list[CostShare]) -> CostSplit:
    """`net` and `vat` are the invoice's amounts in EUR, negative on a credit note.
    Every amount in the result is in EUR. Raise ValueError for an error."""
    with localcontext() as ctx:
        ctx.prec = 60
        net = _check_amount(net, "net")
        vat = _check_amount(vat, "vat")
        if not key:
            raise ValueError("key is empty")
        codes = set()
        for s in key:
            if not isinstance(s.percent, Decimal) or not s.percent.is_finite():
                raise ValueError("invalid percentage")
            if s.percent < 0:
                raise ValueError("negative percentage")
            if s.code in codes:
                raise ValueError("duplicate cost centre in key")
            codes.add(s.code)
        if sum((s.percent for s in key), Decimal(0)) != Decimal(100):
            raise ValueError("key percentages must add up to 100")

        top = 0
        for i, s in enumerate(key):
            if s.percent > key[top].percent:
                top = i

        nets = _split(net, key, top)
        vats = _split(vat, key, top)

        bookings = []
        recoverable = Decimal("0.00")
        for s, n, v in zip(key, nets, vats):
            if s.vat_exempt:
                cost = n + v
            else:
                cost = n
                recoverable += v
            bookings.append(Booking(code=s.code, net=n, vat=v, cost=cost))
        return CostSplit(bookings=bookings, recoverable_vat=recoverable)
