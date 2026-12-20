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
_ZERO = Decimal("0")
_HUNDRED = Decimal("100")
_FREE_SHIPPING_THRESHOLD = Decimal("50.00")
_RATES = (19, 7)


def _cents(amount: Decimal) -> Decimal:
    """Round commercially (half away from zero for positive amounts) to the cent."""
    return amount.quantize(_CENT, rounding=ROUND_HALF_UP)


def _vat_of(gross: Decimal, rate: int) -> Decimal:
    """VAT contained in a gross amount: gross * rate / (100 + rate), rounded to the cent."""
    return _cents(gross * rate / (_HUNDRED + rate))


def checkout(items: list[CartItem], coupon_pct: Decimal, voucher: Decimal, shipping_fee: Decimal, gift_card: Decimal) -> CheckoutResult:
    """`coupon_pct` is the coupon in percent (0 for none). `voucher` is the fixed-amount discount
    voucher, `shipping_fee` the gross shipping fee and `gift_card` the gift card balance; each is
    EUR and 0 when there is none. Every amount in the result is in EUR."""

    # 1. Goods total (gross) per VAT rate.
    goods = {19: _ZERO, 7: _ZERO}
    for item in items:
        if item.vat_rate not in _RATES:
            raise ValueError(f"unsupported VAT rate: {item.vat_rate}")
        goods[item.vat_rate] += item.unit_price * item.quantity

    # 2. Coupon: percentage of the goods at each rate, rounded to the cent, taken off.
    pct = max(Decimal(coupon_pct), _ZERO)
    coupon = {}
    for r in _RATES:
        amount = _cents(goods[r] * pct / _HUNDRED) if pct > 0 else _ZERO
        coupon[r] = min(amount, goods[r])
    after_coupon = {r: goods[r] - coupon[r] for r in _RATES}

    # 3. Fixed voucher: limited to the goods after the coupon, split proportionally.
    base = after_coupon[19] + after_coupon[7]
    applied = min(max(Decimal(voucher), _ZERO), base)
    v7 = _ZERO
    v19 = _ZERO
    if base > 0 and applied > 0:
        v7 = _cents(applied * after_coupon[7] / base)
        # Safeguards so neither rate goes negative and the shares sum exactly.
        v7 = max(v7, applied - after_coupon[19])
        v7 = min(v7, after_coupon[7], applied)
        v7 = max(v7, _ZERO)
        v19 = applied - v7

    net_goods = {
        19: after_coupon[19] - v19,
        7: after_coupon[7] - v7,
    }

    # 4. Shipping: free from 50.00 of goods after coupon and voucher; invoiced at 19%.
    goods_after = net_goods[19] + net_goods[7]
    if goods_after >= _FREE_SHIPPING_THRESHOLD:
        shipping = _ZERO
    else:
        shipping = max(Decimal(shipping_fee), _ZERO)

    # 5. Invoice totals per rate (gross), VAT extracted per rate.
    gross_19 = net_goods[19] + shipping
    gross_7 = net_goods[7]

    vat_19 = _vat_of(gross_19, 19)
    vat_7 = _vat_of(gross_7, 7)
    net_19 = gross_19 - vat_19
    net_7 = gross_7 - vat_7

    total = _cents(gross_19 + gross_7)

    # 6. Gift card: a means of payment only; it pays as much as it can.
    card = max(Decimal(gift_card), _ZERO)
    to_pay = _cents(max(total - card, _ZERO))

    return CheckoutResult(
        net_19=_cents(net_19),
        vat_19=_cents(vat_19),
        net_7=_cents(net_7),
        vat_7=_cents(vat_7),
        total=total,
        to_pay=to_pay,
    )
