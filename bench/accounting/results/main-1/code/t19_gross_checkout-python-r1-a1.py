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


CENT = Decimal("0.01")


def _r(x: Decimal) -> Decimal:
    return x.quantize(CENT, rounding=ROUND_HALF_UP)


def checkout(items: list[CartItem], coupon_pct: Decimal, voucher: Decimal, shipping_fee: Decimal, gift_card: Decimal) -> CheckoutResult:
    """`coupon_pct` is the coupon in percent (0 for none). `voucher` is the fixed-amount discount
    voucher, `shipping_fee` the gross shipping fee and `gift_card` the gift card balance; each is
    EUR and 0 when there is none. Every amount in the result is in EUR."""
    g19 = Decimal(0)
    g7 = Decimal(0)
    for it in items:
        amt = it.unit_price * it.quantity
        if it.vat_rate == 19:
            g19 += amt
        elif it.vat_rate == 7:
            g7 += amt
        else:
            raise ValueError("unsupported VAT rate")
    g19 = _r(g19)
    g7 = _r(g7)

    pct = Decimal(coupon_pct)
    g19 -= _r(g19 * pct / 100)
    g7 -= _r(g7 * pct / 100)

    goods = g19 + g7
    v = min(max(Decimal(voucher), Decimal(0)), goods)
    if goods > 0 and v > 0:
        s7 = _r(v * g7 / goods)
        s19 = v - s7
    else:
        s7 = Decimal(0)
        s19 = Decimal(0)
    g19 -= s19
    g7 -= s7

    goods_after = g19 + g7
    shipping = Decimal(0) if goods_after >= Decimal("50.00") else Decimal(shipping_fee)

    gross19 = g19 + shipping
    gross7 = g7

    vat19 = _r(gross19 * 19 / Decimal(119))
    vat7 = _r(gross7 * 7 / Decimal(107))
    net19 = gross19 - vat19
    net7 = gross7 - vat7
    total = gross19 + gross7
    gift = max(Decimal(gift_card), Decimal(0))
    to_pay = total - min(gift, total)

    return CheckoutResult(
        net_19=_r(net19),
        vat_19=vat19,
        net_7=_r(net7),
        vat_7=vat7,
        total=_r(total),
        to_pay=_r(to_pay),
    )
