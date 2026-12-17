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
_MIN_MARGIN = Decimal("5.00")
_CENT = Decimal("0.01")
_RATE_QUANTUM = Decimal("0.0001")
_PRECISION = 50

# Minor-unit digits for currencies that differ from the default of 2.
_MINOR_DIGITS = {
    "JPY": 0,
    "KRW": 0,
    "KWD": 3,
    "BHD": 3,
    "IQD": 3,
    "JOD": 3,
    "LYD": 3,
    "OMR": 3,
    "TND": 3,
}


def _to_decimal(value) -> Decimal:
    if isinstance(value, Decimal):
        return value
    return Decimal(str(value))


def _round_to(value: Decimal, quantum: Decimal) -> Decimal:
    return value.quantize(quantum, rounding=ROUND_HALF_UP)


def _minor_quantum(currency: str) -> Decimal:
    digits = _MINOR_DIGITS.get(currency, 2)
    return Decimal(1).scaleb(-digits)


def _price_one(order: Order, mid: Decimal) -> PricedOrder:
    buying = order.side == "buy"
    factor = _BUY_FACTOR if buying else _SELL_FACTOR
    rate = _round_to(mid * factor, _RATE_QUANTUM)

    foreign_q = _minor_quantum(order.currency)
    given = _to_decimal(order.given)

    if order.given_currency == order.currency:
        foreign = _round_to(given, foreign_q)
        eur = _round_to(foreign / rate, _CENT)
    else:
        eur = _round_to(given, _CENT)
        foreign = _round_to(eur * rate, foreign_q)

    # Value of the foreign amount at the mid rate, in EUR, rounded to the cent.
    value = _round_to(foreign / mid, _CENT)

    # Our margin: what the customer pays us above mid value, or what we pay
    # the customer below mid value when they sell.
    if buying:
        margin = eur - value
    else:
        margin = value - eur

    if margin < _MIN_MARGIN:
        fee = _round_to(_MIN_MARGIN - margin, _CENT)
    else:
        fee = Decimal("0.00")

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
        ctx.prec = _PRECISION

        # Validate the whole batch before pricing anything.
        for order in orders:
            if order.side not in ("buy", "sell"):
                raise ValueError(f"order {order.number}: invalid side {order.side!r}")
            if not isinstance(order.currency, str) or order.currency == "EUR" or not order.currency:
                raise ValueError(f"order {order.number}: invalid currency {order.currency!r}")
            if order.given_currency not in (order.currency, "EUR"):
                raise ValueError(
                    f"order {order.number}: invalid given currency {order.given_currency!r}"
                )
            if _to_decimal(order.given) <= 0:
                raise ValueError(f"order {order.number}: amount must be positive")
            if mid_rates.get(order.currency) is None:
                raise ValueError(
                    f"order {order.number}: no mid rate for {order.currency}; batch rejected"
                )
            if _to_decimal(mid_rates[order.currency]) <= 0:
                raise ValueError(f"invalid mid rate for {order.currency}")

        priced = [
            _price_one(order, _to_decimal(mid_rates[order.currency]))
            for order in orders
        ]

    total_fees = sum((p.fee for p in priced), Decimal("0.00"))
    return Batch(orders=priced, total_fees=total_fees)
