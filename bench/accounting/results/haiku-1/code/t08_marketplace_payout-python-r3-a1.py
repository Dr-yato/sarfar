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


def _to_cents(amount: Decimal) -> int:
    cents = Decimal(amount).scaleb(2)
    if cents != cents.to_integral_value():
        raise ValueError("amount has a fractional cent")
    return int(cents)


def _cents_to_decimal(cents: int) -> Decimal:
    return Decimal(cents).scaleb(-2)


def _split(total: int, weights: list[int]) -> list[int]:
    """Split `total` cents in proportion to `weights`, using exact arithmetic.
    Each share is rounded down; the cents still missing go one at a time to the
    shares that lost the most in rounding, ties going to the lower index."""
    n = len(weights)
    if n == 0:
        return []
    wsum = sum(weights)
    if wsum == 0:
        weights = [1] * n
        wsum = n
    exact = [Fraction(total * w, wsum) for w in weights]
    floors = [math.floor(e) for e in exact]
    missing = total - sum(floors)
    by_loss = sorted(range(n), key=lambda i: (-(exact[i] - floors[i]), i))
    for i in by_loss[:missing]:
        floors[i] += 1
    return floors


def settle_order(items: list[Item], voucher: Decimal) -> Settlement:
    """`items` are the order's items in the order they were added to the basket. `voucher` is
    the voucher amount in EUR (0 for none). All amounts are EUR."""
    if not items:
        raise ValueError("order has no items")

    item_cents: dict[int, int] = {}
    for item in items:
        if item.quantity < 0 or item.unit_price < 0:
            raise ValueError("negative quantity or price")
        value = _to_cents(item.unit_price * item.quantity)
        item_cents[item.seller_id] = item_cents.get(item.seller_id, 0) + value

    total_items = sum(item_cents.values())
    voucher_cents = _to_cents(voucher)
    if voucher_cents < 0 or voucher_cents > total_items:
        raise ValueError("voucher must be between 0 and the order total")

    sellers = sorted(item_cents)
    values = [item_cents[s] for s in sellers]

    # Voucher: split in proportion to item value.
    vouchers = _split(voucher_cents, values)

    # Commission: 15% rounded half up to the cent, minimum 2.00 per seller.
    commissions = [max((v * 15 + 50) // 100, 200) for v in values]

    # Payment fee: 1.2% of the customer's payment (rounded half up) plus 0.25.
    paid = [v - vc for v, vc in zip(values, vouchers)]
    paid_total = total_items - voucher_cents
    fee_total = (paid_total * 12 + 500) // 1000 + 25

    # Fee split by what the customer paid for each seller's items.
    fee_weights = paid if sum(paid) > 0 else values
    fees = _split(fee_total, fee_weights)

    lines: list[SellerLine] = []
    for i, seller_id in enumerate(sellers):
        payout = values[i] - commissions[i] - fees[i]
        lines.append(
            SellerLine(
                seller_id=seller_id,
                voucher_share=_cents_to_decimal(vouchers[i]),
                commission=_cents_to_decimal(commissions[i]),
                fee_share=_cents_to_decimal(fees[i]),
                payout=_cents_to_decimal(payout),
            )
        )

    platform_net = sum(commissions) - voucher_cents

    return Settlement(
        sellers=lines,
        payment_fee=_cents_to_decimal(fee_total),
        platform_net=_cents_to_decimal(platform_net),
    )
