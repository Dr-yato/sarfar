import math
from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP
from fractions import Fraction


@dataclass
class Item:
    seller_id: int
    quantity: int
    unit_price: Decimal  # EUR, the full price before any voucher


@dataclass
class SellerLine:
    seller_id: int
    voucher_share: Decimal
    commission: Decimal
    fee_share: Decimal
    payout: Decimal


@dataclass
class Settlement:
    sellers: list[SellerLine]  # one per seller, by seller number
    payment_fee: Decimal
    platform_net: Decimal


_CENT = Decimal("0.01")
_MIN_COMMISSION = Decimal("2.00")
_COMMISSION_RATE = Decimal("0.15")
_FEE_RATE = Decimal("0.012")
_FEE_FLAT = Decimal("0.25")


def _round_cent(amount: Decimal) -> Decimal:
    """Commercial rounding (half away from zero) to the cent."""
    return amount.quantize(_CENT, rounding=ROUND_HALF_UP)


def _split(total: Decimal, weights: dict[int, Decimal]) -> dict[int, Decimal]:
    """Split a whole-cent amount in proportion to weights.

    Each share is rounded down to the cent; the cents still missing are handed
    out one at a time to the shares that lost the most in rounding, with ties
    going to the lower seller number. If all weights are zero, the split is
    equal.
    """
    total_cents_exact = Fraction(total) * 100
    if total_cents_exact.denominator != 1:
        raise ValueError("amount must be a whole number of cents")
    total_cents = int(total_cents_exact)

    ids = sorted(weights)
    w = {sid: Fraction(weights[sid]) for sid in ids}
    w_sum = sum(w.values(), Fraction(0))
    if w_sum == 0:
        w = {sid: Fraction(1) for sid in ids}
        w_sum = Fraction(len(ids))

    exact = {sid: Fraction(total_cents) * w[sid] / w_sum for sid in ids}
    floors = {sid: math.floor(exact[sid]) for sid in ids}
    leftover = total_cents - sum(floors.values())

    order = sorted(ids, key=lambda sid: (-(exact[sid] - floors[sid]), sid))
    for sid in order[:leftover]:
        floors[sid] += 1

    return {sid: Decimal(floors[sid]).scaleb(-2) for sid in ids}


def settle_order(items: list[Item], voucher: Decimal) -> Settlement:
    """`items` are the order's items in the order they were added to the basket. `voucher` is
    the voucher amount in EUR (0 for none). All amounts are EUR."""
    if not items:
        raise ValueError("order has no items")
    voucher = Decimal(voucher)
    if voucher < 0:
        raise ValueError("voucher must not be negative")

    values: dict[int, Decimal] = {}
    for item in items:
        if item.quantity < 0 or item.unit_price < 0:
            raise ValueError("quantity and unit price must not be negative")
        line_value = item.quantity * Decimal(item.unit_price)
        values[item.seller_id] = values.get(item.seller_id, Decimal("0")) + line_value

    order_total = sum(values.values(), Decimal("0"))
    if voucher > order_total:
        raise ValueError("voucher must not exceed the order total")

    voucher_shares = _split(voucher, values)

    commissions = {
        sid: max(_round_cent(values[sid] * _COMMISSION_RATE), _MIN_COMMISSION)
        for sid in values
    }

    customer_paid = order_total - voucher
    payment_fee = _round_cent(customer_paid * _FEE_RATE) + _FEE_FLAT

    paid_for_items = {sid: values[sid] - voucher_shares[sid] for sid in values}
    fee_shares = _split(payment_fee, paid_for_items)

    sellers: list[SellerLine] = []
    for sid in sorted(values):
        payout = values[sid] - commissions[sid] - fee_shares[sid]
        sellers.append(
            SellerLine(
                seller_id=sid,
                voucher_share=voucher_shares[sid],
                commission=commissions[sid],
                fee_share=fee_shares[sid],
                payout=payout,
            )
        )

    platform_net = sum(commissions.values(), Decimal("0")) - voucher

    return Settlement(
        sellers=sellers,
        payment_fee=payment_fee,
        platform_net=platform_net,
    )
