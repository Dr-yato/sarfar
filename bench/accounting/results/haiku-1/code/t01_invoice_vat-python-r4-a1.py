from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


_MINOR_UNITS = {
    "EUR": 2,
    "USD": 2,
    "GBP": 2,
    "JPY": 0,
    "KWD": 3,
}


def _quantum(currency: str) -> Decimal:
    places = _MINOR_UNITS.get(currency, 2)
    return Decimal(1).scaleb(-places)


def _round_money(amount: Decimal, currency: str) -> Decimal:
    return amount.quantize(_quantum(currency), rounding=ROUND_HALF_UP)


@dataclass
class Line:
    qty: int
    unit_price: Decimal
    discount_pct: Decimal
    vat_rate: int


def invoice_totals(lines: list[Line], currency: str) -> tuple[Decimal, Decimal, Decimal]:
    """Every unit_price is in `currency`. Return (net, vat, gross)."""
    with localcontext() as ctx:
        ctx.prec = 60

        line_nets_by_rate: dict[int, Decimal] = {}
        net_total = Decimal(0)

        for line in lines:
            raw = (
                Decimal(line.qty)
                * Decimal(line.unit_price)
                * (Decimal(100) - Decimal(line.discount_pct))
                / Decimal(100)
            )
            line_net = _round_money(raw, currency)
            net_total += line_net
            line_nets_by_rate[line.vat_rate] = (
                line_nets_by_rate.get(line.vat_rate, Decimal(0)) + line_net
            )

        vat_total = Decimal(0)
        for rate, rate_net in line_nets_by_rate.items():
            rate_vat = _round_money(rate_net * Decimal(rate) / Decimal(100), currency)
            vat_total += rate_vat

        net_total = _round_money(net_total, currency)
        vat_total = _round_money(vat_total, currency)
        gross_total = _round_money(net_total + vat_total, currency)

        return net_total, vat_total, gross_total
