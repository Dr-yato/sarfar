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


def _to_cents(value: Decimal) -> Decimal:
    return value.quantize(_CENT, rounding=ROUND_HALF_UP)


def _one_year_after(d: date) -> date:
    try:
        return d.replace(year=d.year + 1)
    except ValueError:
        # 29 February in a year that has no 29 February the following year
        return date(d.year + 1, 2, 28)


def _parse_date(text: str, what: str) -> date:
    try:
        return date.fromisoformat(text)
    except (TypeError, ValueError) as exc:
        raise ValueError(f"invalid {what}: {text!r}") from exc


def revalue(closing_date: str, items: list[OpenItem], closing_rates: dict[str, Decimal]) -> Revaluation:
    """`closing_date` is "YYYY-MM-DD". `closing_rates` maps a currency code to the units of that
    currency for 1 EUR. Raise ValueError when the run must be stopped."""
    closing = _parse_date(closing_date, "closing date")
    horizon = _one_year_after(closing)

    item_results: list[ItemResult] = []
    # currency -> [gains, losses]
    per_currency: dict[str, list[Decimal]] = {}
    total_gains = _ZERO
    total_losses = _ZERO

    for item in items:
        if item.kind not in ("receivable", "payable"):
            raise ValueError(f"item {item.number}: unknown kind {item.kind!r}")
        if not item.currency or item.currency == "EUR":
            raise ValueError(f"item {item.number}: invalid currency {item.currency!r}")
        if item.amount <= 0 or item.booked_eur <= 0:
            raise ValueError(f"item {item.number}: amounts must be positive")

        rate = closing_rates.get(item.currency)
        if rate is None:
            raise ValueError(f"no closing rate for currency {item.currency}")
        if rate <= 0:
            raise ValueError(f"closing rate for {item.currency} must be positive")

        due = _parse_date(item.due, f"due date of item {item.number}")

        with localcontext() as ctx:
            ctx.prec = 60
            raw_value = item.amount / rate
        value = _to_cents(raw_value)

        if item.kind == "receivable":
            difference = value - item.booked_eur
        else:
            difference = item.booked_eur - value

        # Items due after the one-year horizon: unrealised gains are not shown.
        if difference > 0 and due > horizon:
            difference = _ZERO
            value = item.booked_eur

        item_results.append(ItemResult(number=item.number, value_eur=value, difference=difference))

        totals = per_currency.setdefault(item.currency, [_ZERO, _ZERO])
        if difference > 0:
            totals[0] += difference
            total_gains += difference
        elif difference < 0:
            totals[1] += difference
            total_losses += difference

    currency_results = [
        CurrencyResult(currency=code, gains=per_currency[code][0], losses=per_currency[code][1])
        for code in sorted(per_currency)
    ]

    return Revaluation(
        items=item_results,
        currencies=currency_results,
        total_gains=total_gains,
        total_losses=total_losses,
    )
