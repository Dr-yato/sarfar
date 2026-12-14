from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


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


def _to_cents(amount: Decimal) -> int:
    """Round a non-negative Decimal commercially (half up) to whole cents."""
    with localcontext() as ctx:
        ctx.prec = 60
        q = amount.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
    return int(q.scaleb(2))


def _cents_to_eur(cents: int) -> Decimal:
    return Decimal(cents).scaleb(-2)


def _check_units_row(row: list[int], n: int) -> None:
    if len(row) != n:
        raise ValueError("unit row does not match the number of invoice lines")
    for r in row:
        if isinstance(r, bool) or not isinstance(r, int):
            raise ValueError("units must be integers")
        if r < 0:
            raise ValueError("units returned cannot be negative")


def _line_credit_cents(charged: int, qty: int, returned_before: int,
                       credited_before: int, r: int) -> int:
    """Credit in cents for returning r units of a line, given earlier returns."""
    out = qty - returned_before
    if r > out:
        raise ValueError("cannot return more units than are still out with the customer")
    if r == 0:
        return 0
    if r == out:
        # Final units of the line: credit whatever is left of the line.
        return charged - credited_before
    # Partial return: same share of the charged amount as the share of units,
    # rounded half up. Computed exactly with integers: round(charged * r / qty).
    return (2 * charged * r + qty) // (2 * qty)


def credit_note(invoice_lines: list[InvoiceLine], discount_pct: Decimal, earlier_returns: list[list[int]],
                returned: list[int]) -> CreditNote:
    """`discount_pct` is the invoice discount in percent (0 for none). `earlier_returns` holds the
    earlier credit notes for this invoice, oldest first; each gives the units returned per invoice
    line. `returned` gives the units returned now per invoice line. Raise ValueError for an error."""
    n = len(invoice_lines)

    pct = Decimal(discount_pct)
    if pct < 0 or pct > 100:
        raise ValueError("discount percentage out of range")

    for line in invoice_lines:
        if isinstance(line.quantity, bool) or not isinstance(line.quantity, int) or line.quantity < 0:
            raise ValueError("invoice quantity must be a non-negative integer")
        if line.unit_price < 0:
            raise ValueError("unit price cannot be negative")
        if line.vat_rate not in (19, 7):
            raise ValueError("VAT rate must be 19 or 7")

    # What we charged for each line: quantity x unit price, less discount, rounded to the cent.
    charged: list[int] = []
    with localcontext() as ctx:
        ctx.prec = 60
        for line in invoice_lines:
            amount = (Decimal(line.quantity) * line.unit_price
                      * (Decimal(100) - pct) / Decimal(100))
            charged.append(_to_cents(amount))

    # Replay earlier credit notes to know units and money already credited per line.
    units_back = [0] * n
    credited = [0] * n
    for note in earlier_returns:
        _check_units_row(note, n)
        for i, r in enumerate(note):
            c = _line_credit_cents(charged[i], invoice_lines[i].quantity,
                                   units_back[i], credited[i], r)
            units_back[i] += r
            credited[i] += c

    # Current credit note.
    _check_units_row(returned, n)
    line_cents: list[int] = []
    for i, r in enumerate(returned):
        c = _line_credit_cents(charged[i], invoice_lines[i].quantity,
                               units_back[i], credited[i], r)
        line_cents.append(c)

    net_19_c = sum(c for c, line in zip(line_cents, invoice_lines) if line.vat_rate == 19)
    net_7_c = sum(c for c, line in zip(line_cents, invoice_lines) if line.vat_rate == 7)
    vat_19_c = (net_19_c * 19 + 50) // 100
    vat_7_c = (net_7_c * 7 + 50) // 100
    gross_c = net_19_c + vat_19_c + net_7_c + vat_7_c

    return CreditNote(
        line_credits=[_cents_to_eur(c) for c in line_cents],
        net_19=_cents_to_eur(net_19_c),
        vat_19=_cents_to_eur(vat_19_c),
        net_7=_cents_to_eur(net_7_c),
        vat_7=_cents_to_eur(vat_7_c),
        gross=_cents_to_eur(gross_c),
    )
