from dataclasses import dataclass
from decimal import Decimal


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


def checkout(items: list[CartItem], coupon_pct: Decimal, voucher: Decimal, shipping_fee: Decimal, gift_card: Decimal) -> CheckoutResult:
    """`coupon_pct` is the coupon in percent (0 for none). `voucher` is the fixed-amount discount
    voucher, `shipping_fee` the gross shipping fee and `gift_card` the gift card balance; each is
    EUR and 0 when there is none. Every amount in the result is in EUR."""
    ...
