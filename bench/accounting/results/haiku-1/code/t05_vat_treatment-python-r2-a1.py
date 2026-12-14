from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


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


_EU_COUNTRIES = frozenset({
    "AT", "BE", "BG", "HR", "CY", "CZ", "DK", "EE", "FI", "FR", "DE", "GR",
    "HU", "IE", "IT", "LV", "LT", "LU", "MT", "NL", "PL", "PT", "RO", "SK",
    "SI", "ES", "SE",
})

_CENT = Decimal("0.01")
_STANDARD_RATE = Decimal("0.19")
_REDUCED_RATE = Decimal("0.07")


def _round_cent(amount: Decimal) -> Decimal:
    """Commercial rounding (half away from zero) to the cent."""
    return amount.quantize(_CENT, rounding=ROUND_HALF_UP)


def _to_cents(amount: Decimal) -> int:
    return int((amount * 100).to_integral_value(rounding=ROUND_HALF_UP))


def _from_cents(cents: int) -> Decimal:
    return Decimal(cents).scaleb(-2).quantize(_CENT)


def _split_shipping(shipping: Decimal, std_sum: Decimal, red_sum: Decimal) -> tuple[Decimal, Decimal]:
    """Split shipping between standard and reduced goods in proportion to goods value.
    Each part is rounded down to the cent; leftover cents go to the part with the
    larger goods value (standard on a tie). With no goods value, shipping is standard."""
    ship = _to_cents(shipping)
    s = _to_cents(std_sum)
    r = _to_cents(red_sum)
    total = s + r
    if total == 0:
        return _from_cents(ship), _from_cents(0)
    part_s = ship * s // total
    part_r = ship * r // total
    leftover = ship - part_s - part_r
    if s >= r:
        part_s += leftover
    else:
        part_r += leftover
    return _from_cents(part_s), _from_cents(part_r)


def vat_invoice(country: str, vat_id: str, lines: list[InvoiceLine], shipping: Decimal) -> VatResult:
    """`country` is the customer's ISO 3166 alpha-2 code. `vat_id` is "" when the customer
    gave none; a non-empty one has already been validated. `shipping` is a net EUR amount
    (possibly 0). Every amount in the result is in EUR."""
    country = country.strip().upper()

    std_sum = Decimal("0")
    red_sum = Decimal("0")
    for line in lines:
        if line.category == "standard":
            std_sum += line.net
        elif line.category == "reduced":
            red_sum += line.net
        else:
            raise ValueError(f"unknown category: {line.category!r}")

    if country == "DE":
        treatment = "GERMAN_VAT"
    elif country in _EU_COUNTRIES:
        treatment = "REVERSE_CHARGE" if vat_id else "GERMAN_VAT"
    else:
        treatment = "EXPORT"

    if treatment == "GERMAN_VAT":
        ship_std, ship_red = _split_shipping(shipping, std_sum, red_sum)
        net_19 = _round_cent(std_sum + ship_std)
        net_7 = _round_cent(red_sum + ship_red)
        net_0 = Decimal("0.00")
    else:
        net_19 = Decimal("0.00")
        net_7 = Decimal("0.00")
        net_0 = _round_cent(std_sum + red_sum + shipping)

    vat_19 = _round_cent(net_19 * _STANDARD_RATE)
    vat_7 = _round_cent(net_7 * _REDUCED_RATE)

    net = _round_cent(net_19 + net_7 + net_0)
    vat = _round_cent(vat_19 + vat_7)
    gross = _round_cent(net + vat)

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
