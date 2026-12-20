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


def _r(d: Decimal) -> Decimal:
    return d.quantize(CENT, rounding=ROUND_HALF_UP)


def credit_note(invoice_lines: list[InvoiceLine], discount_pct: Decimal, earlier_returns: list[list[int]],
                returned: list[int]) -> CreditNote:
    """`discount_pct` is the invoice discount in percent (0 for none). `earlier_returns` holds the
    earlier credit notes for this invoice, oldest first; each gives the units returned per invoice
    line. `returned` gives the units returned now per invoice line. Raise ValueError for an error."""
    n = len(invoice_lines)
    if len(returned) != n or any(len(e) != n for e in earlier_returns):
        raise ValueError("returns do not match invoice lines")
    if discount_pct < 0 or discount_pct > 100:
        raise ValueError("invalid discount")
    for ln in invoice_lines:
        if ln.vat_rate not in (19, 7):
            raise ValueError("unsupported VAT rate")
        if ln.quantity < 0:
            raise ValueError("invalid quantity")

    factor = (Decimal(100) - discount_pct) / Decimal(100)
    credits: list[Decimal] = []
    for i, ln in enumerate(invoice_lines):
        qty = ln.quantity
        charged = _r(ln.unit_price * qty * factor)
        returned_so_far = 0
        credited_so_far = Decimal("0.00")
        for e in earlier_returns:
            u = e[i]
            if u < 0:
                raise ValueError("negative units")
            if u == 0:
                continue
            if returned_so_far + u > qty:
                raise ValueError("earlier returns exceed quantity")
            if returned_so_far + u == qty:
                c = charged - credited_so_far
            else:
                c = _r(charged * u / qty)
            returned_so_far += u
            credited_so_far += c
        u = returned[i]
        if u < 0:
            raise ValueError("negative units")
        if u == 0:
            credits.append(Decimal("0.00"))
            continue
        if returned_so_far + u > qty:
            raise ValueError("more units returned than outstanding")
        if returned_so_far + u == qty:
            c = charged - credited_so_far
        else:
            c = _r(charged * u / qty)
        credits.append(c.quantize(CENT))

    net_19 = sum((c for c, ln in zip(credits, invoice_lines) if ln.vat_rate == 19), Decimal("0.00"))
    net_7 = sum((c for c, ln in zip(credits, invoice_lines) if ln.vat_rate == 7), Decimal("0.00"))
    vat_19 = _r(net_19 * Decimal(19) / Decimal(100))
    vat_7 = _r(net_7 * Decimal(7) / Decimal(100))
    gross = net_19 + vat_19 + net_7 + vat_7
    return CreditNote(credits, net_19.quantize(CENT), vat_19, net_7.quantize(CENT), vat_7, gross.quantize(CENT))
