from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP
from fractions import Fraction
import math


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
    "AT", "BE", "BG", "HR", "CY", "CZ", "DK", "EE", "FI", "FR", "GR", "EL",
    "HU", "IE", "IT", "LV", "LT", "LU", "MT", "NL", "PL", "PT", "RO", "SK",
    "SI", "ES", "SE",
}

_CENT = Decimal("0.01")


def _q(d: Decimal) -> Decimal:
    return d.quantize(_CENT, rounding=ROUND_HALF_UP)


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
        if ln.category.strip().lower() == "reduced":
            goods_red += ln.net
        else:
            goods_std += ln.net

    # Split shipping
    if goods_red == 0 and goods_std == 0:
        ship_std, ship_red = shipping, Decimal(0)
    elif goods_red == 0:
        ship_std, ship_red = shipping, Decimal(0)
    elif goods_std == 0:
        ship_std, ship_red = Decimal(0), shipping
    else:
        total = Fraction(goods_std) + Fraction(goods_red)
        ship_f = Fraction(shipping)

        def floor_cent(x: Fraction) -> Decimal:
            cents = math.floor(x * 100)
            return Decimal(cents) / Decimal(100)

        ship_std = floor_cent(ship_f * Fraction(goods_std) / total)
        ship_red = floor_cent(ship_f * Fraction(goods_red) / total)
        left = shipping - ship_std - ship_red
        if goods_std >= goods_red:
            ship_std += left
        else:
            ship_red += left

    std_total = _q(goods_std + ship_std)
    red_total = _q(goods_red + ship_red)
    total_net = std_total + red_total

    zero = Decimal("0.00")
    if treatment == "GERMAN_VAT":
        net_19, net_7, net_0 = std_total, red_total, zero
        vat_19 = _q(net_19 * Decimal("0.19"))
        vat_7 = _q(net_7 * Decimal("0.07"))
    else:
        net_19, net_7, net_0 = zero, zero, total_net
        vat_19, vat_7 = zero, zero

    vat = vat_19 + vat_7
    return VatResult(
        treatment=treatment,
        net_19=net_19,
        net_7=net_7,
        net_0=net_0,
        vat_19=vat_19,
        vat_7=vat_7,
        net=total_net,
        vat=vat,
        gross=total_net + vat,
    )
