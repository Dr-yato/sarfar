from dataclasses import dataclass
from decimal import Decimal, ROUND_DOWN, ROUND_HALF_UP, localcontext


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


CENT = Decimal("0.01")
RATE_STANDARD = Decimal("0.19")
RATE_REDUCED = Decimal("0.07")
ZERO = Decimal("0.00")

GERMAN_VAT = "GERMAN_VAT"
REVERSE_CHARGE = "REVERSE_CHARGE"
EXPORT = "EXPORT"

EU_COUNTRIES = frozenset({
    "AT", "BE", "BG", "HR", "CY", "CZ", "DK", "EE", "DE", "FI", "FR",
    "GR", "HU", "IE", "IT", "LV", "LT", "LU", "MT", "NL", "PL", "PT",
    "RO", "SK", "SI", "ES", "SE",
})


def _split_shipping(shipping: Decimal, standard: Decimal, reduced: Decimal) -> tuple[Decimal, Decimal]:
    """Split shipping between standard and reduced goods by net goods value.

    Each part is rounded down to the cent; any leftover cent goes to the part
    with the larger goods value (ties go to the standard part).
    """
    if shipping == 0:
        return ZERO, ZERO
    # Shipping follows the goods; with no reduced goods, or no goods at all,
    # it is standard-rated.
    if reduced == 0:
        return shipping, ZERO
    if standard == 0:
        return ZERO, shipping

    goods = standard + reduced
    with localcontext() as ctx:
        ctx.prec = 60
        part_std = (shipping * standard / goods).quantize(CENT, rounding=ROUND_DOWN)
        part_red = (shipping * reduced / goods).quantize(CENT, rounding=ROUND_DOWN)
    leftover = shipping - part_std - part_red
    if standard >= reduced:
        part_std += leftover
    else:
        part_red += leftover
    return part_std, part_red


def vat_invoice(country: str, vat_id: str, lines: list[InvoiceLine], shipping: Decimal) -> VatResult:
    """`country` is the customer's ISO 3166 alpha-2 code. `vat_id` is "" when the customer
    gave none; a non-empty one has already been validated. `shipping` is a net EUR amount
    (possibly 0). Every amount in the result is in EUR."""
    code = country.strip().upper()

    if code == "DE":
        treatment = GERMAN_VAT
    elif code in EU_COUNTRIES:
        treatment = REVERSE_CHARGE if vat_id else GERMAN_VAT
    else:
        treatment = EXPORT

    standard = ZERO
    reduced = ZERO
    for line in lines:
        if line.category == "standard":
            standard += line.net
        elif line.category == "reduced":
            reduced += line.net
        else:
            raise ValueError(f"unknown category: {line.category!r}")

    shipping = Decimal(shipping)

    if treatment == GERMAN_VAT:
        ship_std, ship_red = _split_shipping(shipping, standard, reduced)
        net_19 = (standard + ship_std).quantize(CENT, rounding=ROUND_HALF_UP)
        net_7 = (reduced + ship_red).quantize(CENT, rounding=ROUND_HALF_UP)
        net_0 = ZERO
        vat_19 = (net_19 * RATE_STANDARD).quantize(CENT, rounding=ROUND_HALF_UP)
        vat_7 = (net_7 * RATE_REDUCED).quantize(CENT, rounding=ROUND_HALF_UP)
    else:
        net_19 = ZERO
        net_7 = ZERO
        net_0 = (standard + reduced + shipping).quantize(CENT, rounding=ROUND_HALF_UP)
        vat_19 = ZERO
        vat_7 = ZERO

    net = (net_19 + net_7 + net_0).quantize(CENT, rounding=ROUND_HALF_UP)
    vat = (vat_19 + vat_7).quantize(CENT, rounding=ROUND_HALF_UP)
    gross = (net + vat).quantize(CENT, rounding=ROUND_HALF_UP)

    return VatResult(
        treatment=treatment,
        net_19=net_19,
        net_7=net_7,
        net_0=net_0,
        vat_19=vat_19,
        vat_7=vat_7,
        net=net,
        vat=vat,
        gross=gross,
    )
