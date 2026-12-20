from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class Order:
    number: int
    side: str
    currency: str
    given: Decimal
    given_currency: str


@dataclass
class PricedOrder:
    number: int
    rate: Decimal
    foreign: Decimal
    eur: Decimal
    fee: Decimal


@dataclass
class Batch:
    orders: list[PricedOrder]
    total_fees: Decimal


PLACES = {"EUR": 2, "USD": 2, "GBP": 2, "CHF": 2, "JPY": 0}
MIN_MARGIN = Decimal("5.00")


def rnd(x: Decimal, code: str) -> Decimal:
    return x.quantize(Decimal(1).scaleb(-PLACES[code]), rounding=ROUND_HALF_UP)


def price_orders(orders: list[Order], mid_rates: dict[str, Decimal]) -> Batch:
    out = []
    total = Decimal("0.00")
    for o in orders:
        if o.currency not in mid_rates:
            raise ValueError(f"no mid rate for {o.currency}")
        mid = mid_rates[o.currency]
        factor = Decimal("0.985") if o.side == "buy" else Decimal("1.01")
        rate = (mid * factor).quantize(Decimal("0.0001"), rounding=ROUND_HALF_UP)
        if o.given_currency == "EUR":
            eur = o.given
            foreign = rnd(eur * rate, o.currency)
        else:
            foreign = o.given
            eur = rnd(foreign / rate, "EUR")
        at_mid = rnd(foreign / mid, "EUR")
        margin = eur - at_mid if o.side == "buy" else at_mid - eur
        fee = max(MIN_MARGIN - margin, Decimal("0.00"))
        total += fee
        out.append(PricedOrder(o.number, rate, foreign, eur, fee))
    return Batch(out, total)
