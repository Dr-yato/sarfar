from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class CostShare:
    code: str
    percent: Decimal
    vat_exempt: bool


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


def _parts(total: Decimal, key: list[CostShare]) -> list[Decimal]:
    parts = [(total * s.percent / 100).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP) for s in key]
    top = max(range(len(key)), key=lambda i: (key[i].percent, -i))
    parts[top] += total - sum(parts)
    return parts


def split_invoice(net: Decimal, vat: Decimal, key: list[CostShare]) -> CostSplit:
    if sum((s.percent for s in key), Decimal(0)) != 100:
        raise ValueError("key does not add up to 100%")
    nets, vats = _parts(net, key), _parts(vat, key)
    bookings, recoverable = [], Decimal("0.00")
    for s, n, v in zip(key, nets, vats):
        if s.vat_exempt:
            bookings.append(Booking(s.code, n, v, n + v))
        else:
            bookings.append(Booking(s.code, n, v, n))
            recoverable += v
    return CostSplit(bookings, recoverable)
