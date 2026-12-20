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
    "AT", "BE", "BG", "HR", "CY", "CZ", "DK", "EE", "FI", "FR", "GR", "EL",
    "HU", "IE", "IT", "LV", "LT", "LU", "MT", "NL", "PL", "PT", "RO", "SK",
    "SI", "ES", "SE",
}

_CENT = Decimal("0.01")


def vat_invoice(country: str, vat_id: str, lines: list[InvoiceLine], shipping: Decimal) -> VatResult:
    """`country` is the customer's ISO 3166 alpha-2 code. `vat_id` is "" when the customer
    gave none; a non-empty one has already been validated. `shipping` is a net EUR amount
    (possibly 0). Every amount in the result is in EUR."""
    with localcontext() as ctx:
        ctx.prec = 50
        code = (country or "").strip().upper()
        has_id = bool((vat_id or "").strip())

        goods_std = Decimal(0)
        goods_red = Decimal(0)
        for ln in lines:
            if ln.category == "standard":
                goods_std += ln.net
            elif ln.category == "reduced":
                goods_red += ln.net
            else:
                raise ValueError(f"unknown category: {ln.category}")

        # Shipping split
        if goods_std != 0 and goods_red != 0 and (goods_std + goods_red) != 0:
            total_goods = goods_std + goods_red
            ship_std = (shipping * goods_std / total_goods).quantize(_CENT, rounding=ROUND_DOWN)
            ship_red = (shipping * goods_red / total_goods).quantize(_CENT, rounding=ROUND_DOWN)
            left = shipping - ship_std - ship_red
            if goods_red > goods_std:
                ship_red += left
            else:
                ship_std += left
        elif goods_red != 0 and goods_std == 0:
            ship_std, ship_red = Decimal(0), shipping
        else:
            ship_std, ship_red = shipping, Decimal(0)

        net_std = goods_std + ship_std
        net_red = goods_red + ship_red
        total_net = net_std + net_red

        if code == "DE":
            treatment = "GERMAN_VAT"
        elif code in _EU_OTHER:
            treatment = "REVERSE_CHARGE" if has_id else "GERMAN_VAT"
        else:
            treatment = "EXPORT"

        if treatment == "GERMAN_VAT":
            vat_19 = (net_std * Decimal("0.19")).quantize(_CENT, rounding=ROUND_HALF_UP)
            vat_7 = (net_red * Decimal("0.07")).quantize(_CENT, rounding=ROUND_HALF_UP)
            n19, n7, n0 = net_std, net_red, Decimal("0.00")
        else:
            vat_19 = Decimal("0.00")
            vat_7 = Decimal("0.00")
            n19, n7, n0 = Decimal("0.00"), Decimal("0.00"), total_net

        total_vat = vat_19 + vat_7
        gross = total_net + total_vat

        return VatResult(
            treatment=treatment,
            net_19=n19,
            net_7=n7,
            net_0=n0,
            vat_19=vat_19,
            vat_7=vat_7,
            net=total_net,
            vat=total_vat,
            gross=gross,
        )
