from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, ROUND_DOWN, localcontext


@dataclass
class InvoiceLine:
    net: Decimal      # EUR
    category: str     # "standard" or "reduced"


@dataclass
class VatResult:
    treatment: str
    net_19: Decimal
    net_7: Decimal
    net_0: Decimal
    vat_19: Decimal
    vat_7: Decimal
    net: Decimal
    vat: Decimal
    gross: Decimal


_EU_OTHER = {
    "AT", "BE", "BG", "HR", "CY", "CZ", "DK", "EE", "FI", "FR", "GR", "HU",
    "IE", "IT", "LV", "LT", "LU", "MT", "NL", "PL", "PT", "RO", "SK", "SI",
    "ES", "SE",
}

_CENT = Decimal("0.01")


def _q(d: Decimal, rounding=ROUND_HALF_UP) -> Decimal:
    return d.quantize(_CENT, rounding=rounding)


def vat_invoice(country: str, vat_id: str, lines: list[InvoiceLine], shipping: Decimal) -> VatResult:
    """`country` is the customer's ISO 3166 alpha-2 code. `vat_id` is "" when the customer
    gave none; a non-empty one has already been validated. `shipping` is a net EUR amount
    (possibly 0). Every amount in the result is in EUR."""
    cc = (country or "").strip().upper()
    has_id = bool((vat_id or "").strip())

    if cc == "DE":
        treatment = "GERMAN_VAT"
    elif cc in _EU_OTHER:
        treatment = "REVERSE_CHARGE" if has_id else "GERMAN_VAT"
    else:
        treatment = "EXPORT"

    goods_std = Decimal(0)
    goods_red = Decimal(0)
    for ln in lines:
        cat = ln.category
        if cat == "standard":
            goods_std += ln.net
        elif cat == "reduced":
            goods_red += ln.net
        else:
            raise ValueError(f"unknown category: {cat!r}")

    shipping = Decimal(shipping)
    total_goods = goods_std + goods_red

    if goods_std != 0 and goods_red != 0 and total_goods != 0:
        with localcontext() as ctx:
            ctx.prec = 60
            ship_std = _q(shipping * goods_std / total_goods, ROUND_DOWN)
            ship_red = _q(shipping * goods_red / total_goods, ROUND_DOWN)
        left = shipping - ship_std - ship_red
        if goods_red > goods_std:
            ship_red += left
        else:
            ship_std += left
    elif goods_red != 0 and goods_std == 0:
        ship_std, ship_red = Decimal(0), shipping
    else:
        ship_std, ship_red = shipping, Decimal(0)

    n19 = goods_std + ship_std
    n7 = goods_red + ship_red
    total_net = _q(n19 + n7)

    zero = Decimal("0.00")
    if treatment == "GERMAN_VAT":
        net_19 = _q(n19)
        net_7 = _q(n7)
        net_0 = zero
        vat_19 = _q(net_19 * Decimal("0.19"))
        vat_7 = _q(net_7 * Decimal("0.07"))
    else:
        net_19 = zero
        net_7 = zero
        net_0 = total_net
        vat_19 = zero
        vat_7 = zero

    total_vat = vat_19 + vat_7
    gross = net_19 + net_7 + net_0 + total_vat
    return VatResult(
        treatment=treatment,
        net_19=net_19,
        net_7=net_7,
        net_0=net_0,
        vat_19=vat_19,
        vat_7=vat_7,
        net=net_19 + net_7 + net_0,
        vat=total_vat,
        gross=gross,
    )
