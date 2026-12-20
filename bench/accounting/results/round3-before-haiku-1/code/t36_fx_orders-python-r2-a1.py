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


_BUY_FACTOR = Decimal("0.985")    # customer buys foreign: mid less 1.50%
_SELL_FACTOR = Decimal("1.01")    # customer sells foreign: mid plus 1.00%
_MIN_MARGIN = Decimal("5.00")     # minimum EUR margin per order
_RATE_PLACES = 4
_EUR_PLACES = 2

# Minor unit places per currency; anything not listed uses 2 places.
_MINOR_UNIT_PLACES = {
    "JPY": 0,
    "KRW": 0,
    "ISK": 0,
    "IQD": 0,
    "KWD": 3,
    "BHD": 3,
    "OMR": 3,
    "JOD": 3,
    "TND": 3,
}


def _minor_places(currency: str) -> int:
    return _MINOR_UNIT_PLACES.get(currency, 2)


def _round_to(value: Decimal, places: int) -> Decimal:
    """Round commercially (half away from zero) to `places` decimal places."""
    return value.quantize(Decimal(1).scaleb(-places), rounding=ROUND_HALF_UP)


def price_orders(orders: list[Order], mid_rates: dict[str, Decimal]) -> Batch:
    """`mid_rates` maps a currency code to units of that currency for 1 EUR. Raise ValueError for an error."""
    priced: list[PricedOrder] = []
    total_fees = Decimal("0.00")

    with localcontext() as ctx:
        ctx.prec = 60

        for order in orders:
            if order.side == "buy":
                factor = _BUY_FACTOR
            elif order.side == "sell":
                factor = _SELL_FACTOR
            else:
                raise ValueError(f"order {order.number}: unknown side {order.side!r}")

            if order.currency == "EUR":
                raise ValueError(f"order {order.number}: EUR is not a foreign currency")

            if order.given_currency not in (order.currency, "EUR"):
                raise ValueError(
                    f"order {order.number}: amount given in {order.given_currency!r}, "
                    f"expected {order.currency!r} or 'EUR'"
                )

            if order.given <= 0:
                raise ValueError(f"order {order.number}: amount must be positive")

            mid = mid_rates.get(order.currency)
            if mid is None:
                raise ValueError(f"order {order.number}: no mid rate for {order.currency!r}")
            if mid <= 0:
                raise ValueError(f"order {order.number}: invalid mid rate for {order.currency!r}")

            rate = _round_to(mid * factor, _RATE_PLACES)

            if order.given_currency == order.currency:
                foreign = order.given
                eur = _round_to(foreign / rate, _EUR_PLACES)
            else:
                eur = order.given
                foreign = _round_to(eur * rate, _minor_places(order.currency))

            # Value of the foreign amount at the mid rate, in EUR, rounded to the cent.
            mid_value = _round_to(foreign / mid, _EUR_PLACES)

            # Our margin: the customer pays (buy) or receives (sell) EUR relative to the mid value.
            if order.side == "buy":
                margin = eur - mid_value
            else:
                margin = mid_value - eur
            margin = _round_to(margin, _EUR_PLACES)

            fee = _round_to(max(Decimal("0.00"), _MIN_MARGIN - margin), _EUR_PLACES)
            total_fees += fee

            priced.append(
                PricedOrder(
                    number=order.number,
                    rate=rate,
                    foreign=foreign,
                    eur=eur,
                    fee=fee,
                )
            )

    return Batch(orders=priced, total_fees=total_fees)
