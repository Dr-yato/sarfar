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


CENT = Decimal("0.01")
ZERO = Decimal("0.00")


def _to_cent(value: Decimal) -> Decimal:
    return value.quantize(CENT, rounding=ROUND_HALF_UP)


def _one_year_after(d: date) -> date:
    try:
        return d.replace(year=d.year + 1)
    except ValueError:  # 29 February in a non-leap year
        return d.replace(year=d.year + 1, day=28)


def revalue(closing_date: str, items: list[OpenItem], closing_rates: dict[str, Decimal]) -> Revaluation:
    """`closing_date` is "YYYY-MM-DD". `closing_rates` maps a currency code to the units of that
    currency for 1 EUR. Raise ValueError when the run must be stopped."""
    try:
        closing = date.fromisoformat(closing_date)
    except (TypeError, ValueError) as exc:
        raise ValueError(f"invalid closing date: {closing_date!r}") from exc
    horizon = _one_year_after(closing)

    # Validate every item before computing anything, so a missing rate stops the whole run.
    for item in items:
        if item.kind not in ("receivable", "payable"):
            raise ValueError(f"item {item.number}: unknown kind {item.kind!r}")
        if item.currency == "EUR":
            raise ValueError(f"item {item.number}: currency must not be EUR")
        if item.currency not in closing_rates:
            raise ValueError(f"no closing rate for {item.currency}")
        if closing_rates[item.currency] <= 0:
            raise ValueError(f"closing rate for {item.currency} must be positive")
        if item.amount <= 0 or item.booked_eur <= 0:
            raise ValueError(f"item {item.number}: amounts must be positive")
        date.fromisoformat(item.due)  # raises ValueError if malformed

    item_results: list[ItemResult] = []
    per_currency: dict[str, dict[str, Decimal]] = {}
    total_gains = ZERO
    total_losses = ZERO

    for item in items:
        rate = closing_rates[item.currency]
        with localcontext() as ctx:
            ctx.prec = 50
            value = _to_cent(item.amount / rate)
        booked = _to_cent(item.booked_eur)

        # Gain (positive) or loss (negative) against the booked amount.
        if item.kind == "receivable":
            raw = value - booked
        else:
            raw = booked - value

        due = date.fromisoformat(item.due)
        if raw > 0 and due > horizon:
            # Long-term item: unrealised gains are not shown; stays at booked amount.
            difference = ZERO
            value_eur = booked
        else:
            difference = _to_cent(raw)
            value_eur = value

        item_results.append(ItemResult(item.number, value_eur, difference))

        bucket = per_currency.setdefault(item.currency, {"gains": ZERO, "losses": ZERO})
        if difference > 0:
            bucket["gains"] = bucket["gains"] + difference
            total_gains = total_gains + difference
        elif difference < 0:
            bucket["losses"] = bucket["losses"] + difference
            total_losses = total_losses + difference

    currency_results = [
        CurrencyResult(code, per_currency[code]["gains"], per_currency[code]["losses"])
        for code in sorted(per_currency)
    ]

    return Revaluation(
        items=item_results,
        currencies=currency_results,
        total_gains=total_gains,
        total_losses=total_losses,
    )
