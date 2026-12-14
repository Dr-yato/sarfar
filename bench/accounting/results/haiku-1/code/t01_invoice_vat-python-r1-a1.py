from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class Line:
    qty: int
    unit_price: Decimal
    discount_pct: Decimal
    vat_rate: int


_ZERO_DECIMAL = {"JPY", "KRW", "ISK", "CLP", "VND", "UGX", "XAF", "XOF", "PYG"}
_THREE_DECIMAL = {"KWD", "BHD", "JOD", "OMR", "TND", "IQD", "LYD"}


def _minor_units(currency: str) -> int:
    code = currency.upper()
    if code in _ZERO_DECIMAL:
        return 0
    if code in _THREE_DECIMAL:
        return 3
    return 2


def _quantum(currency: str) -> Decimal:
    return Decimal(1).scaleb(-_minor_units(currency))


def _round_money(value: Decimal, quantum: Decimal) -> Decimal:
    return value.quantize(quantum, rounding=ROUND_HALF_UP)


def invoice_totals(lines: list[Line], currency: str) -> tuple[Decimal, Decimal, Decimal]:
    """Every unit_price is in `currency`. Return (net, vat, gross)."""
    quantum = _quantum(currency)

    with localcontext() as ctx:
        ctx.prec = 100
        ctx.rounding = ROUND_HALF_UP

        hundred = Decimal(100)
        rate_totals: dict[int, Decimal] = {}
        net_total = Decimal(0)

        for line in lines:
            raw = (
                Decimal(line.unit_price)
                * Decimal(line.qty)
                * (hundred - Decimal(line.discount_pct))
                / hundred
            )
            line_net = _round_money(raw, quantum)
            net_total += line_net
            rate_totals[line.vat_rate] = rate_totals.get(line.vat_rate, Decimal(0)) + line_net

        vat_total = Decimal(0)
        for rate, rate_total in rate_totals.items():
            rate_vat = rate_total * Decimal(rate) / hundred
            vat_total += _round_money(rate_vat, quantum)

        net_total = _round_money(net_total, quantum)
        vat_total = _round_money(vat_total, quantum)
        gross_total = _round_money(net_total + vat_total, quantum)

    return net_total, vat_total, gross_total
