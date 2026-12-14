from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext

CENT = Decimal("0.01")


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


def _one_year_after(d: date) -> date:
    try:
        return d.replace(year=d.year + 1)
    except ValueError:  # Feb 29 -> Feb 28
        return d.replace(year=d.year + 1, day=28)


def revalue(closing_date: str, items: list[OpenItem], closing_rates: dict[str, Decimal]) -> Revaluation:
    """`closing_date` is "YYYY-MM-DD". `closing_rates` maps a currency code to the units of that
    currency for 1 EUR. Raise ValueError when the run must be stopped."""
    closing = date.fromisoformat(closing_date)
    limit = _one_year_after(closing)

    for it in items:
        rate = closing_rates.get(it.currency)
        if rate is None:
            raise ValueError(f"no closing rate for currency {it.currency}")
        if rate <= 0:
            raise ValueError(f"invalid closing rate for currency {it.currency}")
        if it.kind not in ("receivable", "payable"):
            raise ValueError(f"unknown item kind {it.kind}")

    results: list[ItemResult] = []
    gains: dict[str, Decimal] = {}
    losses: dict[str, Decimal] = {}
    zero = Decimal("0.00")

    for it in items:
        rate = closing_rates[it.currency]
        with localcontext() as ctx:
            ctx.prec = 60
            value = (it.amount / rate).quantize(CENT, rounding=ROUND_HALF_UP)
        if it.kind == "receivable":
            diff = value - it.booked_eur
        else:
            diff = it.booked_eur - value
        diff = diff.quantize(CENT, rounding=ROUND_HALF_UP)

        due = date.fromisoformat(it.due)
        if diff > 0 and due > limit:
            diff = zero
            value = it.booked_eur

        if diff == 0:
            diff = zero

        gains.setdefault(it.currency, zero)
        losses.setdefault(it.currency, zero)
        if diff > 0:
            gains[it.currency] += diff
        elif diff < 0:
            losses[it.currency] += diff

        results.append(ItemResult(it.number, value, diff))

    currencies = [
        CurrencyResult(c, gains[c], losses[c]) for c in sorted(gains)
    ]
    total_gains = sum((g for g in gains.values()), zero)
    total_losses = sum((l for l in losses.values()), zero)
    return Revaluation(results, currencies, total_gains, total_losses)
