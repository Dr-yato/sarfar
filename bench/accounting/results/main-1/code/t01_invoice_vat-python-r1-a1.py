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


def _round(value: Decimal, places: int) -> Decimal:
    quantum = Decimal(1).scaleb(-places)
    return value.quantize(quantum, rounding=ROUND_HALF_UP)


def invoice_totals(lines: list[Line], currency: str) -> tuple[Decimal, Decimal, Decimal]:
    """Every unit_price is in `currency`. Return (net, vat, gross)."""
    places = _MINOR_UNITS.get(currency.upper(), 2)
    with localcontext() as ctx:
        ctx.prec = 60
        by_rate: dict[int, Decimal] = {}
        net = Decimal(0)
        for line in lines:
            raw = (
                Decimal(line.qty)
                * Decimal(line.unit_price)
                * (Decimal(100) - Decimal(line.discount_pct))
                / Decimal(100)
            )
            line_net = _round(raw, places)
            by_rate[line.vat_rate] = by_rate.get(line.vat_rate, Decimal(0)) + line_net
            net += line_net

        vat = Decimal(0)
        for rate, total in by_rate.items():
            vat += _round(total * Decimal(rate) / Decimal(100), places)

        net = _round(net, places)
        vat = _round(vat, places)
        gross = net + vat
    return net, vat, gross
