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


def _split_shipping(std: Decimal, red: Decimal, shipping: Decimal):
    if shipping == 0:
        return Decimal("0.00"), Decimal("0.00")
    total = std + red
    if red == 0 or total == 0:
        return shipping, Decimal("0.00")
    if std == 0:
        return Decimal("0.00"), shipping
    with localcontext() as ctx:
        ctx.prec = 60
        s = (shipping * std / total).quantize(_CENT, rounding=ROUND_DOWN)
        r = (shipping * red / total).quantize(_CENT, rounding=ROUND_DOWN)
    left = shipping - s - r
    if red > std:
        r += left
    else:
        s += left
    return s, r


def vat_invoice(country: str, vat_id: str, lines: list[InvoiceLine], shipping: Decimal) -> VatResult:
    """`country` is the customer's ISO 3166 alpha-2 code. `vat_id` is "" when the customer
    gave none; a non-empty one has already been validated. `shipping` is a net EUR amount
    (possibly 0). Every amount in the result is in EUR."""
    cc = (country or "").strip().upper()
    has_id = bool((vat_id or "").strip())

    std = Decimal("0")
    red = Decimal("0")
    for ln in lines:
        if ln.category == "standard":
            std += ln.net
        elif ln.category == "reduced":
            red += ln.net
        else:
            raise ValueError(f"unknown category: {ln.category}")

    s_ship, r_ship = _split_shipping(std, red, shipping)
    n19 = (std + s_ship).quantize(_CENT, rounding=ROUND_HALF_UP)
    n7 = (red + r_ship).quantize(_CENT, rounding=ROUND_HALF_UP)
    zero = Decimal("0.00")

    if cc == "DE" or (cc in _EU_OTHER and not has_id):
        treatment = "GERMAN_VAT"
    elif cc in _EU_OTHER:
        treatment = "REVERSE_CHARGE"
    else:
        treatment = "EXPORT"

    if treatment == "GERMAN_VAT":
        v19 = (n19 * Decimal("0.19")).quantize(_CENT, rounding=ROUND_HALF_UP)
        v7 = (n7 * Decimal("0.07")).quantize(_CENT, rounding=ROUND_HALF_UP)
        net = n19 + n7
        vat = v19 + v7
        return VatResult(treatment, n19, n7, zero, v19, v7, net, vat, net + vat)

    net = n19 + n7
    return VatResult(treatment, zero, zero, net, zero, zero, net, zero, net)
