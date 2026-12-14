from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext
from fractions import Fraction
import math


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


def _from_cents(c: int) -> Decimal:
    return Decimal(c).scaleb(-2)


def _split_cents(total: int, weights: list[Fraction], seller_ids: list[int]) -> list[int]:
    """Split an integer number of cents in proportion to weights, using floor and then
    largest-remainder allocation (ties go to the lower seller number)."""
    n = len(weights)
    if n == 0:
        return []
    total_weight = sum(weights, Fraction(0))
    if total_weight <= 0:
        weights = [Fraction(1)] * n
        total_weight = Fraction(n)
    exact = [Fraction(total) * w / total_weight for w in weights]
    shares = [math.floor(e) for e in exact]
    leftover = total - sum(shares)
    order = sorted(range(n), key=lambda i: (-(exact[i] - shares[i]), seller_ids[i]))
    for i in order[:leftover]:
        shares[i] += 1
    return shares


def settle_order(items: list[Item], voucher: Decimal) -> Settlement:
    """`items` are the order's items in the order they were added to the basket. `voucher` is
    the voucher amount in EUR (0 for none). All amounts are EUR."""
    with localcontext() as ctx:
        ctx.prec = 60

        voucher = Decimal(voucher)

        values: dict[int, Decimal] = {}
        for item in items:
            line_value = Decimal(item.quantity) * Decimal(item.unit_price)
            values[item.seller_id] = values.get(item.seller_id, Decimal(0)) + line_value

        gross = sum(values.values(), Decimal(0))
        if voucher < 0:
            raise ValueError("voucher cannot be negative")
        if voucher > gross:
            raise ValueError("voucher cannot exceed the order")

        sellers = sorted(values)

        # Voucher shares, in proportion to item value.
        voucher_cents = int(voucher * 100)
        voucher_shares = _split_cents(
            voucher_cents,
            [Fraction(values[s]) for s in sellers],
            sellers,
        )

        # Commission: 15% rounded commercially, at least 2.00 per seller.
        commissions: list[Decimal] = []
        for s in sellers:
            raw = (values[s] * Decimal("0.15")).quantize(_CENT, rounding=ROUND_HALF_UP)
            commissions.append(max(raw, Decimal("2.00")))

        # What the customer paid for each seller's items.
        paid_weights = [
            Fraction(values[s]) - Fraction(vs, 100)
            for s, vs in zip(sellers, voucher_shares)
        ]

        # Payment fee: 1.2% of the amount paid, rounded commercially, plus 0.25.
        paid_total = gross - voucher
        fee = (paid_total * Decimal("0.012")).quantize(_CENT, rounding=ROUND_HALF_UP) + Decimal("0.25")
        fee_cents = int(fee * 100)
        fee_shares = _split_cents(fee_cents, paid_weights, sellers)

        lines: list[SellerLine] = []
        for i, s in enumerate(sellers):
            voucher_share = _from_cents(voucher_shares[i])
            fee_share = _from_cents(fee_shares[i])
            commission = commissions[i]
            payout = (values[s] - commission - fee_share).quantize(_CENT)
            lines.append(
                SellerLine(
                    seller_id=s,
                    voucher_share=voucher_share,
                    commission=commission,
                    fee_share=fee_share,
                    payout=payout,
                )
            )

        platform_net = (sum(commissions, Decimal(0)) - voucher).quantize(_CENT)

        return Settlement(
            sellers=lines,
            payment_fee=fee.quantize(_CENT),
            platform_net=platform_net,
        )
