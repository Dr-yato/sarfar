from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class Line:
    qty: int
    unit_price: Decimal
    discount_pct: Decimal
    vat_rate: int


_MINOR_UNITS = {"EUR": 2, "USD": 2, "JPY": 0}


def _round(value: Decimal, places: int) -> Decimal:
    return value.quantize(Decimal(1).scaleb(-places), rounding=ROUND_HALF_UP)


def invoice_totals(lines: list[Line], currency: str) -> tuple[Decimal, Decimal, Decimal]:
    """Every unit_price is in `currency`. Return (net, vat, gross)."""
    places = _MINOR_UNITS.get(currency.upper(), 2)
    hundred = Decimal(100)
    zero = _round(Decimal(0), places)

    with localcontext() as ctx:
        ctx.prec = 100
        by_rate: dict[int, Decimal] = {}
        net = zero
        for ln in lines:
            raw = (
                Decimal(ln.qty)
                * Decimal(ln.unit_price)
                * (hundred - Decimal(ln.discount_pct))
                / hundred
            )
            line_net = _round(raw, places)
            net += line_net
            by_rate[ln.vat_rate] = by_rate.get(ln.vat_rate, zero) + line_net

        vat = zero
        for rate, total in by_rate.items():
            vat += _round(total * Decimal(rate) / hundred, places)

        gross = net + vat
    return net, vat, gross
