from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext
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


CENT = Decimal("0.01")


def _round(d: Decimal) -> Decimal:
    with localcontext() as ctx:
        ctx.prec = 60
        return d.quantize(CENT, rounding=ROUND_HALF_UP)


def _allocate(total: Decimal, weights: list[Fraction]) -> list[Decimal]:
    """Split total (in cents) proportionally; list is in seller-number order."""
    n = len(weights)
    total_c = int(_round(total) * 100)
    sw = sum(weights)
    if sw == 0:
        weights = [Fraction(1)] * n
        sw = Fraction(n)
    exact = [Fraction(total_c) * w / sw for w in weights]
    floors = [e.numerator // e.denominator for e in exact]
    missing = total_c - sum(floors)
    order = sorted(range(n), key=lambda i: (-(exact[i] - floors[i]), i))
    for k in range(missing):
        floors[order[k % n]] += 1
    return [Decimal(f) / 100 for f in floors]


def settle_order(items: list[Item], voucher: Decimal) -> Settlement:
    values: dict[int, Decimal] = {}
    for it in items:
        values[it.seller_id] = values.get(it.seller_id, Decimal(0)) + it.quantity * it.unit_price
    ids = sorted(values)
    vals = [values[i] for i in ids]
    voucher = Decimal(voucher)

    total_value = sum(vals, Decimal(0))
    fv = [Fraction(v) for v in vals]
    vshares = _allocate(voucher, fv)

    commissions = []
    for v in vals:
        c = _round(v * Decimal("0.15"))
        commissions.append(max(c, Decimal("2.00")))

    paid_total = total_value - voucher
    fee = _round(paid_total * Decimal("0.012")) + Decimal("0.25")

    paid = [Fraction(v - s) for v, s in zip(vals, vshares)]
    if sum(paid) == 0:
        paid = fv
    fshares = _allocate(fee, paid)

    lines = []
    for i, sid in enumerate(ids):
        payout = vals[i] - commissions[i] - fshares[i]
        lines.append(SellerLine(sid, vshares[i], commissions[i], fshares[i], payout))

    net = sum(commissions, Decimal(0)) - voucher
    return Settlement(lines, fee, net)
