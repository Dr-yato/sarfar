from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, ROUND_FLOOR

CENT = Decimal("0.01")


@dataclass
class Item:
    seller_id: int
    quantity: int
    unit_price: Decimal


@dataclass
class SellerLine:
    seller_id: int
    voucher_share: Decimal
    commission: Decimal
    fee_share: Decimal
    payout: Decimal


@dataclass
class Settlement:
    sellers: list[SellerLine]
    payment_fee: Decimal
    platform_net: Decimal


def r2(d: Decimal) -> Decimal:
    return d.quantize(CENT, rounding=ROUND_HALF_UP)


def split(total: Decimal, weights: list[Decimal]) -> list[Decimal]:
    """Shares rounded down to the cent; the missing cents go one each to the largest rounding
    losses, ties to the earlier weight (the lower seller number)."""
    base = sum(weights)
    if total == 0 or base == 0:
        return [Decimal("0.00")] * len(weights)
    exact = [total * w / base for w in weights]
    shares = [e.quantize(CENT, rounding=ROUND_FLOOR) for e in exact]
    missing = int((total - sum(shares)) / CENT)
    order = sorted(range(len(weights)), key=lambda i: (-(exact[i] - shares[i]), i))
    for i in order[:missing]:
        shares[i] += CENT
    return shares


def settle_order(items: list[Item], voucher: Decimal) -> Settlement:
    value: dict[int, Decimal] = {}
    for it in items:
        value[it.seller_id] = value.get(it.seller_id, Decimal("0.00")) + it.quantity * it.unit_price
    ids = sorted(value)
    values = [value[s] for s in ids]
    vshares = split(voucher, values)
    paid = [v - s for v, s in zip(values, vshares)]
    fee = r2(sum(paid) * Decimal("0.012")) + Decimal("0.25")
    fshares = split(fee, paid)
    lines = []
    commissions = Decimal("0.00")
    for s, v, vs, fs in zip(ids, values, vshares, fshares):
        c = max(r2(v * Decimal("0.15")), Decimal("2.00"))
        commissions += c
        lines.append(SellerLine(s, vs, c, fs, v - c - fs))
    return Settlement(lines, fee, commissions - voucher)
