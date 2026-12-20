from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")


@dataclass
class CartItem:
    quantity: int
    unit_price: Decimal  # EUR, gross (VAT included)
    vat_rate: int        # 19 or 7


@dataclass
class CheckoutResult:
    net_19: Decimal
    vat_19: Decimal
    net_7: Decimal
    vat_7: Decimal
    total: Decimal       # invoice total, gross
    to_pay: Decimal      # still to pay after the gift card


def _r(x: Decimal) -> Decimal:
    return x.quantize(CENT, rounding=ROUND_HALF_UP)


def checkout(items: list[CartItem], coupon_pct: Decimal, voucher: Decimal, shipping_fee: Decimal, gift_card: Decimal) -> CheckoutResult:
    """`coupon_pct` is the coupon in percent (0 for none). `voucher` is the fixed-amount discount
    voucher, `shipping_fee` the gross shipping fee and `gift_card` the gift card balance; each is
    EUR and 0 when there is none. Every amount in the result is in EUR."""
    g19 = Decimal(0)
    g7 = Decimal(0)
    for it in items:
        amount = Decimal(it.unit_price) * it.quantity
        if it.vat_rate == 19:
            g19 += amount
        elif it.vat_rate == 7:
            g7 += amount
        else:
            raise ValueError("unsupported VAT rate")

    coupon_pct = Decimal(coupon_pct)
    voucher = Decimal(voucher)
    shipping_fee = Decimal(shipping_fee)
    gift_card = Decimal(gift_card)

    # Coupon per rate
    g19 = g19 - _r(g19 * coupon_pct / 100)
    g7 = g7 - _r(g7 * coupon_pct / 100)

    # Voucher split
    goods = g19 + g7
    used = min(max(voucher, Decimal(0)), goods)
    if goods > 0 and used > 0:
        share7 = _r(g7 * used / goods)
        share19 = used - share7
    else:
        share7 = Decimal(0)
        share19 = Decimal(0)
    g19 -= share19
    g7 -= share7

    goods_after = g19 + g7
    shipping = Decimal(0) if goods_after >= Decimal("50.00") else shipping_fee

    gross19 = g19 + shipping
    gross7 = g7

    vat19 = _r(gross19 * 19 / 119)
    vat7 = _r(gross7 * 7 / 107)
    net19 = gross19 - vat19
    net7 = gross7 - vat7

    total = gross19 + gross7
    to_pay = total - min(max(gift_card, Decimal(0)), total)

    return CheckoutResult(
        net_19=net19,
        vat_19=vat19,
        net_7=net7,
        vat_7=vat7,
        total=total,
        to_pay=to_pay,
    )
