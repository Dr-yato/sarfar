from dataclasses import dataclass
from datetime import date
from decimal import Decimal
from fractions import Fraction
import math


@dataclass
class OpenItem:
    number: int
    kind: str             # "receivable" or "payable"
    amount: Decimal       # open amount in the item's currency, positive
    currency: str         # ISO 4217 code, never EUR
    booked_eur: Decimal   # EUR amount the open amount is booked at, positive (also for a payable)
    due: str              # due date, "YYYY-MM-DD"


@dataclass
class ItemResult:
    number: int
    value_eur: Decimal    # EUR amount the item stands at after the run, positive
    difference: Decimal   # booked gain positive, booked loss negative


@dataclass
class CurrencyResult:
    currency: str
    gains: Decimal        # 0 or positive
    losses: Decimal       # 0 or negative


@dataclass
class Revaluation:
    items: list[ItemResult]            # one per open item, in the order given
    currencies: list[CurrencyResult]   # one per currency that has open items, by currency code
    total_gains: Decimal
    total_losses: Decimal


CENT = Decimal("0.01")


def _one_year_after(d: date) -> date:
    try:
        return d.replace(year=d.year + 1)
    except ValueError:  # 29 February
        return d.replace(year=d.year + 1, day=28)


def _to_cent(x: Fraction) -> Decimal:
    cents = math.floor(x * 100 + Fraction(1, 2))
    return (Decimal(cents) / Decimal(100)).quantize(CENT)


def revalue(closing_date: str, items: list[OpenItem], closing_rates: dict[str, Decimal]) -> Revaluation:
    """`closing_date` is "YYYY-MM-DD". `closing_rates` maps a currency code to the units of that
    currency for 1 EUR. Raise ValueError when the run must be stopped."""
    closing = date.fromisoformat(closing_date)
    limit = _one_year_after(closing)

    results: list[ItemResult] = []
    gains: dict[str, Decimal] = {}
    losses: dict[str, Decimal] = {}
    zero = Decimal("0.00")

    for it in items:
        rate = closing_rates.get(it.currency)
        if rate is None:
            raise ValueError(f"no closing rate for currency {it.currency}")
        if Decimal(rate) <= 0:
            raise ValueError(f"invalid closing rate for currency {it.currency}")
        if it.kind not in ("receivable", "payable"):
            raise ValueError(f"unknown item kind {it.kind}")

        booked = Decimal(it.booked_eur).quantize(CENT)
        value = _to_cent(Fraction(it.amount) / Fraction(rate))
        if it.kind == "receivable":
            diff = value - booked
        else:
            diff = booked - value

        due = date.fromisoformat(it.due)
        if diff > 0 and due > limit:
            value = booked
            diff = zero

        diff = diff.quantize(CENT)
        value = value.quantize(CENT)

        g = gains.setdefault(it.currency, zero)
        l = losses.setdefault(it.currency, zero)
        if diff > 0:
            gains[it.currency] = g + diff
        elif diff < 0:
            losses[it.currency] = l + diff

        results.append(ItemResult(number=it.number, value_eur=value, difference=diff))

    currencies = []
    total_g = zero
    total_l = zero
    for cur in sorted(gains):
        g = gains[cur].quantize(CENT)
        l = losses[cur].quantize(CENT)
        currencies.append(CurrencyResult(currency=cur, gains=g, losses=l))
        total_g += g
        total_l += l

    return Revaluation(
        items=results,
        currencies=currencies,
        total_gains=total_g.quantize(CENT),
        total_losses=total_l.quantize(CENT),
    )
