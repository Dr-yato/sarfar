from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext
from decimal import Decimal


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
_HUNDRED = Decimal(100)
_ZERO = Decimal("0.00")
_PREC = 60


def _to_decimal(value) -> Decimal:
    if isinstance(value, Decimal):
        return value
    if isinstance(value, bool):
        raise ValueError("boolean is not a valid amount")
    if isinstance(value, int):
        return Decimal(value)
    if isinstance(value, float):
        return Decimal(str(value))
    if isinstance(value, str):
        return Decimal(value)
    raise ValueError("invalid decimal value")


def _cent(amount: Decimal) -> Decimal:
    """Round commercially (half away from zero) to the cent."""
    return amount.quantize(_CENT, rounding=ROUND_HALF_UP)


def _charged(quantity: int, unit_price: Decimal, discount: Decimal) -> Decimal:
    """What we charged for a line: quantity x unit price, less discount, rounded to the cent."""
    with localcontext() as ctx:
        ctx.prec = _PREC
        gross = Decimal(quantity) * unit_price * (_HUNDRED - discount) / _HUNDRED
        return _cent(gross)


def _share(charged: Decimal, quantity: int, units: int) -> Decimal:
    """The same share of the charged amount as the share of units returned, rounded to the cent."""
    with localcontext() as ctx:
        ctx.prec = _PREC
        return _cent(charged * units / quantity)


def credit_note(invoice_lines: list[InvoiceLine], discount_pct: Decimal, earlier_returns: list[list[int]],
                returned: list[int]) -> CreditNote:
    """`discount_pct` is the invoice discount in percent (0 for none). `earlier_returns` holds the
    earlier credit notes for this invoice, oldest first; each gives the units returned per invoice
    line. `returned` gives the units returned now per invoice line. Raise ValueError for an error."""
    discount = _to_decimal(discount_pct)
    if discount < 0 or discount > _HUNDRED:
        raise ValueError("discount must be between 0 and 100 percent")

    n = len(invoice_lines)
    charged: list[Decimal] = []
    for line in invoice_lines:
        q = line.quantity
        if isinstance(q, bool) or not isinstance(q, int) or q <= 0:
            raise ValueError("invoiced quantity must be a positive integer")
        if line.vat_rate not in (19, 7):
            raise ValueError("VAT rate must be 19 or 7")
        price = _to_decimal(line.unit_price)
        if price < 0:
            raise ValueError("unit price must not be negative")
        charged.append(_charged(q, price, discount))

    units_so_far = [0] * n
    credited_so_far = [_ZERO] * n

    def _process(units: list[int]) -> list[Decimal]:
        if len(units) != n:
            raise ValueError("return must give one unit count per invoice line")
        amounts: list[Decimal] = []
        for i in range(n):
            now = units[i]
            if isinstance(now, bool) or not isinstance(now, int) or now < 0:
                raise ValueError("returned units must be non-negative integers")
            q = invoice_lines[i].quantity
            before = units_so_far[i]
            if before + now > q:
                raise ValueError("cannot return more units than are still out with the customer")
            if now == 0:
                amt = _ZERO
            elif before + now == q:
                # Last units of the line: credit whatever is left so the line totals exactly.
                amt = _cent(charged[i] - credited_so_far[i])
            else:
                amt = _share(charged[i], q, now)
            amounts.append(amt)
        # Commit only after the whole return has been validated.
        for i in range(n):
            units_so_far[i] += units[i]
            credited_so_far[i] += amounts[i]
        return amounts

    for earlier in earlier_returns:
        _process(earlier)

    line_credits = _process(returned)

    net_19 = _ZERO
    net_7 = _ZERO
    for line, amt in zip(invoice_lines, line_credits):
        if line.vat_rate == 19:
            net_19 += amt
        else:
            net_7 += amt

    net_19 = _cent(net_19)
    net_7 = _cent(net_7)
    vat_19 = _cent(net_19 * Decimal("0.19"))
    vat_7 = _cent(net_7 * Decimal("0.07"))
    gross = _cent(net_19 + vat_19 + net_7 + vat_7)

    return CreditNote(
        line_credits=line_credits,
        net_19=net_19,
        vat_19=vat_19,
        net_7=net_7,
        vat_7=vat_7,
        gross=gross,
    )
