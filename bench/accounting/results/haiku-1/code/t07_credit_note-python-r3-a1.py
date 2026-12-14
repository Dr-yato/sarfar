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
_VAT_FACTORS = {19: Decimal("0.19"), 7: Decimal("0.07")}


def _cents(value: Decimal) -> Decimal:
    return value.quantize(_CENT, rounding=ROUND_HALF_UP)


def _check_int(value, what: str) -> None:
    if not isinstance(value, int) or isinstance(value, bool) or value < 0:
        raise ValueError(f"{what} must be a non-negative integer")


def _check_units(units: list[int], n: int, what: str) -> None:
    if len(units) != n:
        raise ValueError(f"{what} must have one entry per invoice line")
    for u in units:
        _check_int(u, what)


def _line_credit(charged: Decimal, quantity: int, units_before: int,
                 credited_before: Decimal, now: int) -> Decimal:
    """Credit for `now` units of a line, given what has already been credited for it."""
    if now == 0:
        return _ZERO
    if units_before + now == quantity:
        # Last units of the line: credit whatever is still left.
        return _cents(charged - credited_before)
    # Partial return: same share of the charged amount as the share of units.
    return _cents(charged * now / quantity)


def credit_note(invoice_lines: list[InvoiceLine], discount_pct: Decimal, earlier_returns: list[list[int]],
                returned: list[int]) -> CreditNote:
    """`discount_pct` is the invoice discount in percent (0 for none). `earlier_returns` holds the
    earlier credit notes for this invoice, oldest first; each gives the units returned per invoice
    line. `returned` gives the units returned now per invoice line. Raise ValueError for an error."""
    n = len(invoice_lines)

    if not (Decimal(0) <= discount_pct <= Decimal(100)):
        raise ValueError("discount must be between 0 and 100 percent")

    with localcontext() as ctx:
        ctx.prec = 50

        quantities: list[int] = []
        charged: list[Decimal] = []
        vat_rates: list[int] = []
        for line in invoice_lines:
            _check_int(line.quantity, "quantity")
            if line.vat_rate not in _VAT_FACTORS:
                raise ValueError("vat_rate must be 19 or 7")
            raw = (Decimal(line.quantity) * line.unit_price
                   * (Decimal(100) - discount_pct) / Decimal(100))
            quantities.append(line.quantity)
            charged.append(_cents(raw))
            vat_rates.append(line.vat_rate)

        units_out = [0] * n
        credited = [_ZERO] * n

        # Replay earlier credit notes, oldest first, exactly as they were made.
        for note in earlier_returns:
            _check_units(note, n, "earlier return")
            for i, now in enumerate(note):
                if units_out[i] + now > quantities[i]:
                    raise ValueError("earlier credit note returns more units than were invoiced")
                credit = _line_credit(charged[i], quantities[i], units_out[i], credited[i], now)
                credited[i] = credited[i] + credit
                units_out[i] += now

        # Current return.
        _check_units(returned, n, "returned")
        line_credits: list[Decimal] = []
        for i, now in enumerate(returned):
            if units_out[i] + now > quantities[i]:
                raise ValueError("cannot return more units than are still out with the customer")
            credit = _line_credit(charged[i], quantities[i], units_out[i], credited[i], now)
            credited[i] = credited[i] + credit
            units_out[i] += now
            line_credits.append(_cents(credit))

        net_19 = _cents(sum((line_credits[i] for i in range(n) if vat_rates[i] == 19), _ZERO))
        net_7 = _cents(sum((line_credits[i] for i in range(n) if vat_rates[i] == 7), _ZERO))
        vat_19 = _cents(net_19 * _VAT_FACTORS[19])
        vat_7 = _cents(net_7 * _VAT_FACTORS[7])
        gross = _cents(net_19 + vat_19 + net_7 + vat_7)

    return CreditNote(
        line_credits=line_credits,
        net_19=net_19,
        vat_19=vat_19,
        net_7=net_7,
        vat_7=vat_7,
        gross=gross,
    )
