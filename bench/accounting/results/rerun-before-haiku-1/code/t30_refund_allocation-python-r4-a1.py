from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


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


_CENT = Decimal("0.01")
_ZERO = Decimal("0.00")
# Refund priority: card first, then gift card, then store credit.
_METHOD_PRIORITY = ("card", "gift_card", "store_credit")


def _vat_part(gross: Decimal, rate: int) -> Decimal:
    """VAT contained in a gross amount: gross * rate / (100 + rate), rounded to the cent."""
    return (gross * rate / (100 + rate)).quantize(_CENT, rounding=ROUND_HALF_UP)


def refund_return(lines: list[OrderLine], shipping: Decimal, payments: list[Payment]) -> Refund:
    """`shipping` is what the customer paid for shipping, in EUR including VAT (0.00 if free).
    Raise ValueError for an error."""
    if shipping < 0:
        raise ValueError("shipping must not be negative")

    # Validate lines and compute gross refunds per VAT rate.
    gross = {19: _ZERO, 7: _ZERO}
    units_now = 0
    order_fully_returned = True
    for line in lines:
        if line.vat_rate not in (19, 7):
            raise ValueError(f"unsupported VAT rate: {line.vat_rate}")
        if line.unit_price < 0:
            raise ValueError("unit price must not be negative")
        if line.quantity < 0 or line.returned_before < 0 or line.returned_now < 0:
            raise ValueError("quantities must not be negative")
        if line.returned_before + line.returned_now > line.quantity:
            raise ValueError("cannot return more units of a line than the customer still has")

        gross[line.vat_rate] += line.unit_price * line.returned_now
        units_now += line.returned_now
        if line.returned_before + line.returned_now != line.quantity:
            order_fully_returned = False

    # Shipping is refunded (at 19%) only when this return completes the whole order.
    if units_now > 0 and order_fully_returned:
        gross[19] += shipping

    total_refund = gross[19] + gross[7]

    # Validate payments.
    seen_methods = set()
    for p in payments:
        if p.method not in _METHOD_PRIORITY:
            raise ValueError(f"unknown payment method: {p.method}")
        if p.method in seen_methods:
            raise ValueError(f"payment method listed more than once: {p.method}")
        seen_methods.add(p.method)
        if p.paid < 0 or p.refunded_before < 0:
            raise ValueError("payment amounts must not be negative")
        if p.refunded_before > p.paid:
            raise ValueError("more refunded to a payment method than was paid with it")

    # Allocate the refund: card first, then gift card, then store credit.
    to_payments = [_ZERO] * len(payments)
    left = total_refund
    for method in _METHOD_PRIORITY:
        for i, p in enumerate(payments):
            if p.method != method:
                continue
            available = p.paid - p.refunded_before
            amount = min(left, available)
            to_payments[i] = amount
            left -= amount

    if left > 0:
        raise ValueError("refund exceeds the amount still refundable on the order's payments")

    return Refund(
        to_payments=to_payments,
        gross_19=gross[19],
        vat_19=_vat_part(gross[19], 19),
        gross_7=gross[7],
        vat_7=_vat_part(gross[7], 7),
    )
