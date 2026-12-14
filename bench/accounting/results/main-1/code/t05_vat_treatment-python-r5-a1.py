from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, ROUND_DOWN

_CENT = Decimal("0.01")

_EU_OTHER = {
    "AT", "BE", "BG", "HR", "CY", "CZ", "DK", "EE", "FI", "FR", "GR", "HU",
    "IE", "IT", "LV", "LT", "LU", "MT", "NL", "PL", "PT", "RO", "SK", "SI",
    "ES", "SE",
}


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


def _q(d: Decimal) -> Decimal:
    return d.quantize(_CENT, rounding=ROUND_HALF_UP)


def vat_invoice(country: str, vat_id: str, lines: list[InvoiceLine], shipping: Decimal) -> VatResult:
    """`country` is the customer's ISO 3166 alpha-2 code. `vat_id` is "" when the customer
    gave none; a non-empty one has already been validated. `shipping` is a net EUR amount
    (possibly 0). Every amount in the result is in EUR."""
    code = (country or "").strip().upper()
    has_vat_id = bool((vat_id or "").strip())

    goods_std = Decimal(0)
    goods_red = Decimal(0)
    for line in lines:
        cat = line.category
        if cat == "standard":
            goods_std += line.net
        elif cat == "reduced":
            goods_red += line.net
        else:
            raise ValueError(f"unknown category: {cat!r}")

    # Split shipping in proportion to goods value
    total_goods = goods_std + goods_red
    if total_goods == 0:
        ship_std, ship_red = shipping, Decimal(0)
    else:
        ship_std = (shipping * goods_std / total_goods).quantize(_CENT, rounding=ROUND_DOWN)
        ship_red = (shipping * goods_red / total_goods).quantize(_CENT, rounding=ROUND_DOWN)
        leftover = shipping - ship_std - ship_red
        if goods_red > goods_std:
            ship_red += leftover
        else:
            ship_std += leftover

    base_std = goods_std + ship_std
    base_red = goods_red + ship_red
    total_net = _q(base_std + base_red)

    if code == "DE" or (code in _EU_OTHER and not has_vat_id):
        treatment = "GERMAN_VAT"
    elif code in _EU_OTHER:
        treatment = "REVERSE_CHARGE"
    else:
        treatment = "EXPORT"

    zero = Decimal("0.00")
    if treatment == "GERMAN_VAT":
        net_19 = _q(base_std)
        net_7 = _q(base_red)
        vat_19 = _q(base_std * Decimal("0.19"))
        vat_7 = _q(base_red * Decimal("0.07"))
        net_0 = zero
        total_net = net_19 + net_7
    else:
        net_19 = zero
        net_7 = zero
        net_0 = total_net
        vat_19 = zero
        vat_7 = zero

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
