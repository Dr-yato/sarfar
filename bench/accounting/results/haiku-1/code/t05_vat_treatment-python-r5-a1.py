from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP
from typing import Final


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


# EU member states (ISO 3166 alpha-2), excluding Germany which is handled separately.
_EU_MEMBER_STATES: Final[frozenset[str]] = frozenset({
    "AT", "BE", "BG", "HR", "CY", "CZ", "DK", "EE", "FI", "FR", "DE", "GR",
    "HU", "IE", "IT", "LV", "LT", "LU", "MT", "NL", "PL", "PT", "RO", "SK",
    "SI", "ES", "SE",
})

_CENT: Final[Decimal] = Decimal("0.01")
_RATE_STANDARD: Final[Decimal] = Decimal("0.19")
_RATE_REDUCED: Final[Decimal] = Decimal("0.07")

_TREATMENT_GERMAN_VAT: Final[str] = "GERMAN_VAT"
_TREATMENT_REVERSE_CHARGE: Final[str] = "REVERSE_CHARGE"
_TREATMENT_EXPORT: Final[str] = "EXPORT"


def _to_cents(amount: Decimal) -> int:
    """Convert an EUR amount to an integer number of cents (exact integer arithmetic)."""
    return int(Decimal(amount).quantize(_CENT, rounding=ROUND_HALF_UP) * 100)


def _from_cents(cents: int) -> Decimal:
    """Convert an integer number of cents to a Decimal with two decimal places."""
    return Decimal(cents).scaleb(-2)


def _vat_for(net: Decimal, rate: Decimal) -> Decimal:
    """VAT on a net total, rounded commercially to the cent."""
    return (net * rate).quantize(_CENT, rounding=ROUND_HALF_UP)


def _split_shipping(std_c: int, red_c: int, ship_c: int) -> tuple[int, int]:
    """Return (standard share, reduced share) of shipping in cents."""
    if ship_c == 0:
        return 0, 0

    goods_total = std_c + red_c

    # No goods at all: default to the standard rate.
    if goods_total == 0:
        return ship_c, 0

    # Only one rate present: shipping follows it.
    if red_c == 0:
        return ship_c, 0
    if std_c == 0:
        return 0, ship_c

    # Both rates present: split in proportion to goods net value, rounding each part down.
    std_share = ship_c * std_c // goods_total
    red_share = ship_c * red_c // goods_total
    leftover = ship_c - std_share - red_share

    # Give any leftover cent(s) to the part with the larger goods value (tie: standard).
    if std_c >= red_c:
        std_share += leftover
    else:
        red_share += leftover

    return std_share, red_share


def vat_invoice(country: str, vat_id: str, lines: list[InvoiceLine], shipping: Decimal) -> VatResult:
    """`country` is the customer's ISO 3166 alpha-2 code. `vat_id` is "" when the customer
    gave none; a non-empty one has already been validated. `shipping` is a net EUR amount
    (possibly 0). Every amount in the result is in EUR."""
    cc = country.strip().upper()

    std_c = 0
    red_c = 0
    for line in lines:
        cents = _to_cents(line.net)
        if line.category == "standard":
            std_c += cents
        elif line.category == "reduced":
            red_c += cents
        else:
            raise ValueError(f"unknown goods category: {line.category!r}")

    ship_c = _to_cents(shipping)

    # Determine treatment.
    if cc == "DE":
        treatment = _TREATMENT_GERMAN_VAT
    elif cc in _EU_MEMBER_STATES:
        treatment = _TREATMENT_REVERSE_CHARGE if vat_id else _TREATMENT_GERMAN_VAT
    else:
        treatment = _TREATMENT_EXPORT

    if treatment in (_TREATMENT_REVERSE_CHARGE, _TREATMENT_EXPORT):
        total_c = std_c + red_c + ship_c
        net_0 = _from_cents(total_c)
        zero = _from_cents(0)
        return VatResult(
            treatment=treatment,
            net_19=zero,
            net_7=zero,
            net_0=net_0,
            vat_19=zero,
            vat_7=zero,
            net=net_0,
            vat=zero,
            gross=net_0,
        )

    # German VAT applies.
    std_ship_c, red_ship_c = _split_shipping(std_c, red_c, ship_c)
    net_19 = _from_cents(std_c + std_ship_c)
    net_7 = _from_cents(red_c + red_ship_c)
    net_0 = _from_cents(0)

    vat_19 = _vat_for(net_19, _RATE_STANDARD)
    vat_7 = _vat_for(net_7, _RATE_REDUCED)

    net = net_19 + net_7 + net_0
    vat = vat_19 + vat_7
    gross = net + vat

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
