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
    places = _MINOR_UNITS.get(currency.upper(), 2)
    return Decimal(1).scaleb(-places)


def _round(value: Decimal, quantum: Decimal) -> Decimal:
    return value.quantize(quantum, rounding=ROUND_HALF_UP)


def invoice_totals(lines: list[Line], currency: str) -> tuple[Decimal, Decimal, Decimal]:
    """Every unit_price is in `currency`. Return (net, vat, gross)."""
    quantum = _quantum(currency)

    with localcontext() as ctx:
        ctx.prec = 60
        ctx.rounding = ROUND_HALF_UP

        rate_totals: dict[int, Decimal] = {}
        net = Decimal(0)

        for line in lines:
            raw = (
                Decimal(line.qty)
                * Decimal(line.unit_price)
                * (Decimal(100) - Decimal(line.discount_pct))
                / Decimal(100)
            )
            line_net = _round(raw, quantum)
            net += line_net
            rate_totals[line.vat_rate] = rate_totals.get(line.vat_rate, Decimal(0)) + line_net

        vat = Decimal(0)
        for rate, rate_total in rate_totals.items():
            rate_vat = rate_total * Decimal(rate) / Decimal(100)
            vat += _round(rate_vat, quantum)

        net = _round(net, quantum)
        vat = _round(vat, quantum)
        gross = _round(net + vat, quantum)

    return net, vat, gross
