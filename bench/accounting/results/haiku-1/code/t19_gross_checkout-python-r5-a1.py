from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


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
_ZERO = Decimal("0")
_FREE_SHIPPING_THRESHOLD = Decimal("50.00")


def _commercial(amount: Decimal) -> Decimal:
    """Round to the cent, halves away from zero (commercial rounding)."""
    return amount.quantize(_CENT, rounding=ROUND_HALF_UP)


def _vat_from_gross(gross: Decimal, rate: int) -> Decimal:
    """VAT contained in a gross amount: gross * rate / (100 + rate)."""
    return _commercial(gross * Decimal(rate) / Decimal(100 + rate))


def checkout(items: list[CartItem], coupon_pct: Decimal, voucher: Decimal, shipping_fee: Decimal, gift_card: Decimal) -> CheckoutResult:
    """`coupon_pct` is the coupon in percent (0 for none). `voucher` is the fixed-amount discount
    voucher, `shipping_fee` the gross shipping fee and `gift_card` the gift card balance; each is
    EUR and 0 when there is none. Every amount in the result is in EUR."""
    for item in items:
        if item.vat_rate not in (19, 7):
            raise ValueError(f"unsupported VAT rate: {item.vat_rate}")

    with localcontext() as ctx:
        ctx.prec = 50

        # Goods totals (gross) per VAT rate.
        goods_19 = _ZERO
        goods_7 = _ZERO
        for item in items:
            line = Decimal(item.quantity) * item.unit_price
            if item.vat_rate == 19:
                goods_19 += line
            else:
                goods_7 += line

        # Coupon: percentage of the goods at each rate, rounded to the cent, taken off.
        pct = Decimal(coupon_pct) if coupon_pct else _ZERO
        coupon_19 = _commercial(goods_19 * pct / Decimal(100))
        coupon_7 = _commercial(goods_7 * pct / Decimal(100))
        after_19 = goods_19 - coupon_19
        after_7 = goods_7 - coupon_7

        # Voucher: fixed amount, capped at the goods after the coupon, split by share of goods.
        goods_after_coupon = after_19 + after_7
        voucher_amount = max(Decimal(voucher), _ZERO)
        used = min(voucher_amount, goods_after_coupon)
        if goods_after_coupon > _ZERO:
            share_7 = _commercial(used * after_7 / goods_after_coupon)
        else:
            share_7 = _ZERO
        share_19 = used - share_7
        after_19 -= share_19
        after_7 -= share_7

        # Shipping: free when goods after coupon and voucher reach 50.00 or more; invoiced at 19%.
        goods_final = after_19 + after_7
        if goods_final >= _FREE_SHIPPING_THRESHOLD:
            shipping = _ZERO
        else:
            shipping = Decimal(shipping_fee)

        # Invoice gross totals per rate.
        gross_19 = after_19 + shipping
        gross_7 = after_7
        total = gross_19 + gross_7

        # VAT per rate on invoice totals; net is gross less VAT.
        vat_19 = _vat_from_gross(gross_19, 19)
        vat_7 = _vat_from_gross(gross_7, 7)
        net_19 = gross_19 - vat_19
        net_7 = gross_7 - vat_7

        # Gift card: a means of payment, pays as much of the invoice as it can.
        balance = max(Decimal(gift_card), _ZERO)
        applied = min(balance, total)
        to_pay = total - applied

    return CheckoutResult(
        net_19=net_19,
        vat_19=vat_19,
        net_7=net_7,
        vat_7=vat_7,
        total=total,
        to_pay=to_pay,
    )
