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
_PRIORITY = ["card", "gift_card", "store_credit"]


def _q(d: Decimal) -> Decimal:
    return d.quantize(_CENT, rounding=ROUND_HALF_UP)


def _vat(gross: Decimal, rate: int) -> Decimal:
    return _q(gross * rate / Decimal(100 + rate))


def refund_return(lines: list[OrderLine], shipping: Decimal, payments: list[Payment]) -> Refund:
    """`shipping` is what the customer paid for shipping, in EUR including VAT (0.00 if free).
    Raise ValueError for an error."""
    if shipping < 0:
        raise ValueError("negative shipping")

    gross = {19: Decimal("0"), 7: Decimal("0")}
    all_back = True
    any_now = False
    for ln in lines:
        if ln.vat_rate not in (19, 7):
            raise ValueError("invalid VAT rate")
        if ln.unit_price < 0:
            raise ValueError("negative price")
        if ln.quantity < 0 or ln.returned_before < 0 or ln.returned_now < 0:
            raise ValueError("negative quantity")
        if ln.returned_before + ln.returned_now > ln.quantity:
            raise ValueError("more units returned than remaining")
        if ln.returned_now > 0:
            any_now = True
        if ln.returned_before + ln.returned_now != ln.quantity:
            all_back = False
        gross[ln.vat_rate] += ln.unit_price * ln.returned_now

    if any_now and all_back:
        gross[19] += shipping

    g19 = _q(gross[19])
    g7 = _q(gross[7])
    total = g19 + g7

    seen = set()
    for p in payments:
        if p.method not in _PRIORITY:
            raise ValueError("unknown payment method")
        if p.method in seen:
            raise ValueError("duplicate payment method")
        seen.add(p.method)
        if p.paid < 0 or p.refunded_before < 0:
            raise ValueError("negative payment amount")

    result = [Decimal("0.00") for _ in payments]
    remaining = total
    for method in _PRIORITY:
        for i, p in enumerate(payments):
            if p.method == method:
                cap = max(p.paid - p.refunded_before, Decimal("0"))
                amt = min(cap, remaining)
                result[i] = _q(amt)
                remaining -= amt
    if remaining > 0:
        raise ValueError("refund exceeds refundable payments")

    return Refund(
        to_payments=result,
        gross_19=g19,
        vat_19=_vat(g19, 19),
        gross_7=g7,
        vat_7=_vat(g7, 7),
    )
