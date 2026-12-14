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
_HUNDRED = Decimal("100")
_FREE_SHIPPING_THRESHOLD = Decimal("50.00")


def _cents(x: Decimal) -> Decimal:
    """Round commercially (half away from zero for positive values) to the cent."""
    return x.quantize(_CENT, rounding=ROUND_HALF_UP)


def checkout(items: list[CartItem], coupon_pct: Decimal, voucher: Decimal, shipping_fee: Decimal, gift_card: Decimal) -> CheckoutResult:
    """`coupon_pct` is the coupon in percent (0 for none). `voucher` is the fixed-amount discount
    voucher, `shipping_fee` the gross shipping fee and `gift_card` the gift card balance; each is
    EUR and 0 when there is none. Every amount in the result is in EUR."""
    with localcontext() as ctx:
        ctx.prec = 50

        # Gross goods totals per VAT rate.
        gross_19 = _ZERO
        gross_7 = _ZERO
        for item in items:
            line = Decimal(item.quantity) * item.unit_price
            if item.vat_rate == 19:
                gross_19 += line
            elif item.vat_rate == 7:
                gross_7 += line
            else:
                raise ValueError(f"unsupported VAT rate: {item.vat_rate}")

        # Coupon: percentage off the goods at each rate, rounded to the cent.
        coupon_pct = Decimal(coupon_pct)
        coupon_19 = _cents(gross_19 * coupon_pct / _HUNDRED)
        coupon_7 = _cents(gross_7 * coupon_pct / _HUNDRED)
        r19 = gross_19 - coupon_19
        r7 = gross_7 - coupon_7

        # Voucher: fixed amount, capped at the remaining goods, split by goods share.
        goods_after_coupon = r19 + r7
        voucher = max(Decimal(voucher), _ZERO)
        used = min(voucher, goods_after_coupon)
        if goods_after_coupon > _ZERO:
            share_7 = _cents(used * r7 / goods_after_coupon)
        else:
            share_7 = _ZERO
        share_7 = min(share_7, r7)
        share_19 = used - share_7
        share_19 = min(share_19, r19)

        goods_net_19 = r19 - share_19
        goods_net_7 = r7 - share_7
        goods_after_discounts = goods_net_19 + goods_net_7

        # Shipping: invoiced at 19%, free when goods after discounts reach 50.00.
        if goods_after_discounts >= _FREE_SHIPPING_THRESHOLD:
            shipping = _ZERO
        else:
            shipping = Decimal(shipping_fee)

        # Invoice totals per rate (gross).
        gross_invoice_19 = goods_net_19 + shipping
        gross_invoice_7 = goods_net_7

        # VAT is contained in the gross amounts, computed per rate on invoice totals.
        vat_19 = _cents(gross_invoice_19 * Decimal(19) / Decimal(119))
        vat_7 = _cents(gross_invoice_7 * Decimal(7) / Decimal(107))
        net_19 = gross_invoice_19 - vat_19
        net_7 = gross_invoice_7 - vat_7

        total = gross_invoice_19 + gross_invoice_7

        # Gift card is a means of payment only; it pays as much as it can.
        gift = max(Decimal(gift_card), _ZERO)
        to_pay = max(total - gift, _ZERO)

        return CheckoutResult(
            net_19=_cents(net_19),
            vat_19=_cents(vat_19),
            net_7=_cents(net_7),
            vat_7=_cents(vat_7),
            total=_cents(total),
            to_pay=_cents(to_pay),
        )
