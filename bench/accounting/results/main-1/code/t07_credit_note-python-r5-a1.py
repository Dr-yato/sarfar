from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext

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


def _round(d: Decimal) -> Decimal:
    return d.quantize(CENT, rounding=ROUND_HALF_UP)


def credit_note(invoice_lines: list[InvoiceLine], discount_pct: Decimal, earlier_returns: list[list[int]],
                returned: list[int]) -> CreditNote:
    """`discount_pct` is the invoice discount in percent (0 for none). `earlier_returns` holds the
    earlier credit notes for this invoice, oldest first; each gives the units returned per invoice
    line. `returned` gives the units returned now per invoice line. Raise ValueError for an error."""
    n = len(invoice_lines)
    if len(returned) != n or any(len(r) != n for r in earlier_returns):
        raise ValueError("returns do not match invoice lines")
    if discount_pct < 0 or discount_pct > 100:
        raise ValueError("invalid discount")
    for line in invoice_lines:
        if line.vat_rate not in (19, 7):
            raise ValueError("unsupported VAT rate")
        if line.quantity < 0:
            raise ValueError("invalid quantity")

    with localcontext() as ctx:
        ctx.prec = 60
        charged = []
        for line in invoice_lines:
            raw = line.unit_price * line.quantity * (Decimal(100) - discount_pct) / Decimal(100)
            charged.append(_round(raw))

        cum_units = [0] * n
        cum_credit = [Decimal("0.00")] * n

        def apply(units_list):
            credits = []
            for i, u in enumerate(units_list):
                if u < 0:
                    raise ValueError("negative return")
                qty = invoice_lines[i].quantity
                if cum_units[i] + u > qty:
                    raise ValueError("returning more than outstanding")
                if u == 0:
                    credits.append(Decimal("0.00"))
                    continue
                if cum_units[i] + u == qty:
                    c = charged[i] - cum_credit[i]
                else:
                    c = _round(charged[i] * u / Decimal(qty))
                cum_units[i] += u
                cum_credit[i] += c
                credits.append(c)
            return credits

        for er in earlier_returns:
            apply(er)
        credits = apply(returned)

        net19 = Decimal("0.00")
        net7 = Decimal("0.00")
        for line, c in zip(invoice_lines, credits):
            if line.vat_rate == 19:
                net19 += c
            else:
                net7 += c
        vat19 = _round(net19 * Decimal("0.19"))
        vat7 = _round(net7 * Decimal("0.07"))
        gross = net19 + vat19 + net7 + vat7

    return CreditNote(credits, net19, vat19, net7, vat7, gross)
