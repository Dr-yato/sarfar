from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")


@dataclass
class CartItem:
    quantity: int
    unit_price: Decimal
    vat_rate: int


@dataclass
class CheckoutResult:
    net_19: Decimal
    vat_19: Decimal
    net_7: Decimal
    vat_7: Decimal
    total: Decimal
    to_pay: Decimal


def r2(x: Decimal) -> Decimal:
    return x.quantize(CENT, rounding=ROUND_HALF_UP)


def checkout(items: list[CartItem], coupon_pct: Decimal, voucher: Decimal, shipping_fee: Decimal, gift_card: Decimal) -> CheckoutResult:
    goods = {19: Decimal("0.00"), 7: Decimal("0.00")}
    for it in items:
        goods[it.vat_rate] += it.quantity * it.unit_price
    after = {r: goods[r] - r2(goods[r] * coupon_pct / 100) for r in goods}
    all_goods = after[19] + after[7]
    used = min(voucher, all_goods)
    v7 = r2(used * after[7] / all_goods) if all_goods > 0 else Decimal("0.00")
    v19 = used - v7
    gross = {19: after[19] - v19, 7: after[7] - v7}
    if gross[19] + gross[7] < Decimal("50.00"):
        gross[19] += shipping_fee
    vat = {r: r2(gross[r] * r / (100 + r)) for r in gross}
    total = gross[19] + gross[7]
    to_pay = max(total - gift_card, Decimal("0.00"))
    return CheckoutResult(gross[19] - vat[19], vat[19], gross[7] - vat[7], vat[7], total, to_pay)
