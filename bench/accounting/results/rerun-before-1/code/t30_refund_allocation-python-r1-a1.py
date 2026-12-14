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
    method: str               # "card", "gift_card" or "store_credit"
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
_PRIORITY = ["card", "gift_card", "store_credit"]


def _vat(gross: Decimal, rate: int) -> Decimal:
    return (gross * rate / (100 + rate)).quantize(_CENT, rounding=ROUND_HALF_UP)


def refund_return(lines: list[OrderLine], shipping: Decimal, payments: list[Payment]) -> Refund:
    """`shipping` is what the customer paid for shipping, in EUR including VAT (0.00 if free).
    Raise ValueError for an error."""
    if shipping < 0:
        raise ValueError("negative shipping")

    gross = {19: Decimal("0.00"), 7: Decimal("0.00")}
    complete_before = True
    complete_after = True
    for ln in lines:
        if ln.vat_rate not in gross:
            raise ValueError("unsupported VAT rate")
        if ln.quantity < 0 or ln.returned_before < 0 or ln.returned_now < 0:
            raise ValueError("negative quantity")
        if ln.unit_price < 0:
            raise ValueError("negative price")
        if ln.returned_before + ln.returned_now > ln.quantity:
            raise ValueError("more units returned than available")
        gross[ln.vat_rate] += ln.unit_price * ln.returned_now
        if ln.returned_before != ln.quantity:
            complete_before = False
        if ln.returned_before + ln.returned_now != ln.quantity:
            complete_after = False

    if complete_after and not complete_before:
        gross[19] += shipping

    g19 = gross[19].quantize(_CENT, rounding=ROUND_HALF_UP)
    g7 = gross[7].quantize(_CENT, rounding=ROUND_HALF_UP)
    total = g19 + g7

    seen = set()
    for p in payments:
        if p.method not in _PRIORITY:
            raise ValueError("unknown payment method")
        if p.method in seen:
            raise ValueError("duplicate payment method")
        seen.add(p.method)

    amounts = [Decimal("0.00")] * len(payments)
    remaining = total
    order = sorted(range(len(payments)), key=lambda i: _PRIORITY.index(payments[i].method))
    for i in order:
        if remaining <= 0:
            break
        p = payments[i]
        cap = p.paid - p.refunded_before
        if cap <= 0:
            continue
        take = min(cap, remaining)
        amounts[i] = take.quantize(_CENT, rounding=ROUND_HALF_UP)
        remaining -= take
    if remaining > 0:
        raise ValueError("refund exceeds refundable payments")

    return Refund(
        to_payments=amounts,
        gross_19=g19,
        vat_19=_vat(g19, 19),
        gross_7=g7,
        vat_7=_vat(g7, 7),
    )
