import math
from dataclasses import dataclass
from decimal import Decimal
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


_COMMISSION_RATE = Fraction(15, 100)
_MIN_COMMISSION_CENTS = 200
_FEE_RATE = Fraction(12, 1000)
_FEE_FIXED_CENTS = 25
_CENT = Decimal("0.01")


def _to_cents(amount: Decimal | int) -> Fraction:
    """EUR amount as an exact Fraction of cents."""
    return Fraction(amount) * 100


def _round_half_up(x: Fraction) -> int:
    """Round a fraction of cents to whole cents, halves away from zero."""
    if x < 0:
        return -math.floor(-x + Fraction(1, 2))
    return math.floor(x + Fraction(1, 2))


def _allocate(total: int, weights: list[int]) -> list[int]:
    """Split `total` whole cents in proportion to `weights`. Each share is rounded down, then the
    missing cents go one at a time to the share that lost the most in rounding; ties go to the
    earlier index (callers pass weights in seller-number order)."""
    weight_sum = sum(weights)
    if weight_sum == 0:
        return [0] * len(weights)
    exact = [Fraction(total * w, weight_sum) for w in weights]
    floors = [math.floor(e) for e in exact]
    missing = total - sum(floors)
    order = sorted(range(len(weights)), key=lambda i: (-(exact[i] - floors[i]), i))
    for i in order[:missing]:
        floors[i] += 1
    return floors


def _eur(cents: int) -> Decimal:
    return Decimal(cents).scaleb(-2).quantize(_CENT)


def settle_order(items: list[Item], voucher: Decimal) -> Settlement:
    """`items` are the order's items in the order they were added to the basket. `voucher` is
    the voucher amount in EUR (0 for none). All amounts are EUR."""
    if not items:
        raise ValueError("order has no items")

    voucher_cents = _to_cents(voucher)
    if voucher_cents < 0 or voucher_cents.denominator != 1:
        raise ValueError("voucher must be a non-negative whole number of cents")
    voucher_cents = int(voucher_cents)

    # Item value per seller, in whole cents.
    value: dict[int, int] = {}
    for item in items:
        line = _to_cents(item.quantity * item.unit_price)
        if line.denominator != 1:
            raise ValueError("item values must be whole cents")
        value[item.seller_id] = value.get(item.seller_id, 0) + int(line)

    seller_ids = sorted(value)
    values = [value[s] for s in seller_ids]
    total_value = sum(values)
    if voucher_cents > total_value:
        raise ValueError("voucher exceeds the order")

    # Voucher share: split in proportion to item value.
    voucher_shares = _allocate(voucher_cents, values)

    # Commission: 15% of item value, rounded half up, at least 2.00 per seller.
    commissions = [
        max(_round_half_up(Fraction(v) * _COMMISSION_RATE), _MIN_COMMISSION_CENTS)
        for v in values
    ]

    # Payment fee: 1.2% of what the customer paid (rounded half up), plus 0.25.
    # The sellers carry it, split by what the customer paid for each seller's items.
    paid = [v - vs for v, vs in zip(values, voucher_shares)]
    total_paid = sum(paid)
    if total_paid == 0:
        # Nothing was paid, so no payment fee is charged.
        payment_fee = 0
    else:
        payment_fee = _round_half_up(Fraction(total_paid) * _FEE_RATE) + _FEE_FIXED_CENTS
    fee_shares = _allocate(payment_fee, paid)

    lines = []
    for i, seller_id in enumerate(seller_ids):
        payout = values[i] - commissions[i] - fee_shares[i]
        lines.append(
            SellerLine(
                seller_id=seller_id,
                voucher_share=_eur(voucher_shares[i]),
                commission=_eur(commissions[i]),
                fee_share=_eur(fee_shares[i]),
                payout=_eur(payout),
            )
        )

    platform_net = sum(commissions) - voucher_cents

    return Settlement(
        sellers=lines,
        payment_fee=_eur(payment_fee),
        platform_net=_eur(platform_net),
    )
