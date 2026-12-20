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
_METHOD_ORDER = ("card", "gift_card", "store_credit")


def _vat_part(gross: Decimal, rate: int) -> Decimal:
    return (gross * rate / (100 + rate)).quantize(_CENT, rounding=ROUND_HALF_UP)


def refund_return(lines: list[OrderLine], shipping: Decimal, payments: list[Payment]) -> Refund:
    """`shipping` is what the customer paid for shipping, in EUR including VAT (0.00 if free).
    Raise ValueError for an error."""
    if not lines:
        raise ValueError("order has no lines")
    if shipping < 0:
        raise ValueError("shipping must not be negative")

    for line in lines:
        if line.vat_rate not in (19, 7):
            raise ValueError("VAT rate must be 19 or 7")
        if line.unit_price < 0:
            raise ValueError("unit price must not be negative")
        if line.quantity < 0 or line.returned_before < 0 or line.returned_now < 0:
            raise ValueError("quantities must not be negative")
        if line.returned_before + line.returned_now > line.quantity:
            raise ValueError("cannot return more units than still held for a line")

    seen: set[str] = set()
    for p in payments:
        if p.method not in _METHOD_ORDER:
            raise ValueError(f"unknown payment method: {p.method}")
        if p.method in seen:
            raise ValueError(f"payment method listed more than once: {p.method}")
        seen.add(p.method)
        if p.paid < 0 or p.refunded_before < 0:
            raise ValueError("payment amounts must not be negative")
        if p.refunded_before > p.paid:
            raise ValueError("more refunded to a payment method than was paid with it")

    if shipping < 0:
        raise ValueError("shipping must not be negative")

    # Gross of the returned items, per VAT rate.
    gross_items = {19: _ZERO, 7: _ZERO}
    for line in lines:
        gross_items[line.vat_rate] += line.unit_price * line.returned_now

    gross_19 = gross_items[19]
    gross_7 = gross_items[7]

    # Shipping is refunded only when this return completes the order.
    complete_before = all(l.returned_before == l.quantity for l in lines)
    complete_after = all(l.returned_before + l.returned_now == l.quantity for l in lines)
    if complete_after and not complete_before:
        gross_19 += shipping

    # Allocate: card first, then gift card, then store credit.
    remaining = gross_19 + gross_7
    to_payments = [_ZERO for _ in payments]
    index_by_method = {p.method: i for i, p in enumerate(payments)}
    for method in _METHOD_ORDER:
        idx = index_by_method.get(method)
        if idx is None:
            continue
        p = payments[idx]
        capacity = p.paid - p.refunded_before
        amount = min(remaining, capacity)
        if amount > 0:
            to_payments[idx] = amount
            remaining -= amount
    if remaining > 0:
        raise ValueError("refund exceeds the amount still refundable from the payments")

    return Refund(
        to_payments=to_payments,
        gross_19=gross_19,
        vat_19=_vat_part(gross_19, 19),
        gross_7=gross_7,
        vat_7=_vat_part(gross_7, 7),
    )
