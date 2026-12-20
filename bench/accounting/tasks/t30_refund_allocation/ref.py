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


ZERO = Decimal("0.00")


def vat_in(gross: Decimal, rate: int) -> Decimal:
    return (gross * rate / (100 + rate)).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)


def refund_return(lines: list[OrderLine], shipping: Decimal, payments: list[Payment]) -> Refund:
    """`shipping` is what the customer paid for shipping, in EUR including VAT (0.00 if free).
    Raise ValueError for an error."""
    gross = {19: ZERO, 7: ZERO}
    for l in lines:
        if l.returned_before + l.returned_now > l.quantity:
            raise ValueError("more units back than the customer has")
        gross[l.vat_rate] += l.unit_price * l.returned_now
    if all(l.returned_before + l.returned_now == l.quantity for l in lines):
        gross[19] += shipping
    left = gross[19] + gross[7]
    out = [ZERO] * len(payments)
    for method in ("card", "gift_card", "store_credit"):
        for i, p in enumerate(payments):
            if p.method == method:
                give = min(left, p.paid - p.refunded_before)
                out[i] = give
                left -= give
    return Refund(out, gross[19], vat_in(gross[19], 19), gross[7], vat_in(gross[7], 7))
