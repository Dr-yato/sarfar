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
_FREE_SHIPPING_THRESHOLD = Decimal("50.00")


def _commercial(amount: Decimal) -> Decimal:
    """Round to the cent, halves away from zero."""
    return amount.quantize(_CENT, rounding=ROUND_HALF_UP)


def _vat_included(gross: Decimal, rate: int) -> Decimal:
    """VAT contained in a gross amount at the given rate, rounded commercially."""
    return _commercial(gross * rate / (100 + rate))


def checkout(items: list[CartItem], coupon_pct: Decimal, voucher: Decimal, shipping_fee: Decimal, gift_card: Decimal) -> CheckoutResult:
    """`coupon_pct` is the coupon in percent (0 for none). `voucher` is the fixed-amount discount
    voucher, `shipping_fee` the gross shipping fee and `gift_card` the gift card balance; each is
    EUR and 0 when there is none. Every amount in the result is in EUR."""
    with localcontext() as ctx:
        ctx.prec = 50

        coupon_pct = Decimal(coupon_pct)
        voucher = Decimal(voucher)
        shipping_fee = Decimal(shipping_fee)
        gift_card = Decimal(gift_card)

        # Gross goods total per VAT rate.
        goods = {19: Decimal("0"), 7: Decimal("0")}
        for item in items:
            if item.vat_rate not in goods:
                raise ValueError(f"unsupported VAT rate: {item.vat_rate}")
            goods[item.vat_rate] += Decimal(item.unit_price) * item.quantity

        # Coupon: percentage of the goods at each rate, rounded commercially.
        coupon = {rate: _commercial(goods[rate] * coupon_pct / 100) for rate in goods}
        after_coupon = {rate: goods[rate] - coupon[rate] for rate in goods}
        after_coupon_total = after_coupon[19] + after_coupon[7]

        # Voucher: fixed amount, cannot exceed the remaining goods, split by rate share.
        used = min(voucher, after_coupon_total)
        if used < 0:
            used = Decimal("0")
        if after_coupon_total > 0:
            share_7 = _commercial(used * after_coupon[7] / after_coupon_total)
        else:
            share_7 = Decimal("0")
        share_19 = used - share_7
        final_goods = {
            19: after_coupon[19] - share_19,
            7: after_coupon[7] - share_7,
        }

        # Shipping: invoiced at 19%, free when goods after coupon and voucher reach 50.00.
        goods_after_discounts = final_goods[19] + final_goods[7]
        if goods_after_discounts >= _FREE_SHIPPING_THRESHOLD:
            shipping = Decimal("0")
        else:
            shipping = shipping_fee

        gross_19 = final_goods[19] + shipping
        gross_7 = final_goods[7]

        vat_19 = _vat_included(gross_19, 19)
        vat_7 = _vat_included(gross_7, 7)
        net_19 = gross_19 - vat_19
        net_7 = gross_7 - vat_7

        total = gross_19 + gross_7

        # Gift card is a means of payment only; it cannot pay more than the invoice.
        to_pay = total - gift_card
        if to_pay < 0:
            to_pay = Decimal("0")

    return CheckoutResult(
        net_19=net_19,
        vat_19=vat_19,
        net_7=net_7,
        vat_7=vat_7,
        total=total,
        to_pay=to_pay,
    )
