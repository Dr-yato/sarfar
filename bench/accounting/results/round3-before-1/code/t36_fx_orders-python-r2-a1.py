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


_DECIMALS = {"JPY": 0, "KWD": 3, "BHD": 3, "OMR": 3, "JOD": 3, "TND": 3}
_CENT = Decimal("0.01")
_MIN_MARGIN = Decimal("5.00")
_BUY_FACTOR = Decimal("0.985")
_SELL_FACTOR = Decimal("1.01")
_RATE_Q = Decimal("0.0001")


def _unit(currency: str) -> Decimal:
    return Decimal(1).scaleb(-_DECIMALS.get(currency, 2))


def _round(value: Decimal, quantum: Decimal) -> Decimal:
    return value.quantize(quantum, rounding=ROUND_HALF_UP)


def price_orders(orders: list[Order], mid_rates: dict[str, Decimal]) -> Batch:
    """`mid_rates` maps a currency code to units of that currency for 1 EUR. Raise ValueError for an error."""
    priced: list[PricedOrder] = []
    total = Decimal("0.00")
    with localcontext() as ctx:
        ctx.prec = 60
        for o in orders:
            if o.side not in ("buy", "sell"):
                raise ValueError(f"order {o.number}: invalid side {o.side!r}")
            mid = mid_rates.get(o.currency)
            if mid is None:
                raise ValueError(f"order {o.number}: no mid rate for {o.currency}")
            mid = Decimal(mid)
            if mid <= 0:
                raise ValueError(f"order {o.number}: invalid mid rate for {o.currency}")
            if o.given_currency not in (o.currency, "EUR"):
                raise ValueError(f"order {o.number}: invalid given currency")
            if o.given < 0:
                raise ValueError(f"order {o.number}: negative amount")

            factor = _BUY_FACTOR if o.side == "buy" else _SELL_FACTOR
            rate = _round(mid * factor, _RATE_Q)
            if rate <= 0:
                raise ValueError(f"order {o.number}: invalid customer rate")

            unit = _unit(o.currency)
            if o.given_currency == o.currency:
                foreign = _round(o.given, unit)
                eur = _round(foreign / rate, _CENT)
            else:
                eur = _round(o.given, _CENT)
                foreign = _round(eur * rate, unit)

            mid_value = _round(foreign / mid, _CENT)
            if o.side == "buy":
                margin = eur - mid_value
            else:
                margin = mid_value - eur
            fee = _MIN_MARGIN - margin
            if fee < 0:
                fee = Decimal("0.00")
            fee = _round(fee, _CENT)

            total += fee
            priced.append(PricedOrder(o.number, rate, foreign, eur, fee))

    return Batch(priced, _round(total, _CENT))
