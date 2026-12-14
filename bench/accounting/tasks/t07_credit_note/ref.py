from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")


@dataclass
class InvoiceLine:
    quantity: int
    unit_price: Decimal
    vat_rate: int


@dataclass
class CreditNote:
    line_credits: list[Decimal]
    net_19: Decimal
    vat_19: Decimal
    net_7: Decimal
    vat_7: Decimal
    gross: Decimal


def r2(d: Decimal) -> Decimal:
    return d.quantize(CENT, rounding=ROUND_HALF_UP)


def credit_note(invoice_lines: list[InvoiceLine], discount_pct: Decimal, earlier_returns: list[list[int]],
                returned: list[int]) -> CreditNote:
    charged = [r2(l.quantity * l.unit_price * (100 - discount_pct) / 100) for l in invoice_lines]
    units_back = [0] * len(invoice_lines)
    credited = [Decimal("0.00")] * len(invoice_lines)

    def one_note(units: list[int]) -> list[Decimal]:
        out = []
        for i, l in enumerate(invoice_lines):
            k = units[i]
            if k == 0:
                out.append(Decimal("0.00"))
                continue
            if units_back[i] + k > l.quantity:
                raise ValueError(f"line {i + 1}: only {l.quantity - units_back[i]} units left")
            if units_back[i] + k == l.quantity:
                c = charged[i] - credited[i]
            else:
                c = r2(charged[i] * k / l.quantity)
            units_back[i] += k
            credited[i] += c
            out.append(c)
        return out

    for note in earlier_returns:
        one_note(note)
    now = one_note(returned)
    net19 = sum((c for c, l in zip(now, invoice_lines) if l.vat_rate == 19), Decimal("0.00"))
    net7 = sum((c for c, l in zip(now, invoice_lines) if l.vat_rate == 7), Decimal("0.00"))
    vat19, vat7 = r2(net19 * Decimal("0.19")), r2(net7 * Decimal("0.07"))
    return CreditNote(now, net19, vat19, net7, vat7, net19 + vat19 + net7 + vat7)
