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
_PRIORITY = {"card": 0, "gift_card": 1, "store_credit": 2}


def _q(d: Decimal) -> Decimal:
    return d.quantize(_CENT, rounding=ROUND_HALF_UP)


def refund_return(lines: list[OrderLine], shipping: Decimal, payments: list[Payment]) -> Refund:
    """`shipping` is what the customer paid for shipping, in EUR including VAT (0.00 if free).
    Raise ValueError for an error."""
    if shipping < 0:
        raise ValueError("negative shipping")

    gross = {19: Decimal(0), 7: Decimal(0)}
    all_complete = True
    total_now = 0
    for ln in lines:
        if ln.vat_rate not in gross:
            raise ValueError("unsupported VAT rate")
        if ln.unit_price < 0 or ln.quantity < 0:
            raise ValueError("negative price or quantity")
        if ln.returned_before < 0 or ln.returned_now < 0:
            raise ValueError("negative returned units")
        if ln.returned_before + ln.returned_now > ln.quantity:
            raise ValueError("more units returned than remaining")
        gross[ln.vat_rate] += ln.unit_price * ln.returned_now
        total_now += ln.returned_now
        if ln.returned_before + ln.returned_now != ln.quantity:
            all_complete = False

    if total_now > 0 and all_complete:
        gross[19] += shipping

    total = gross[19] + gross[7]

    seen = set()
    for p in payments:
        if p.method not in _PRIORITY:
            raise ValueError("unknown payment method")
        if p.method in seen:
            raise ValueError("duplicate payment method")
        seen.add(p.method)
        if p.paid < 0 or p.refunded_before < 0:
            raise ValueError("negative payment amount")

    order = sorted(range(len(payments)), key=lambda i: _PRIORITY[payments[i].method])
    remaining = total
    alloc = [Decimal("0.00")] * len(payments)
    for i in order:
        p = payments[i]
        cap = max(p.paid - p.refunded_before, Decimal(0))
        amt = min(cap, remaining)
        alloc[i] = _q(amt)
        remaining -= amt
    if remaining > 0:
        raise ValueError("refund exceeds refundable payment amounts")

    def vat(g: Decimal, rate: int) -> Decimal:
        return (g * rate / (100 + rate)).quantize(_CENT, rounding=ROUND_HALF_UP)

    return Refund(
        to_payments=alloc,
        gross_19=_q(gross[19]),
        vat_19=vat(gross[19], 19),
        gross_7=_q(gross[7]),
        vat_7=vat(gross[7], 7),
    )
