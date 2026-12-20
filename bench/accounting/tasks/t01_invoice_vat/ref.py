from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class Line:
    qty: int
    unit_price: Decimal
    discount_pct: Decimal
    vat_rate: int


PLACES = {"EUR": 2, "USD": 2, "JPY": 0}


def _round(x: Decimal, currency: str) -> Decimal:
    return x.quantize(Decimal(1).scaleb(-PLACES[currency]), rounding=ROUND_HALF_UP)


def invoice_totals(lines: list[Line], currency: str) -> tuple[Decimal, Decimal, Decimal]:
    by_rate: dict[int, Decimal] = {}
    net = Decimal(0)
    for l in lines:
        n = _round(l.qty * l.unit_price * (100 - l.discount_pct) / 100, currency)
        by_rate[l.vat_rate] = by_rate.get(l.vat_rate, Decimal(0)) + n
        net += n
    vat = sum((_round(t * r / 100, currency) for r, t in by_rate.items()), Decimal(0))
    return net, vat, net + vat
