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
_RATES = (19, 7)


def _commercial(amount: Decimal) -> Decimal:
    """Round to the cent, halves away from zero."""
    return amount.quantize(_CENT, rounding=ROUND_HALF_UP)


def _vat_from_gross(gross: Decimal, rate: int) -> Decimal:
    """VAT contained in a gross amount: gross * rate / (100 + rate), rounded commercially."""
    return _commercial(gross * rate / (100 + rate))


def checkout(items: list[CartItem], coupon_pct: Decimal, voucher: Decimal, shipping_fee: Decimal, gift_card: Decimal) -> CheckoutResult:
    """`coupon_pct` is the coupon in percent (0 for none). `voucher` is the fixed-amount discount
    voucher, `shipping_fee` the gross shipping fee and `gift_card` the gift card balance; each is
    EUR and 0 when there is none. Every amount in the result is in EUR."""
    with localcontext() as ctx:
        ctx.prec = 50

        # 1. Gross goods total per VAT rate.
        goods = {19: _ZERO, 7: _ZERO}
        for item in items:
            if item.vat_rate not in goods:
                raise ValueError(f"unsupported VAT rate: {item.vat_rate}")
            goods[item.vat_rate] += item.unit_price * item.quantity

        # 2. Coupon: percentage of the goods at each rate, rounded commercially, taken off.
        after_coupon = {}
        for rate in _RATES:
            coupon = _commercial(goods[rate] * coupon_pct / 100)
            after_coupon[rate] = goods[rate] - coupon

        # 3. Voucher: fixed amount, capped at the remaining goods, split in proportion
        #    to the goods at each rate (7% share rounded, 19% share takes the rest).
        goods_after_coupon = after_coupon[19] + after_coupon[7]
        applied = min(max(voucher, _ZERO), goods_after_coupon)
        if goods_after_coupon > _ZERO and applied > _ZERO:
            voucher_7 = _commercial(applied * after_coupon[7] / goods_after_coupon)
        else:
            voucher_7 = _ZERO
        # Keep both shares within what each rate actually holds.
        lower = max(_ZERO, applied - after_coupon[19])
        upper = min(after_coupon[7], applied)
        voucher_7 = min(max(voucher_7, lower), upper)
        voucher_19 = applied - voucher_7

        goods_net_of_discounts = {
            19: after_coupon[19] - voucher_19,
            7: after_coupon[7] - voucher_7,
        }

        # 4. Shipping: invoiced at 19%, free when the goods reach the threshold.
        goods_total = goods_net_of_discounts[19] + goods_net_of_discounts[7]
        if goods_total >= _FREE_SHIPPING_THRESHOLD:
            shipping = _ZERO
        else:
            shipping = shipping_fee

        # 5. Gross amounts per rate and invoice total.
        gross_19 = goods_net_of_discounts[19] + shipping
        gross_7 = goods_net_of_discounts[7]
        total = gross_19 + gross_7

        # 6. VAT per rate on the invoice totals; net is gross less VAT.
        vat_19 = _vat_from_gross(gross_19, 19)
        vat_7 = _vat_from_gross(gross_7, 7)
        net_19 = gross_19 - vat_19
        net_7 = gross_7 - vat_7

        # 7. Gift card is a means of payment: it only reduces what is still to pay.
        to_pay = max(total - max(gift_card, _ZERO), _ZERO)

        return CheckoutResult(
            net_19=net_19,
            vat_19=vat_19,
            net_7=net_7,
            vat_7=vat_7,
            total=total,
            to_pay=to_pay,
        )
