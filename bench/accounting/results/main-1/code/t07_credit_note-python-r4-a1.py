from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")


@dataclass
class InvoiceLine:
    quantity: int        # units invoiced
    unit_price: Decimal  # EUR, net, before the invoice discount
    vat_rate: int        # 19 or 7


@dataclass
class CreditNote:
    line_credits: list[Decimal]  # net credited for each invoice line, in invoice order
    net_19: Decimal
    vat_19: Decimal
    net_7: Decimal
    vat_7: Decimal
    gross: Decimal


def _r(x: Decimal) -> Decimal:
    return x.quantize(CENT, rounding=ROUND_HALF_UP)


def _credit(charged: Decimal, qty: int, already_units: int, already_credit: Decimal, units: int) -> Decimal:
    if units == 0:
        return Decimal("0.00")
    if already_units + units == qty:
        return _r(charged - already_credit)
    return _r(charged * units / qty)


def credit_note(invoice_lines: list[InvoiceLine], discount_pct: Decimal, earlier_returns: list[list[int]],
                returned: list[int]) -> CreditNote:
    n = len(invoice_lines)
    if len(returned) != n:
        raise ValueError("returned length mismatch")
    if discount_pct < 0 or discount_pct > 100:
        raise ValueError("invalid discount")
    for ln in invoice_lines:
        if ln.vat_rate not in (19, 7):
            raise ValueError("invalid VAT rate")
        if ln.quantity <= 0 or ln.unit_price < 0:
            raise ValueError("invalid line")
    for r in list(earlier_returns) + [returned]:
        if len(r) != n:
            raise ValueError("return length mismatch")
        if any((not isinstance(u, int)) or u < 0 for u in r):
            raise ValueError("invalid units")

    factor = (Decimal(100) - discount_pct) / Decimal(100)
    charged = [_r(ln.quantity * ln.unit_price * factor) for ln in invoice_lines]

    units_done = [0] * n
    credit_done = [Decimal("0.00")] * n
    for er in earlier_returns:
        for i in range(n):
            u = er[i]
            if u == 0:
                continue
            if units_done[i] + u > invoice_lines[i].quantity:
                raise ValueError("earlier returns exceed quantity")
            c = _credit(charged[i], invoice_lines[i].quantity, units_done[i], credit_done[i], u)
            credit_done[i] += c
            units_done[i] += u

    credits = []
    for i in range(n):
        u = returned[i]
        if units_done[i] + u > invoice_lines[i].quantity:
            raise ValueError("returning more than outstanding")
        credits.append(_credit(charged[i], invoice_lines[i].quantity, units_done[i], credit_done[i], u))

    net19 = sum((c for c, ln in zip(credits, invoice_lines) if ln.vat_rate == 19), Decimal("0.00"))
    net7 = sum((c for c, ln in zip(credits, invoice_lines) if ln.vat_rate == 7), Decimal("0.00"))
    vat19 = _r(net19 * 19 / 100)
    vat7 = _r(net7 * 7 / 100)
    gross = net19 + vat19 + net7 + vat7
    return CreditNote(credits, _r(net19), vat19, _r(net7), vat7, _r(gross))
