from dataclasses import dataclass
from decimal import Decimal, ROUND_DOWN, ROUND_HALF_UP

EU = {"AT", "BE", "BG", "HR", "CY", "CZ", "DK", "EE", "FI", "FR", "DE", "GR", "HU", "IE", "IT", "LV",
      "LT", "LU", "MT", "NL", "PL", "PT", "RO", "SK", "SI", "ES", "SE"}
CENT = Decimal("0.01")


@dataclass
class InvoiceLine:
    net: Decimal
    category: str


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


def vat_invoice(country: str, vat_id: str, lines: list[InvoiceLine], shipping: Decimal) -> VatResult:
    std = sum((l.net for l in lines if l.category == "standard"), Decimal(0))
    red = sum((l.net for l in lines if l.category == "reduced"), Decimal(0))
    zero = Decimal("0.00")
    if country != "DE" and (country not in EU or vat_id != ""):
        treatment = "EXPORT" if country not in EU else "REVERSE_CHARGE"
        net = std + red + shipping
        return VatResult(treatment, zero, zero, net, zero, zero, net, zero, net)
    if red == 0:
        ship_std, ship_red = shipping, zero
    elif std == 0:
        ship_std, ship_red = zero, shipping
    else:
        ship_std = (shipping * std / (std + red)).quantize(CENT, rounding=ROUND_DOWN)
        ship_red = (shipping * red / (std + red)).quantize(CENT, rounding=ROUND_DOWN)
        left = shipping - ship_std - ship_red
        if std >= red:
            ship_std += left
        else:
            ship_red += left
    n19, n7 = std + ship_std, red + ship_red
    v19 = (n19 * 19 / 100).quantize(CENT, rounding=ROUND_HALF_UP)
    v7 = (n7 * 7 / 100).quantize(CENT, rounding=ROUND_HALF_UP)
    return VatResult("GERMAN_VAT", n19, n7, zero, v19, v7, n19 + n7, v19 + v7, n19 + n7 + v19 + v7)
