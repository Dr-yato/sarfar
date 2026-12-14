from collections import defaultdict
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
    digits = _MINOR_UNITS.get(currency, 2)
    return Decimal(1).scaleb(-digits)


def _round(value: Decimal, currency: str) -> Decimal:
    return value.quantize(_quantum(currency), rounding=ROUND_HALF_UP)


def _line_net(line: Line, currency: str) -> Decimal:
    with localcontext() as ctx:
        ctx.prec = 200
        raw = (
            Decimal(line.qty)
            * Decimal(line.unit_price)
            * (Decimal(100) - Decimal(line.discount_pct))
            / Decimal(100)
        )
        return _round(raw, currency)


def invoice_totals(lines: list[Line], currency: str) -> tuple[Decimal, Decimal, Decimal]:
    """Every unit_price is in `currency`. Return (net, vat, gross)."""
    with localcontext() as ctx:
        ctx.prec = 200

        rate_totals: dict[int, Decimal] = defaultdict(lambda: Decimal(0))
        net_total = Decimal(0)

        for line in lines:
            net = _line_net(line, currency)
            net_total += net
            rate_totals[line.vat_rate] += net

        vat_total = Decimal(0)
        for rate, rate_total in rate_totals.items():
            rate_vat = _round(rate_total * Decimal(rate) / Decimal(100), currency)
            vat_total += rate_vat

        net_result = _round(net_total, currency)
        vat_result = _round(vat_total, currency)
        gross_result = _round(net_result + vat_result, currency)

        return net_result, vat_result, gross_result
