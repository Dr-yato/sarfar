from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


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


_CENT = Decimal("0.01")


def _r(x: Decimal) -> Decimal:
    return x.quantize(_CENT, rounding=ROUND_HALF_UP)


def credit_note(invoice_lines: list[InvoiceLine], discount_pct: Decimal, earlier_returns: list[list[int]],
                returned: list[int]) -> CreditNote:
    """`discount_pct` is the invoice discount in percent (0 for none). `earlier_returns` holds the
    earlier credit notes for this invoice, oldest first; each gives the units returned per invoice
    line. `returned` gives the units returned now per invoice line. Raise ValueError for an error."""
    n = len(invoice_lines)
    if len(returned) != n or any(len(e) != n for e in earlier_returns):
        raise ValueError("length mismatch")
    discount_pct = Decimal(discount_pct)
    if discount_pct < 0 or discount_pct > 100:
        raise ValueError("invalid discount")
    for ln in invoice_lines:
        if ln.quantity < 0 or ln.vat_rate not in (19, 7):
            raise ValueError("invalid line")
    factor = (Decimal(100) - discount_pct) / Decimal(100)
    charged = [_r(ln.unit_price * ln.quantity * factor) for ln in invoice_lines]

    def credit_for(i: int, done_units: int, done_credit: Decimal, units: int) -> Decimal:
        qty = invoice_lines[i].quantity
        if units < 0:
            raise ValueError("negative units")
        if units == 0:
            return Decimal("0.00")
        if done_units + units > qty:
            raise ValueError("returning more than outstanding")
        if done_units + units == qty:
            return charged[i] - done_credit
        return _r(charged[i] * units / Decimal(qty))

    units_done = [0] * n
    credit_done = [Decimal("0.00")] * n
    for note in earlier_returns:
        for i in range(n):
            c = credit_for(i, units_done[i], credit_done[i], note[i])
            units_done[i] += note[i]
            credit_done[i] += c

    credits = []
    for i in range(n):
        credits.append(credit_for(i, units_done[i], credit_done[i], returned[i]))

    net = {19: Decimal("0.00"), 7: Decimal("0.00")}
    for i, ln in enumerate(invoice_lines):
        net[ln.vat_rate] += credits[i]
    vat19 = _r(net[19] * 19 / Decimal(100))
    vat7 = _r(net[7] * 7 / Decimal(100))
    gross = net[19] + vat19 + net[7] + vat7
    return CreditNote(
        line_credits=[_r(c) for c in credits],
        net_19=_r(net[19]),
        vat_19=vat19,
        net_7=_r(net[7]),
        vat_7=vat7,
        gross=_r(gross),
    )
