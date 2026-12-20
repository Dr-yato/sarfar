from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class OrderLine:
    unit_price: Decimal   # EUR, including VAT
    quantity: int         # units ordered
    vat_rate: int         # 19 or 7
    returned_before: int  # units of this line sent back on earlier returns of the order
    returned_now: int     # units of this line coming back now (may be 0)


@dataclass
class Payment:
    method: str               # "card", "gift_card" or "store_credit"; each at most once per order
    paid: Decimal             # EUR paid with this method for the order
    refunded_before: Decimal  # EUR already refunded to this method for earlier returns


@dataclass
class Refund:
    to_payments: list[Decimal]  # refunded to each payment, in the order of `payments`
    gross_19: Decimal
    vat_19: Decimal
    gross_7: Decimal
    vat_7: Decimal


_ZERO = Decimal("0.00")
_CENT = Decimal("0.01")
# Refund priority: card money first, then gift card, then store credit.
_METHOD_PRIORITY = ["card", "gift_card", "store_credit"]
_VAT_RATES = (19, 7)


def _vat_part(gross: Decimal, rate: int) -> Decimal:
    """VAT contained in a gross amount: gross * rate / (100 + rate), commercially rounded."""
    with localcontext() as ctx:
        ctx.prec = 50
        vat = gross * rate / (100 + rate)
    return vat.quantize(_CENT, rounding=ROUND_HALF_UP)


def refund_return(lines: list[OrderLine], shipping: Decimal, payments: list[Payment]) -> Refund:
    """`shipping` is what the customer paid for shipping, in EUR including VAT (0.00 if free).
    Raise ValueError for an error."""
    if shipping < 0:
        raise ValueError("shipping must not be negative")

    item_gross = {rate: _ZERO for rate in _VAT_RATES}
    all_returned_before = True
    all_returned_after = True

    for line in lines:
        if line.vat_rate not in _VAT_RATES:
            raise ValueError(f"unsupported VAT rate: {line.vat_rate}")
        if line.unit_price < 0:
            raise ValueError("unit price must not be negative")
        if line.quantity < 0 or line.returned_before < 0 or line.returned_now < 0:
            raise ValueError("quantities must not be negative")
        total_returned = line.returned_before + line.returned_now
        if total_returned > line.quantity:
            raise ValueError("cannot return more units of a line than the customer still has")

        item_gross[line.vat_rate] += line.unit_price * line.returned_now

        if line.returned_before != line.quantity:
            all_returned_before = False
        if total_returned != line.quantity:
            all_returned_after = False

    # Shipping is refunded only on the return that completes the order.
    shipping_refund = shipping if (all_returned_after and not all_returned_before) else _ZERO

    gross_19 = item_gross[19] + shipping_refund  # shipping is at 19%
    gross_7 = item_gross[7]
    total_refund = gross_19 + gross_7

    # Validate payments.
    index: dict[str, int] = {}
    for i, p in enumerate(payments):
        if p.method not in _METHOD_PRIORITY:
            raise ValueError(f"unknown payment method: {p.method}")
        if p.method in index:
            raise ValueError(f"payment method listed more than once: {p.method}")
        if p.paid < 0 or p.refunded_before < 0:
            raise ValueError("payment amounts must not be negative")
        if p.refunded_before > p.paid:
            raise ValueError(f"more refunded to {p.method} than was paid with it")
        index[p.method] = i

    # Allocate the refund to payments in priority order.
    to_payments = [_ZERO for _ in payments]
    remaining = total_refund
    for method in _METHOD_PRIORITY:
        if method not in index:
            continue
        i = index[method]
        p = payments[i]
        capacity = p.paid - p.refunded_before
        amount = min(capacity, remaining)
        to_payments[i] = amount
        remaining -= amount

    if remaining > 0:
        raise ValueError("refund exceeds the amount still available on the payments")

    return Refund(
        to_payments=to_payments,
        gross_19=gross_19,
        vat_19=_vat_part(gross_19, 19),
        gross_7=gross_7,
        vat_7=_vat_part(gross_7, 7),
    )
