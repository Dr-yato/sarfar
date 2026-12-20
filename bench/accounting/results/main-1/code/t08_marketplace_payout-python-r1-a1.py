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


def _split(total_cents: int, weights: dict) -> dict:
    ids = sorted(weights)
    total_w = sum(weights.values(), Fraction(0))
    if total_w == 0:
        weights = {i: Fraction(1) for i in ids}
        total_w = Fraction(len(ids))
    floors = {}
    rems = {}
    for i in ids:
        exact = Fraction(total_cents) * weights[i] / total_w
        f = exact.numerator // exact.denominator
        floors[i] = f
        rems[i] = exact - f
    missing = total_cents - sum(floors.values())
    order = sorted(ids, key=lambda i: (-rems[i], i))
    for k in range(missing):
        floors[order[k]] += 1
    return floors


def _to_dec(cents: int) -> Decimal:
    return Decimal(cents).scaleb(-2)


def _frac(d: Decimal) -> Fraction:
    return Fraction(d)


def settle_order(items: list[Item], voucher: Decimal) -> Settlement:
    values: dict[int, Decimal] = {}
    for it in items:
        values[it.seller_id] = values.get(it.seller_id, Decimal(0)) + it.unit_price * it.quantity
    ids = sorted(values)

    voucher = Decimal(voucher)
    voucher_cents = int((voucher * 100).to_integral_value(rounding=ROUND_HALF_UP))
    vshares = _split(voucher_cents, {i: _frac(values[i]) for i in ids})
    vdec = {i: _to_dec(vshares[i]) for i in ids}

    total_value = sum(values.values(), Decimal(0))
    paid = total_value - _to_dec(voucher_cents)

    with_fee = (paid * Decimal("0.012")).quantize(CENT, rounding=ROUND_HALF_UP) + Decimal("0.25")
    fee_cents = int((with_fee * 100).to_integral_value(rounding=ROUND_HALF_UP))
    fshares = _split(fee_cents, {i: _frac(values[i] - vdec[i]) for i in ids})

    lines = []
    total_comm = Decimal(0)
    for i in ids:
        comm = (values[i] * Decimal("0.15")).quantize(CENT, rounding=ROUND_HALF_UP)
        comm = max(comm, Decimal("2.00"))
        fee = _to_dec(fshares[i])
        payout = values[i] - comm - fee
        total_comm += comm
        lines.append(SellerLine(i, vdec[i], comm, fee, payout))

    net = total_comm - _to_dec(voucher_cents)
    return Settlement(lines, _to_dec(fee_cents), net)
