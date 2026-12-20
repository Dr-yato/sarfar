from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP
from fractions import Fraction

CENT = Decimal("0.01")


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


def _split(total: int, weights: dict[int, int]) -> dict[int, int]:
    """Split integer cents in proportion to weights, largest-loss rounding,
    ties to the lower seller id."""
    ids = sorted(weights)
    wsum = sum(weights.values())
    if wsum == 0:
        weights = {i: 1 for i in ids}
        wsum = len(ids)
    shares: dict[int, int] = {}
    losses: dict[int, Fraction] = {}
    for i in ids:
        exact = Fraction(total * weights[i], wsum)
        fl = exact.numerator // exact.denominator
        shares[i] = fl
        losses[i] = exact - fl
    missing = total - sum(shares.values())
    order = sorted(ids, key=lambda i: (-losses[i], i))
    for k in range(missing):
        shares[order[k % len(order)]] += 1
    return shares


def _c(cents: int) -> Decimal:
    return Decimal(cents).scaleb(-2).quantize(CENT)


def settle_order(items: list[Item], voucher: Decimal) -> Settlement:
    """`items` are the order's items in the order they were added to the basket. `voucher` is
    the voucher amount in EUR (0 for none). All amounts are EUR."""
    values: dict[int, Decimal] = {}
    for it in items:
        values[it.seller_id] = values.get(it.seller_id, Decimal(0)) + it.quantity * it.unit_price
    if not values:
        return Settlement([], Decimal("0.00"), -Decimal(voucher).quantize(CENT, rounding=ROUND_HALF_UP))

    val_c = {
        s: int((v.quantize(CENT, rounding=ROUND_HALF_UP) * 100).to_integral_value())
        for s, v in values.items()
    }
    voucher_c = int((Decimal(voucher).quantize(CENT, rounding=ROUND_HALF_UP) * 100).to_integral_value())
    total_c = sum(val_c.values())

    comm_c: dict[int, int] = {}
    for s, vc in val_c.items():
        com = (Decimal(vc) * Decimal("0.15")).quantize(Decimal("1"), rounding=ROUND_HALF_UP)
        comm_c[s] = max(int(com), 200)

    vshare = _split(voucher_c, val_c)
    paid = {s: val_c[s] - vshare[s] for s in val_c}
    paid_total = total_c - voucher_c

    fee_c = int((Decimal(paid_total) * Decimal("0.012")).quantize(Decimal("1"), rounding=ROUND_HALF_UP)) + 25
    fshare = _split(fee_c, paid)

    lines = []
    for s in sorted(val_c):
        payout = val_c[s] - comm_c[s] - fshare[s]
        lines.append(SellerLine(s, _c(vshare[s]), _c(comm_c[s]), _c(fshare[s]), _c(payout)))

    net = sum(comm_c.values()) - voucher_c
    return Settlement(lines, _c(fee_c), _c(net))
