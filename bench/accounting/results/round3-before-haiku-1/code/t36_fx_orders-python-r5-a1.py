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


_CENT = Decimal("0.01")
_RATE_Q = Decimal("0.0001")
_BUY_FACTOR = Decimal("1") - Decimal("0.0150")
_SELL_FACTOR = Decimal("1") + Decimal("0.0100")
_MIN_EUR_MARGIN = Decimal("5.00")
_ZERO = Decimal("0.00")

# Minor units (decimal places) per currency; anything not listed uses 2.
_MINOR_UNITS = {
    "JPY": 0,
    "KRW": 0,
    "ISK": 0,
    "IQD": 0,
    "KWD": 3,
    "BHD": 3,
    "JOD": 3,
    "OMR": 3,
    "TND": 3,
}


def _to_decimal(value) -> Decimal:
    if isinstance(value, Decimal):
        return value
    return Decimal(str(value))


def _quantum(currency: str) -> Decimal:
    digits = _MINOR_UNITS.get(currency, 2)
    return Decimal(1).scaleb(-digits)


def _round(value: Decimal, quantum: Decimal) -> Decimal:
    return value.quantize(quantum, rounding=ROUND_HALF_UP)


def _divide(numerator: Decimal, denominator: Decimal) -> Decimal:
    with localcontext() as ctx:
        ctx.prec = 50
        return numerator / denominator


def price_orders(orders: list[Order], mid_rates: dict[str, Decimal]) -> Batch:
    """`mid_rates` maps a currency code to units of that currency for 1 EUR. Raise ValueError for an error."""
    mids: dict[str, Decimal] = {}
    for code, value in mid_rates.items():
        mids[code] = _to_decimal(value)

    # Validate the whole batch before pricing anything.
    for order in orders:
        if order.side not in ("buy", "sell"):
            raise ValueError(f"order {order.number}: invalid side {order.side!r}")
        if not order.currency or order.currency == "EUR":
            raise ValueError(f"order {order.number}: invalid foreign currency {order.currency!r}")
        if order.currency not in mids:
            raise ValueError(f"order {order.number}: no mid rate for {order.currency}")
        if mids[order.currency] <= 0:
            raise ValueError(f"order {order.number}: mid rate for {order.currency} must be positive")
        if order.given_currency not in (order.currency, "EUR"):
            raise ValueError(f"order {order.number}: invalid given currency {order.given_currency!r}")
        if _to_decimal(order.given) <= 0:
            raise ValueError(f"order {order.number}: amount must be positive")

    priced: list[PricedOrder] = []
    for order in orders:
        mid = mids[order.currency]
        given = _to_decimal(order.given)
        foreign_q = _quantum(order.currency)

        # Customer rate, rounded commercially to four places.
        if order.side == "buy":
            rate = _round(mid * _BUY_FACTOR, _RATE_Q)
        else:
            rate = _round(mid * _SELL_FACTOR, _RATE_Q)

        if order.given_currency == order.currency:
            foreign = _round(given, foreign_q)
            eur = _round(_divide(foreign, rate), _CENT)
        else:
            eur = _round(given, _CENT)
            foreign = _round(eur * rate, foreign_q)

        # Our margin: EUR difference against the mid-rate value of the foreign amount.
        mid_value = _round(_divide(foreign, mid), _CENT)
        if order.side == "buy":
            margin = eur - mid_value
        else:
            margin = mid_value - eur

        fee = _round(max(_MIN_EUR_MARGIN - margin, _ZERO), _CENT)
        if fee < 0:
            fee = _ZERO

        priced.append(
            PricedOrder(
                number=order.number,
                rate=rate,
                foreign=foreign,
                eur=eur,
                fee=fee,
            )
        )

    total_fees = sum((p.fee for p in priced), _ZERO)
    return Batch(orders=priced, total_fees=total_fees)
