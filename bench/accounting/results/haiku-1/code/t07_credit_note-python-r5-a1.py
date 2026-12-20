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


def _charged_cents(line: InvoiceLine, discount_pct: Decimal) -> int:
    """What we charged for the line: qty * unit price, less the discount, rounded commercially to the cent."""
    with localcontext() as ctx:
        ctx.prec = 100
        amount = (Decimal(line.quantity) * line.unit_price
                  * (Decimal(100) - discount_pct) / Decimal(100))
        rounded = amount.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        return int(rounded * 100)


def _apply_return(charged: list[int], qty: list[int], credited: list[int],
                  returned_total: list[int], returns: list[int]) -> list[int]:
    """Apply one credit note's unit returns to the running state (mutates it) and
    return the cents credited for each line. Raises ValueError if the return is invalid."""
    if len(returns) != len(qty):
        raise ValueError("return vector length does not match the number of invoice lines")
    out: list[int] = []
    for i, r in enumerate(returns):
        if r < 0:
            raise ValueError(f"line {i + 1}: negative return quantity")
        remaining = qty[i] - returned_total[i]
        if r > remaining:
            raise ValueError(
                f"line {i + 1}: cannot return {r} units, only {remaining} still out with the customer")
        new_total = returned_total[i] + r
        if new_total == qty[i]:
            # Last units of the line: credit whatever is still left of the line.
            c = charged[i] - credited[i]
        else:
            # Same share of the charged amount as the share of units, rounded half-up to the cent.
            # Here qty[i] > 0 because new_total < qty[i] and new_total >= 0.
            c = (2 * charged[i] * r + qty[i]) // (2 * qty[i])
        returned_total[i] = new_total
        credited[i] += c
        out.append(c)
    return out


def _money(cents: int) -> Decimal:
    return Decimal(f"{cents // 100}.{cents % 100:02d}")


def _vat_cents(net_cents: int, rate: int) -> int:
    """net * rate / 100, rounded half-up to the cent (values in cents, nonnegative)."""
    return (2 * net_cents * rate + 100) // 200


def credit_note(invoice_lines: list[InvoiceLine], discount_pct: Decimal, earlier_returns: list[list[int]],
                returned: list[int]) -> CreditNote:
    """`discount_pct` is the invoice discount in percent (0 for none). `earlier_returns` holds the
    earlier credit notes for this invoice, oldest first; each gives the units returned per invoice
    line. `returned` gives the units returned now per invoice line. Raise ValueError for an error."""
    if not (Decimal(0) <= discount_pct <= Decimal(100)):
        raise ValueError("discount must be between 0 and 100 percent")

    qty: list[int] = []
    charged: list[int] = []
    for line in invoice_lines:
        if line.quantity < 0:
            raise ValueError("invoice line quantity must not be negative")
        if line.vat_rate not in (19, 7):
            raise ValueError(f"unsupported VAT rate: {line.vat_rate}")
        qty.append(line.quantity)
        charged.append(_charged_cents(line, discount_pct))

    n = len(invoice_lines)
    credited = [0] * n
    returned_total = [0] * n

    # Replay earlier credit notes the same way they were made, so the remainder is right.
    for batch in earlier_returns:
        _apply_return(charged, qty, credited, returned_total, list(batch))

    current = _apply_return(charged, qty, credited, returned_total, list(returned))

    net_19 = 0
    net_7 = 0
    for line, c in zip(invoice_lines, current):
        if line.vat_rate == 19:
            net_19 += c
        else:
            net_7 += c

    vat_19 = _vat_cents(net_19, 19)
    vat_7 = _vat_cents(net_7, 7)
    gross = net_19 + vat_19 + net_7 + vat_7

    return CreditNote(
        line_credits=[_money(c) for c in current],
        net_19=_money(net_19),
        vat_19=_money(vat_19),
        net_7=_money(net_7),
        vat_7=_money(vat_7),
        gross=_money(gross),
    )
