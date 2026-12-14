from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class Line:
    qty: int
    unit_price: Decimal
    discount_pct: Decimal
    vat_rate: int


_MINOR_UNITS = {
    "EUR": 2,
    "USD": 2,
    "GBP": 2,
    "JPY": 0,
    "KWD": 3,
}


def _quantum(currency: str) -> Decimal:
    places = _MINOR_UNITS.get(currency.upper() if isinstance(currency, str) else currency, 2)
    return Decimal(1).scaleb(-places)


def invoice_totals(lines: list[Line], currency: str) -> tuple[Decimal, Decimal, Decimal]:
    """Every unit_price is in `currency`. Return (net, vat, gross)."""
    q = _quantum(currency)
    with localcontext() as ctx:
        ctx.prec = 60
        by_rate: dict[int, Decimal] = {}
        net = Decimal(0).quantize(q)
        for ln in lines:
            discount = Decimal(ln.discount_pct)
            raw = Decimal(ln.qty) * Decimal(ln.unit_price) * (Decimal(100) - discount) / Decimal(100)
            line_net = raw.quantize(q, rounding=ROUND_HALF_UP)
            by_rate[ln.vat_rate] = by_rate.get(ln.vat_rate, Decimal(0).quantize(q)) + line_net
            net += line_net
        vat = Decimal(0).quantize(q)
        for rate, total in by_rate.items():
            v = (total * Decimal(rate) / Decimal(100)).quantize(q, rounding=ROUND_HALF_UP)
            vat += v
        gross = net + vat
    return net, vat, gross
