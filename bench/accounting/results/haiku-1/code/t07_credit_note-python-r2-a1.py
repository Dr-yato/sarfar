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


_CENT = Decimal("0.01")
_ZERO = Decimal("0.00")
_HUNDRED = Decimal("100")


def _round_cent(x: Decimal) -> Decimal:
    return x.quantize(_CENT, rounding=ROUND_HALF_UP)


def _charged(line: InvoiceLine, discount_pct: Decimal) -> Decimal:
    """What we charged for the line: discount applied to the line, then rounded commercially."""
    with localcontext() as ctx:
        ctx.prec = 50
        gross_line = Decimal(line.quantity) * line.unit_price
        net_line = gross_line * (_HUNDRED - discount_pct) / _HUNDRED
        return _round_cent(net_line)


def _line_credit(qty: int, charged: Decimal, units_out_before: int,
                 credited_before: Decimal, now: int) -> Decimal:
    """Credit for `now` units returned on a line, given earlier state of that line."""
    if now == 0:
        return _ZERO
    remaining = qty - units_out_before
    if now == remaining:
        # Return brings back the last units: credit whatever is left of the line.
        return charged - credited_before
    with localcontext() as ctx:
        ctx.prec = 50
        return _round_cent(charged * Decimal(now) / Decimal(qty))


def _vat(net: Decimal, rate: int) -> Decimal:
    with localcontext() as ctx:
        ctx.prec = 50
        return _round_cent(net * Decimal(rate) / _HUNDRED)


def _check_units(units: list[int], n: int, label: str) -> None:
    if len(units) != n:
        raise ValueError(f"{label} must give one entry per invoice line")
    for u in units:
        if not isinstance(u, int) or isinstance(u, bool) or u < 0:
            raise ValueError(f"{label} must contain non-negative whole numbers")


def credit_note(invoice_lines: list[InvoiceLine], discount_pct: Decimal, earlier_returns: list[list[int]],
                returned: list[int]) -> CreditNote:
    """`discount_pct` is the invoice discount in percent (0 for none). `earlier_returns` holds the
    earlier credit notes for this invoice, oldest first; each gives the units returned per invoice
    line. `returned` gives the units returned now per invoice line. Raise ValueError for an error."""
    n = len(invoice_lines)

    discount_pct = Decimal(discount_pct)
    if discount_pct < 0 or discount_pct > _HUNDRED:
        raise ValueError("discount percentage out of range")

    for line in invoice_lines:
        if not isinstance(line.quantity, int) or isinstance(line.quantity, bool) or line.quantity < 1:
            raise ValueError("invoice line quantity must be a positive whole number")
        if line.unit_price < 0:
            raise ValueError("unit price must not be negative")
        if line.vat_rate not in (19, 7):
            raise ValueError("VAT rate must be 19 or 7")

    charged = [_charged(line, discount_pct) for line in invoice_lines]

    units_out = [0] * n
    credited = [_ZERO] * n

    # Replay earlier credit notes exactly as they were made.
    for note in earlier_returns:
        _check_units(note, n, "earlier return")
        for i, line in enumerate(invoice_lines):
            u = note[i]
            if units_out[i] + u > line.quantity:
                raise ValueError("earlier credit note returns more units than were out")
            credit = _line_credit(line.quantity, charged[i], units_out[i], credited[i], u)
            units_out[i] += u
            credited[i] += credit

    # Validate the current return before computing anything for it.
    _check_units(returned, n, "returned units")
    for i, line in enumerate(invoice_lines):
        if units_out[i] + returned[i] > line.quantity:
            raise ValueError("cannot return more units than are still out with the customer")

    line_credits: list[Decimal] = []
    for i, line in enumerate(invoice_lines):
        credit = _line_credit(line.quantity, charged[i], units_out[i], credited[i], returned[i])
        line_credits.append(_round_cent(credit))

    net_19 = _ZERO
    net_7 = _ZERO
    for line, credit in zip(invoice_lines, line_credits):
        if line.vat_rate == 19:
            net_19 += credit
        else:
            net_7 += credit

    net_19 = _round_cent(net_19)
    net_7 = _round_cent(net_7)
    vat_19 = _vat(net_19, 19)
    vat_7 = _vat(net_7, 7)
    gross = _round_cent(net_19 + vat_19 + net_7 + vat_7)

    return CreditNote(
        line_credits=line_credits,
        net_19=net_19,
        vat_19=vat_19,
        net_7=net_7,
        vat_7=vat_7,
        gross=gross,
    )
