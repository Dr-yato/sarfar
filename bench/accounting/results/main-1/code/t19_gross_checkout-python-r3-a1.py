from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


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


_CENT = Decimal("0.01")


def _r(x: Decimal) -> Decimal:
    return x.quantize(_CENT, rounding=ROUND_HALF_UP)


def checkout(items: list[CartItem], coupon_pct: Decimal, voucher: Decimal, shipping_fee: Decimal, gift_card: Decimal) -> CheckoutResult:
    """`coupon_pct` is the coupon in percent (0 for none). `voucher` is the fixed-amount discount
    voucher, `shipping_fee` the gross shipping fee and `gift_card` the gift card balance; each is
    EUR and 0 when there is none. Every amount in the result is in EUR."""
    g19 = Decimal(0)
    g7 = Decimal(0)
    for it in items:
        line = it.unit_price * it.quantity
        if it.vat_rate == 19:
            g19 += line
        elif it.vat_rate == 7:
            g7 += line
        else:
            raise ValueError("unsupported VAT rate")

    coupon_pct = Decimal(coupon_pct)
    g19 = _r(g19)
    g7 = _r(g7)
    g19 -= _r(g19 * coupon_pct / 100)
    g7 -= _r(g7 * coupon_pct / 100)

    goods = g19 + g7
    v = max(Decimal(voucher), Decimal(0))
    v = min(v, goods)
    if goods > 0 and v > 0:
        share7 = _r(v * g7 / goods)
        share19 = v - share7
    else:
        share7 = Decimal(0)
        share19 = Decimal(0)
    g19 -= share19
    g7 -= share7

    goods = g19 + g7
    shipping = Decimal(0) if goods >= Decimal("50.00") else Decimal(shipping_fee)
    gross19 = g19 + shipping
    gross7 = g7

    vat19 = _r(gross19 * 19 / 119)
    vat7 = _r(gross7 * 7 / 107)
    net19 = gross19 - vat19
    net7 = gross7 - vat7

    total = gross19 + gross7
    gc = max(Decimal(gift_card), Decimal(0))
    to_pay = total - min(gc, total)

    return CheckoutResult(
        net_19=net19,
        vat_19=vat19,
        net_7=net7,
        vat_7=vat7,
        total=total,
        to_pay=to_pay,
    )
