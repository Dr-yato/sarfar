from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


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


def _cents(d: Decimal) -> int:
    return int((Decimal(d) * 100).quantize(Decimal(1), rounding=ROUND_HALF_UP))


def _money(c: int) -> Decimal:
    return Decimal(c).scaleb(-2)


def _distribute(total: int, weights: list[int]) -> list[int]:
    n = len(weights)
    w_sum = sum(weights)
    if w_sum == 0:
        weights = [1] * n
        w_sum = n
    floors = [total * w // w_sum for w in weights]
    rems = [total * w % w_sum for w in weights]
    missing = total - sum(floors)
    order = sorted(range(n), key=lambda i: (-rems[i], i))
    for i in order[:missing]:
        floors[i] += 1
    return floors


def settle_order(items: list[Item], voucher: Decimal) -> Settlement:
    """`items` are the order's items in the order they were added to the basket. `voucher` is
    the voucher amount in EUR (0 for none). All amounts are EUR."""
    values: dict[int, Decimal] = {}
    for it in items:
        values[it.seller_id] = values.get(it.seller_id, Decimal(0)) + it.quantity * it.unit_price
    ids = sorted(values)
    vals = [_cents(values[s]) for s in ids]
    total = sum(vals)
    v_cents = _cents(voucher)

    vshares = _distribute(v_cents, vals)
    paid_each = [v - s for v, s in zip(vals, vshares)]
    paid = total - v_cents

    fee = (paid * 12 + 500) // 1000 + 25
    fshares = _distribute(fee, paid_each)

    lines = []
    total_comm = 0
    for i, sid in enumerate(ids):
        comm = max(200, (vals[i] * 15 + 50) // 100)
        total_comm += comm
        payout = vals[i] - comm - fshares[i]
        lines.append(SellerLine(sid, _money(vshares[i]), _money(comm),
                                _money(fshares[i]), _money(payout)))
    return Settlement(lines, _money(fee), _money(total_comm - v_cents))
