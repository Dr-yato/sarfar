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


def _one_year_after(d: date) -> date:
    try:
        return d.replace(year=d.year + 1)
    except ValueError:
        return d.replace(year=d.year + 1, day=28)


def revalue(closing_date: str, items: list[OpenItem], closing_rates: dict[str, Decimal]) -> Revaluation:
    """`closing_date` is "YYYY-MM-DD". `closing_rates` maps a currency code to the units of that
    currency for 1 EUR. Raise ValueError when the run must be stopped."""
    try:
        closing = date.fromisoformat(closing_date)
    except (TypeError, ValueError):
        raise ValueError("invalid closing date")
    limit = _one_year_after(closing)

    # Validate everything first so no partial result is produced.
    for it in items:
        rate = closing_rates.get(it.currency)
        if rate is None:
            raise ValueError(f"no closing rate for {it.currency}")
        if rate <= 0:
            raise ValueError(f"invalid closing rate for {it.currency}")
        if it.kind not in ("receivable", "payable"):
            raise ValueError(f"invalid kind for item {it.number}")
        try:
            date.fromisoformat(it.due)
        except (TypeError, ValueError):
            raise ValueError(f"invalid due date for item {it.number}")

    results: list[ItemResult] = []
    per_cur: dict[str, list[Decimal]] = {}
    total_gains = Decimal("0.00")
    total_losses = Decimal("0.00")

    for it in items:
        rate = closing_rates[it.currency]
        with localcontext() as ctx:
            ctx.prec = 60
            value = (it.amount / rate).quantize(_CENT, rounding=ROUND_HALF_UP)
        booked = it.booked_eur
        if it.kind == "receivable":
            diff = value - booked
        else:
            diff = booked - value
        long_term = date.fromisoformat(it.due) > limit
        if diff > 0 and long_term:
            diff = Decimal("0.00")
            value = booked
        diff = diff.quantize(_CENT, rounding=ROUND_HALF_UP)
        value = value.quantize(_CENT, rounding=ROUND_HALF_UP)

        acc = per_cur.setdefault(it.currency, [Decimal("0.00"), Decimal("0.00")])
        if diff > 0:
            acc[0] += diff
            total_gains += diff
        elif diff < 0:
            acc[1] += diff
            total_losses += diff
        results.append(ItemResult(it.number, value, diff))

    currencies = [
        CurrencyResult(c, per_cur[c][0], per_cur[c][1]) for c in sorted(per_cur)
    ]
    return Revaluation(results, currencies, total_gains, total_losses)
