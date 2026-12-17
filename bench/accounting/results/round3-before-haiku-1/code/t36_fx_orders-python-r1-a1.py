from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class Order:
    number: int
    side: str            # "buy" or "sell": the customer buys or sells the foreign currency
    currency: str        # the foreign currency: "USD", "GBP", "CHF", "JPY", ...
    given: Decimal       # the amount the customer named
    given_currency: str  # `currency` when the foreign amount was named, "EUR" when the EUR amount was named


@dataclass
class PricedOrder:
    number: int
    rate: Decimal        # the customer rate
    foreign: Decimal     # in the order's foreign currency
    eur: Decimal
    fee: Decimal         # EUR


@dataclass
class Batch:
    orders: list[PricedOrder]
    total_fees: Decimal  # EUR


_MINOR_UNITS = {"EUR": 2, "USD": 2, "GBP": 2, "CHF": 2, "JPY": 0, "KWD": 3}
_DEFAULT_MINOR_UNITS = 2
_BUY_SPREAD = Decimal("0.015")    # customer buys foreign: mid less 1.50%
_SELL_SPREAD = Decimal("0.01")    # customer sells foreign: mid plus 1.00%
_MIN_MARGIN = Decimal("5.00")     # EUR we must earn on every order
_RATE_PLACES = 4
_EUR_PLACES = 2


def _round(value: Decimal, places: int) -> Decimal:
    """Commercial rounding (half away from zero) to `places` decimal places."""
    return value.quantize(Decimal(1).scaleb(-places), rounding=ROUND_HALF_UP)


def _minor_units(currency: str) -> int:
    return _MINOR_UNITS.get(currency, _DEFAULT_MINOR_UNITS)


def _price_one(order: Order, mid_rates: dict[str, Decimal]) -> PricedOrder:
    if order.side not in ("buy", "sell"):
        raise ValueError(f"order {order.number}: invalid side {order.side!r}")
    if order.given_currency not in (order.currency, "EUR"):
        raise ValueError(f"order {order.number}: invalid given currency {order.given_currency!r}")
    if order.given <= 0:
        raise ValueError(f"order {order.number}: amount must be positive")

    mid = mid_rates.get(order.currency)
    if mid is None:
        raise ValueError(f"order {order.number}: no mid rate for {order.currency}")
    if mid <= 0:
        raise ValueError(f"order {order.number}: invalid mid rate for {order.currency}")

    buying = order.side == "buy"
    if buying:
        raw_rate = mid * (Decimal(1) - _BUY_SPREAD)
    else:
        raw_rate = mid * (Decimal(1) + _SELL_SPREAD)
    rate = _round(raw_rate, _RATE_PLACES)

    foreign_places = _minor_units(order.currency)
    if order.given_currency == order.currency:
        foreign = _round(order.given, foreign_places)
        eur = _round(foreign / rate, _EUR_PLACES)
    else:
        eur = _round(order.given, _EUR_PLACES)
        foreign = _round(eur * rate, foreign_places)

    # Value of the foreign amount at the mid rate, rounded to the cent.
    value_at_mid = _round(foreign / mid, _EUR_PLACES)
    if buying:
        margin = eur - value_at_mid
    else:
        margin = value_at_mid - eur

    fee = _round(max(Decimal(0), _MIN_MARGIN - margin), _EUR_PLACES)

    return PricedOrder(
        number=order.number,
        rate=rate,
        foreign=foreign,
        eur=eur,
        fee=fee,
    )


def price_orders(orders: list[Order], mid_rates: dict[str, Decimal]) -> Batch:
    """`mid_rates` maps a currency code to units of that currency for 1 EUR. Raise ValueError for an error."""
    with localcontext() as ctx:
        ctx.prec = 50
        priced = [_price_one(order, mid_rates) for order in orders]

    total_fees = _round(sum((p.fee for p in priced), Decimal(0)), _EUR_PLACES)
    return Batch(orders=priced, total_fees=total_fees)
