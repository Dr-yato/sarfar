from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class Line:
    qty: int
    unit_price: Decimal
    discount_pct: Decimal
    vat_rate: int


_MINOR_UNIT_PLACES = {
    "EUR": 2,
    "USD": 2,
    "GBP": 2,
    "JPY": 0,
    "KWD": 3,
}


def _quantum(currency: str) -> Decimal:
    try:
        places = _MINOR_UNIT_PLACES[currency]
    except KeyError:
        raise ValueError(f"unsupported currency: {currency}") from None
    return Decimal(1).scaleb(-places)


def _round(amount: Decimal, quantum: Decimal) -> Decimal:
    # ROUND_HALF_UP in decimal rounds ties away from zero.
    return amount.quantize(quantum, rounding=ROUND_HALF_UP)


def invoice_totals(lines: list[Line], currency: str) -> tuple[Decimal, Decimal, Decimal]:
    """Every unit_price is in `currency`. Return (net, vat, gross)."""
    q = _quantum(currency)
    hundred = Decimal(100)

    with localcontext() as ctx:
        ctx.prec = 60

        net = Decimal(0)
        totals_by_rate: dict[int, Decimal] = {}

        for line in lines:
            raw = (
                Decimal(line.qty)
                * Decimal(line.unit_price)
                * (hundred - Decimal(line.discount_pct))
                / hundred
            )
            line_net = _round(raw, q)
            net += line_net
            rate = int(line.vat_rate)
            totals_by_rate[rate] = totals_by_rate.get(rate, Decimal(0)) + line_net

        vat = Decimal(0)
        for rate, rate_total in totals_by_rate.items():
            rate_vat = rate_total * Decimal(rate) / hundred
            vat += _round(rate_vat, q)

        net = _round(net, q)
        vat = _round(vat, q)
        gross = _round(net + vat, q)

    return net, vat, gross
