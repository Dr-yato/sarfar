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
# Order in which refunds are allocated: card first, then gift card, then store credit.
_PRIORITY = ("card", "gift_card", "store_credit")
_VALID_RATES = (19, 7)


def _money(x: Decimal) -> Decimal:
    """Round a EUR amount commercially to the cent."""
    return Decimal(x).quantize(_CENT, rounding=ROUND_HALF_UP)


def _vat_part(gross: Decimal, rate: int) -> Decimal:
    """VAT contained in a gross amount: gross * rate / (100 + rate), rounded to the cent."""
    return _money(gross * Decimal(rate) / Decimal(100 + rate))


def _validate_lines(lines: list[OrderLine]) -> None:
    if not lines:
        raise ValueError("order has no lines")
    for line in lines:
        if line.vat_rate not in _VALID_RATES:
            raise ValueError(f"unsupported VAT rate: {line.vat_rate}")
        if line.unit_price < 0:
            raise ValueError("negative unit price")
        if line.quantity < 0 or line.returned_before < 0 or line.returned_now < 0:
            raise ValueError("negative unit count")
        if line.returned_before + line.returned_now > line.quantity:
            raise ValueError("cannot return more units than remain on the line")


def _validate_payments(payments: list[Payment]) -> None:
    seen: set[str] = set()
    for p in payments:
        if p.method not in _PRIORITY:
            raise ValueError(f"unknown payment method: {p.method}")
        if p.method in seen:
            raise ValueError(f"payment method listed more than once: {p.method}")
        seen.add(p.method)
        if p.paid < 0 or p.refunded_before < 0:
            raise ValueError("negative payment amount")
        if p.refunded_before > p.paid:
            raise ValueError(f"more refunded than paid for {p.method}")


def refund_return(lines: list[OrderLine], shipping: Decimal, payments: list[Payment]) -> Refund:
    """`shipping` is what the customer paid for shipping, in EUR including VAT (0.00 if free).
    Raise ValueError for an error."""
    _validate_lines(lines)
    _validate_payments(payments)
    if shipping < 0:
        raise ValueError("negative shipping")

    # Shipping is refunded only when this return brings the whole order back
    # (counting earlier returns), and it was not already fully returned before.
    full_before = all(l.returned_before == l.quantity for l in lines)
    full_after = all(l.returned_before + l.returned_now == l.quantity for l in lines)
    refund_shipping = shipping if (full_after and not full_before) else _ZERO

    # Gross refunded per VAT rate.
    gross_items: dict[int, Decimal] = {19: _ZERO, 7: _ZERO}
    for line in lines:
        gross_items[line.vat_rate] += line.unit_price * line.returned_now
    gross_19 = _money(gross_items[19] + refund_shipping)
    gross_7 = _money(gross_items[7])
    total = gross_19 + gross_7

    # Capacity per payment method: what was paid less what was already refunded to it.
    capacity: dict[str, Decimal] = {
        p.method: p.paid - p.refunded_before for p in payments
    }
    if total > sum(capacity.values(), _ZERO):
        raise ValueError("refund exceeds the amount still refundable on the order")

    # Allocate card first, then gift card, then store credit.
    allocated: dict[str, Decimal] = {}
    remaining = total
    for method in _PRIORITY:
        if method in capacity:
            take = min(remaining, capacity[method])
            allocated[method] = take
            remaining -= take
        else:
            allocated[method] = _ZERO
    if remaining != 0:
        raise ValueError("refund exceeds the amount still refundable on the order")

    to_payments = [_money(allocated[p.method]) for p in payments]

    return Refund(
        to_payments=to_payments,
        gross_19=gross_19,
        vat_19=_vat_part(gross_19, 19),
        gross_7=gross_7,
        vat_7=_vat_part(gross_7, 7),
    )
