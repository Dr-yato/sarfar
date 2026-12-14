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
    factor = (Decimal(100) - discount_pct) / Decimal(100)

    credits: list[Decimal] = []
    for i, line in enumerate(invoice_lines):
        if line.vat_rate not in (19, 7):
            raise ValueError("invalid VAT rate")
        if line.quantity <= 0:
            raise ValueError("invalid quantity")
        qty = line.quantity
        charged = _r(Decimal(qty) * line.unit_price * factor)

        returned_units = 0
        credited = Decimal("0.00")
        for note in earlier_returns:
            u = note[i]
            if u < 0:
                raise ValueError("negative units")
            if u == 0:
                continue
            if returned_units + u > qty:
                raise ValueError("earlier returns exceed quantity")
            returned_units += u
            if returned_units == qty:
                credit = charged - credited
            else:
                credit = _r(charged * u / qty)
            credited += credit

        u = returned[i]
        if u < 0:
            raise ValueError("negative units")
        if u > qty - returned_units:
            raise ValueError("returning more than outstanding")
        if u == 0:
            credit = Decimal("0.00")
        elif returned_units + u == qty:
            credit = charged - credited
        else:
            credit = _r(charged * u / qty)
        credits.append(credit)

    net_19 = Decimal("0.00")
    net_7 = Decimal("0.00")
    for line, c in zip(invoice_lines, credits):
        if line.vat_rate == 19:
            net_19 += c
        else:
            net_7 += c
    vat_19 = _r(net_19 * Decimal("0.19"))
    vat_7 = _r(net_7 * Decimal("0.07"))
    gross = net_19 + vat_19 + net_7 + vat_7
    return CreditNote(credits, net_19, vat_19, net_7, vat_7, gross)
