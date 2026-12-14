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
_COMMISSION_RATE = Decimal("0.15")
_MIN_COMMISSION = Decimal("2.00")
_FEE_RATE = Decimal("0.012")
_FEE_FIXED = Decimal("0.25")


def _apportion(total: Decimal, weights: dict[int, Decimal]) -> dict[int, Decimal]:
    """Split `total` (EUR) across keys in proportion to `weights`, to the cent.

    Each share is rounded down to the cent; the cents still missing are handed out
    one at a time to the shares that lost the most in rounding, ties going to the
    lower key (seller number).
    """
    keys = sorted(weights)
    if not keys:
        return {}

    wsum = sum((weights[k] for k in keys), Decimal(0))
    if wsum == 0:
        w = {k: Decimal(1) for k in keys}
        wsum = Decimal(len(keys))
    else:
        w = weights

    total_cents = Fraction(total) * 100
    exact = {k: total_cents * Fraction(w[k]) / Fraction(wsum) for k in keys}
    floors = {k: math.floor(exact[k]) for k in keys}
    leftover = int(total_cents) - sum(floors.values())

    # Largest loss first; ties broken by lower seller number.
    order = sorted(keys, key=lambda k: (-(exact[k] - floors[k]), k))
    for k in order[:leftover]:
        floors[k] += 1

    return {k: Decimal(floors[k]).scaleb(-2) for k in keys}


def settle_order(items: list[Item], voucher: Decimal) -> Settlement:
    """`items` are the order's items in the order they were added to the basket. `voucher` is
    the voucher amount in EUR (0 for none). All amounts are EUR."""
    voucher = Decimal(voucher)

    # Item value per seller.
    totals: dict[int, Decimal] = {}
    for it in items:
        value = Decimal(it.quantity) * Decimal(it.unit_price)
        totals[it.seller_id] = totals.get(it.seller_id, Decimal(0)) + value

    order_value = sum(totals.values(), Decimal(0))
    if voucher < 0:
        raise ValueError("voucher must not be negative")
    if voucher > order_value:
        raise ValueError("voucher must not exceed the order value")

    sellers = sorted(totals)

    # Voucher shares, in proportion to item value.
    voucher_shares = _apportion(voucher, {s: totals[s] for s in sellers})

    # Commission: 15% of item value, commercially rounded, at least 2.00.
    commissions: dict[int, Decimal] = {}
    for s in sellers:
        raw = (totals[s] * _COMMISSION_RATE).quantize(_CENT, rounding=ROUND_HALF_UP)
        commissions[s] = max(raw, _MIN_COMMISSION).quantize(_CENT)

    # Payment fee on what the customer paid.
    paid_total = order_value - voucher
    payment_fee = (
        (paid_total * _FEE_RATE).quantize(_CENT, rounding=ROUND_HALF_UP) + _FEE_FIXED
    ).quantize(_CENT)

    # Fee split in proportion to what the customer paid for each seller's items.
    paid_by_seller = {s: totals[s] - voucher_shares[s] for s in sellers}
    fee_shares = _apportion(payment_fee, paid_by_seller)

    lines: list[SellerLine] = []
    for s in sellers:
        item_value = totals[s].quantize(_CENT)
        payout = (item_value - commissions[s] - fee_shares[s]).quantize(_CENT)
        lines.append(
            SellerLine(
                seller_id=s,
                voucher_share=voucher_shares[s],
                commission=commissions[s],
                fee_share=fee_shares[s],
                payout=payout,
            )
        )

    total_commission = sum(commissions.values(), Decimal(0))
    platform_net = (total_commission - voucher).quantize(_CENT)

    return Settlement(
        sellers=lines,
        payment_fee=payment_fee,
        platform_net=platform_net,
    )
