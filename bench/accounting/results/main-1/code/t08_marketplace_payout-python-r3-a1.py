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
    return int((d * 100).quantize(Decimal("1"), rounding=ROUND_HALF_UP))


def _money(c: int) -> Decimal:
    return Decimal(c).scaleb(-2)


def _split(amount: int, weights: list[int], ids: list[int]) -> list[int]:
    total = sum(weights)
    floors = []
    losses = []
    for w in weights:
        if total == 0:
            floors.append(0)
            losses.append(0)
        else:
            q, r = divmod(amount * w, total)
            floors.append(q)
            losses.append(r)
    remaining = amount - sum(floors)
    order = sorted(range(len(weights)), key=lambda i: (-losses[i], ids[i]))
    for k in range(remaining):
        floors[order[k % len(order)]] += 1
    return floors


def settle_order(items: list[Item], voucher: Decimal) -> Settlement:
    """`items` are the order's items in the order they were added to the basket. `voucher` is
    the voucher amount in EUR (0 for none). All amounts are EUR."""
    values: dict[int, int] = {}
    for it in items:
        values[it.seller_id] = values.get(it.seller_id, 0) + _cents(it.unit_price * it.quantity)
    ids = sorted(values)
    vals = [values[s] for s in ids]
    total = sum(vals)
    v_cents = _cents(voucher)

    vshares = _split(v_cents, vals, ids)
    paid_each = [v - s for v, s in zip(vals, vshares)]
    paid = total - v_cents

    fee = (paid * 12 + 500) // 1000 + 25
    fshares = _split(fee, paid_each, ids)

    lines = []
    commission_total = 0
    for i, sid in enumerate(ids):
        comm = max((vals[i] * 15 + 50) // 100, 200)
        commission_total += comm
        payout = vals[i] - comm - fshares[i]
        lines.append(SellerLine(sid, _money(vshares[i]), _money(comm),
                                _money(fshares[i]), _money(payout)))
    net = commission_total - v_cents
    return Settlement(lines, _money(fee), _money(net))
