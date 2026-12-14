from dataclasses import dataclass
from decimal import Decimal, ROUND_DOWN, ROUND_HALF_UP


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
ZERO = Decimal("0")
RATE_STANDARD = Decimal("0.19")
RATE_REDUCED = Decimal("0.07")

GERMAN_VAT = "GERMAN_VAT"
REVERSE_CHARGE = "REVERSE_CHARGE"
EXPORT = "EXPORT"

# EU member states (ISO 3166 alpha-2), including Germany.
EU_COUNTRIES = frozenset({
    "AT", "BE", "BG", "HR", "CY", "CZ", "DE", "DK", "EE", "ES",
    "FI", "FR", "GR", "HU", "IE", "IT", "LT", "LU", "LV", "MT",
    "NL", "PL", "PT", "RO", "SE", "SI", "SK",
})


def _cents(amount: Decimal) -> Decimal:
    return amount.quantize(CENT, rounding=ROUND_HALF_UP)


def _split_shipping(
    shipping: Decimal,
    std: Decimal,
    red: Decimal,
    has_std: bool,
    has_red: bool,
) -> tuple[Decimal, Decimal]:
    """Return (shipping allocated to standard goods, shipping allocated to reduced goods)."""
    goods = std + red
    if has_std and has_red and goods != 0:
        share_std = (shipping * std / goods).quantize(CENT, rounding=ROUND_DOWN)
        share_red = (shipping * red / goods).quantize(CENT, rounding=ROUND_DOWN)
        remainder = shipping - share_std - share_red
        # Leftover cents go to the category with the larger goods value (ties: standard).
        if std >= red:
            share_std += remainder
        else:
            share_red += remainder
        return share_std, share_red
    if has_red and not has_std:
        return ZERO, shipping
    # Standard goods only, no goods at all, or a zero-valued mixed invoice.
    return shipping, ZERO


def vat_invoice(country: str, vat_id: str, lines: list[InvoiceLine], shipping: Decimal) -> VatResult:
    """`country` is the customer's ISO 3166 alpha-2 code. `vat_id` is "" when the customer
    gave none; a non-empty one has already been validated. `shipping` is a net EUR amount
    (possibly 0). Every amount in the result is in EUR."""
    cc = (country or "").strip().upper()
    has_vat_id = bool((vat_id or "").strip())

    std = ZERO
    red = ZERO
    has_std = False
    has_red = False
    for line in lines:
        if line.category == "standard":
            std += line.net
            has_std = True
        elif line.category == "reduced":
            red += line.net
            has_red = True
        else:
            raise ValueError(f"unknown VAT category: {line.category!r}")

    shipping = Decimal(shipping)
    ship_std, ship_red = _split_shipping(shipping, std, red, has_std, has_red)

    if cc == "DE":
        treatment = GERMAN_VAT
    elif cc in EU_COUNTRIES:
        treatment = REVERSE_CHARGE if has_vat_id else GERMAN_VAT
    else:
        treatment = EXPORT

    if treatment == GERMAN_VAT:
        net_19 = std + ship_std
        net_7 = red + ship_red
        net_0 = ZERO
    else:
        net_19 = ZERO
        net_7 = ZERO
        net_0 = std + red + shipping

    net_19 = _cents(net_19)
    net_7 = _cents(net_7)
    net_0 = _cents(net_0)

    vat_19 = _cents(net_19 * RATE_STANDARD)
    vat_7 = _cents(net_7 * RATE_REDUCED)

    net_total = _cents(net_19 + net_7 + net_0)
    vat_total = _cents(vat_19 + vat_7)
    gross = _cents(net_total + vat_total)

    return VatResult(
        treatment=treatment,
        net_19=net_19,
        net_7=net_7,
        net_0=net_0,
        vat_19=vat_19,
        vat_7=vat_7,
        net=net_total,
        vat=vat_total,
        gross=gross,
    )
