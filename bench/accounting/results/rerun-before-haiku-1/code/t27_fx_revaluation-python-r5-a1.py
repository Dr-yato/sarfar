from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext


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


_CENT = Decimal("0.01")
_ZERO = Decimal("0.00")


def _one_year_after(d: date) -> date:
    try:
        return d.replace(year=d.year + 1)
    except ValueError:
        # 29 February in a year that has no 29 February
        return d.replace(year=d.year + 1, day=28)


def revalue(closing_date: str, items: list[OpenItem], closing_rates: dict[str, Decimal]) -> Revaluation:
    """`closing_date` is "YYYY-MM-DD". `closing_rates` maps a currency code to the units of that
    currency for 1 EUR. Raise ValueError when the run must be stopped."""
    closing = date.fromisoformat(closing_date)
    cutoff = _one_year_after(closing)

    # Validate and compute everything before anything is reported; any error stops the run.
    item_results: list[ItemResult] = []
    gains: dict[str, Decimal] = {}
    losses: dict[str, Decimal] = {}

    for item in items:
        if item.currency == "EUR":
            raise ValueError(f"item {item.number}: EUR items cannot be revalued")
        if item.kind not in ("receivable", "payable"):
            raise ValueError(f"item {item.number}: unknown kind {item.kind!r}")
        if item.currency not in closing_rates:
            raise ValueError(f"item {item.number}: no closing rate for {item.currency}")
        rate = closing_rates[item.currency]
        if rate <= 0:
            raise ValueError(f"item {item.number}: closing rate for {item.currency} must be positive")

        with localcontext() as ctx:
            ctx.prec = 50
            value = (item.amount / rate).quantize(_CENT, rounding=ROUND_HALF_UP)

        booked = item.booked_eur
        if item.kind == "receivable":
            difference = value - booked
        else:
            difference = booked - value
        difference = difference.quantize(_CENT)

        due = date.fromisoformat(item.due)

        if difference > 0 and due > cutoff:
            # Unrealised gain on an item due later than one year: not shown.
            difference = _ZERO
            value = booked

        currency = item.currency
        gains.setdefault(currency, _ZERO)
        losses.setdefault(currency, _ZERO)
        if difference > 0:
            gains[currency] = gains[currency] + difference
        elif difference < 0:
            losses[currency] = losses[currency] + difference

        item_results.append(
            ItemResult(number=item.number, value_eur=value, difference=difference)
        )

    currency_results = [
        CurrencyResult(currency=c, gains=gains[c], losses=losses[c])
        for c in sorted(gains)
    ]
    total_gains = sum((gains[c] for c in gains), _ZERO)
    total_losses = sum((losses[c] for c in losses), _ZERO)

    return Revaluation(
        items=item_results,
        currencies=currency_results,
        total_gains=total_gains,
        total_losses=total_losses,
    )
