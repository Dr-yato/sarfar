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


_CENT = Decimal("0.01")
_ZERO = Decimal("0.00")
_RATE_STANDARD = Decimal("0.19")
_RATE_REDUCED = Decimal("0.07")

# EU member states (ISO 3166 alpha-2), including Germany.
_EU_COUNTRIES = frozenset({
    "AT", "BE", "BG", "HR", "CY", "CZ", "DK", "EE", "FI", "FR",
    "DE", "GR", "HU", "IE", "IT", "LV", "LT", "LU", "MT", "NL",
    "PL", "PT", "RO", "SK", "SI", "ES", "SE",
})


def _cents(amount: Decimal) -> Decimal:
    """Round commercially (half away from zero) to the cent."""
    return amount.quantize(_CENT, rounding=ROUND_HALF_UP)


def _split_shipping(shipping: Decimal, std_goods: Decimal, red_goods: Decimal) -> tuple[Decimal, Decimal]:
    """Split shipping between standard and reduced rates in proportion to goods value.

    Each part is rounded down to the cent; the leftover cent (if any) goes to the
    category with the larger goods value.
    """
    goods_total = std_goods + red_goods
    if goods_total == 0:
        # No goods value to apportion against: shipping falls to the standard rate.
        return shipping, _ZERO

    with localcontext() as ctx:
        ctx.prec = 60
        std_share = (shipping * std_goods / goods_total).quantize(_CENT, rounding=ROUND_DOWN)
        red_share = (shipping * red_goods / goods_total).quantize(_CENT, rounding=ROUND_DOWN)

    leftover = shipping - std_share - red_share
    if std_goods >= red_goods:
        std_share += leftover
    else:
        red_share += leftover
    return std_share, red_share


def _treatment(country: str, vat_id: str) -> str:
    if country == "DE":
        return "GERMAN_VAT"
    if country in _EU_COUNTRIES:
        if vat_id.strip():
            return "REVERSE_CHARGE"
        # Private customers in other EU countries: below OSS threshold, German VAT.
        return "GERMAN_VAT"
    return "EXPORT"


def vat_invoice(country: str, vat_id: str, lines: list[InvoiceLine], shipping: Decimal) -> VatResult:
    """`country` is the customer's ISO 3166 alpha-2 code. `vat_id` is "" when the customer
    gave none; a non-empty one has already been validated. `shipping` is a net EUR amount
    (possibly 0). Every amount in the result is in EUR."""
    country = country.strip().upper()

    std_goods = _ZERO
    red_goods = _ZERO
    for line in lines:
        if line.category == "standard":
            std_goods += line.net
        elif line.category == "reduced":
            red_goods += line.net
        else:
            raise ValueError(f"unknown VAT category: {line.category!r}")

    std_ship, red_ship = _split_shipping(shipping, std_goods, red_goods)
    std_net = std_goods + std_ship
    red_net = red_goods + red_ship

    treatment = _treatment(country, vat_id)

    if treatment == "GERMAN_VAT":
        net_19 = _cents(std_net)
        net_7 = _cents(red_net)
        net_0 = _ZERO
        vat_19 = _cents(net_19 * _RATE_STANDARD)
        vat_7 = _cents(net_7 * _RATE_REDUCED)
    else:
        # Reverse charge and export: no German VAT, everything at 0%.
        net_19 = _ZERO
        net_7 = _ZERO
        net_0 = _cents(std_net + red_net)
        vat_19 = _ZERO
        vat_7 = _ZERO

    net = _cents(net_19 + net_7 + net_0)
    vat = _cents(vat_19 + vat_7)
    gross = _cents(net + vat)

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
