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


# Minor units (decimal places) of currencies; anything not listed uses 2.
_MINOR_UNITS = {
    "JPY": 0,
    "ISK": 0,
    "KWD": 3,
    "BHD": 3,
    "OMR": 3,
    "JOD": 3,
    "TND": 3,
}

_BUY_FACTOR = Decimal("0.985")   # mid less 1.50%
_SELL_FACTOR = Decimal("1.01")   # mid plus 1.00%
_RATE_QUANTUM = Decimal("0.0001")
_MIN_MARGIN = Decimal("5.00")


def _quantum(currency: str) -> Decimal:
    places = _MINOR_UNITS.get(currency, 2)
    return Decimal(1).scaleb(-places)


def _round(value: Decimal, currency: str) -> Decimal:
    return value.quantize(_quantum(currency), rounding=ROUND_HALF_UP)


def price_orders(orders: list[Order], mid_rates: dict[str, Decimal]) -> Batch:
    """`mid_rates` maps a currency code to units of that currency for 1 EUR. Raise ValueError for an error."""
    with localcontext() as ctx:
        ctx.prec = 50

        priced: list[PricedOrder] = []
        total_fees = Decimal("0.00")

        for o in orders:
            if o.side not in ("buy", "sell"):
                raise ValueError(f"order {o.number}: invalid side {o.side!r}")
            if o.currency == "EUR" or not o.currency:
                raise ValueError(f"order {o.number}: invalid foreign currency {o.currency!r}")
            if o.given_currency not in (o.currency, "EUR"):
                raise ValueError(f"order {o.number}: invalid given currency {o.given_currency!r}")
            if o.given <= 0:
                raise ValueError(f"order {o.number}: amount must be positive")

            mid = mid_rates.get(o.currency)
            if mid is None:
                raise ValueError(f"order {o.number}: no mid rate for {o.currency}")
            if mid <= 0:
                raise ValueError(f"order {o.number}: mid rate for {o.currency} must be positive")

            if o.side == "buy":
                rate = (mid * _BUY_FACTOR).quantize(_RATE_QUANTUM, rounding=ROUND_HALF_UP)
            else:
                rate = (mid * _SELL_FACTOR).quantize(_RATE_QUANTUM, rounding=ROUND_HALF_UP)

            if o.given_currency == o.currency:
                foreign = _round(o.given, o.currency)
                eur = _round(foreign / rate, "EUR")
            else:
                eur = _round(o.given, "EUR")
                foreign = _round(eur * rate, o.currency)

            # Value of the foreign amount at the mid rate, in EUR, to the cent.
            value = _round(foreign / mid, "EUR")

            # Our margin: buy orders pay us EUR for less value than that; sell orders the reverse.
            if o.side == "buy":
                margin = eur - value
            else:
                margin = value - eur

            if margin < _MIN_MARGIN:
                fee = _round(_MIN_MARGIN - margin, "EUR")
            else:
                fee = Decimal("0.00")

            total_fees += fee
            priced.append(
                PricedOrder(
                    number=o.number,
                    rate=rate,
                    foreign=foreign,
                    eur=eur,
                    fee=fee,
                )
            )

        return Batch(orders=priced, total_fees=_round(total_fees, "EUR"))
