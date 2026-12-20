from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


ALLOCATION_ORDER = ("card", "gift_card", "store_credit")
CENT = Decimal("0.01")
ZERO = Decimal("0.00")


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


def _vat_part(gross: Decimal, rate: int) -> Decimal:
    """VAT contained in a gross amount: gross * rate / (100 + rate), rounded to the cent."""
    with localcontext() as ctx:
        ctx.prec = 50
        raw = gross * rate / (100 + rate)
        return raw.quantize(CENT, rounding=ROUND_HALF_UP)


def refund_return(lines: list[OrderLine], shipping: Decimal, payments: list[Payment]) -> Refund:
    """`shipping` is what the customer paid for shipping, in EUR including VAT (0.00 if free).
    Raise ValueError for an error."""
    if shipping < 0:
        raise ValueError("shipping must not be negative")

    seen_methods: set[str] = set()
    for p in payments:
        if p.method not in ALLOCATION_ORDER:
            raise ValueError(f"unknown payment method: {p.method!r}")
        if p.method in seen_methods:
            raise ValueError(f"payment method listed more than once: {p.method!r}")
        seen_methods.add(p.method)
        if p.paid < 0 or p.refunded_before < 0:
            raise ValueError("payment amounts must not be negative")
        if p.refunded_before > p.paid:
            raise ValueError(f"more refunded to {p.method!r} than was paid with it")

    gross_by_rate: dict[int, Decimal] = {19: ZERO, 7: ZERO}
    units_now = 0
    whole_order_back = True

    for line in lines:
        if line.vat_rate not in (19, 7):
            raise ValueError(f"unsupported VAT rate: {line.vat_rate}")
        if line.unit_price < 0:
            raise ValueError("unit price must not be negative")
        if line.quantity < 0 or line.returned_before < 0 or line.returned_now < 0:
            raise ValueError("quantities must not be negative")
        if line.returned_before + line.returned_now > line.quantity:
            raise ValueError("cannot return more units of a line than the customer has left")

        gross_by_rate[line.vat_rate] += line.unit_price * line.returned_now
        units_now += line.returned_now
        if line.returned_before + line.returned_now < line.quantity:
            whole_order_back = False

    # Shipping is refunded only when this return brings the whole order back.
    if units_now > 0 and whole_order_back:
        gross_by_rate[19] += shipping

    gross_19 = gross_by_rate[19]
    gross_7 = gross_by_rate[7]
    total = gross_19 + gross_7

    # Allocate: card first, then gift card, then store credit.
    capacity: dict[str, Decimal] = {p.method: p.paid - p.refunded_before for p in payments}
    amounts: dict[str, Decimal] = {}
    to_refund = total
    for method in ALLOCATION_ORDER:
        if method not in capacity:
            continue
        take = min(capacity[method], to_refund)
        amounts[method] = take
        to_refund -= take

    if to_refund > 0:
        raise ValueError("refund exceeds the amount still available on the order's payments")

    to_payments = [amounts.get(p.method, ZERO) for p in payments]

    return Refund(
        to_payments=to_payments,
        gross_19=gross_19,
        vat_19=_vat_part(gross_19, 19),
        gross_7=gross_7,
        vat_7=_vat_part(gross_7, 7),
    )
