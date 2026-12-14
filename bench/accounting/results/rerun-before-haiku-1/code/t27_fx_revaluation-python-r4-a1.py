from dataclasses import dataclass
from decimal import Decimal
from datetime import date
from decimal import ROUND_HALF_UP, localcontext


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


def _parse_date(text: str) -> date:
    try:
        return date.fromisoformat(text)
    except (ValueError, TypeError) as exc:
        raise ValueError(f"invalid date: {text!r}") from exc


def _one_year_after(d: date) -> date:
    try:
        return d.replace(year=d.year + 1)
    except ValueError:
        # 29 February: the last day of February in the following year
        return date(d.year + 1, 2, 28)


def _normalise(value: Decimal) -> Decimal:
    """Avoid negative zero and keep two decimal places."""
    if value == 0:
        return ZERO
    return value.quantize(CENT, rounding=ROUND_HALF_UP)


def revalue(closing_date: str, items: list[OpenItem], closing_rates: dict[str, Decimal]) -> Revaluation:
    """`closing_date` is "YYYY-MM-DD". `closing_rates` maps a currency code to the units of that
    currency for 1 EUR. Raise ValueError when the run must be stopped."""
    closing = _parse_date(closing_date)
    long_term_cutoff = _one_year_after(closing)

    # Validate everything before computing anything, so that a stopped run
    # leaves no partial result behind.
    due_dates: list[date] = []
    for item in items:
        if item.kind not in ("receivable", "payable"):
            raise ValueError(f"item {item.number}: unknown kind {item.kind!r}")
        if item.currency == "EUR":
            raise ValueError(f"item {item.number}: open items must not be in EUR")
        if item.currency not in closing_rates:
            raise ValueError(f"no closing rate for currency {item.currency}")
        if closing_rates[item.currency] <= 0:
            raise ValueError(f"closing rate for {item.currency} must be positive")
        due_dates.append(_parse_date(item.due))

    item_results: list[ItemResult] = []
    per_currency: dict[str, list[Decimal]] = {}  # currency -> [gains, losses]
    total_gains = ZERO
    total_losses = ZERO

    with localcontext() as ctx:
        ctx.prec = 60
        for item, due in zip(items, due_dates):
            rate = closing_rates[item.currency]

            # Value of the open amount at the closing rate (rate = units per 1 EUR).
            at_closing = _normalise(item.amount / rate)

            if item.kind == "receivable":
                raw = at_closing - item.booked_eur
            else:
                # A payable worth more EUR than booked is a loss.
                raw = item.booked_eur - at_closing
            difference = _normalise(raw)

            short_term = due <= long_term_cutoff
            if not short_term and difference > 0:
                # Long-term items: unrealised gains are not shown.
                difference = ZERO
                value = item.booked_eur
            elif difference < 0 and not short_term:
                # Long-term losses are booked; item stands at its closing value.
                value = at_closing
            elif difference > 0 or difference < 0:
                value = at_closing
            else:
                value = at_closing

            item_results.append(ItemResult(number=item.number, value_eur=value, difference=difference))

            totals = per_currency.setdefault(item.currency, [ZERO, ZERO])
            if difference > 0:
                totals[0] = totals[0] + difference
                total_gains = total_gains + difference
            elif difference < 0:
                totals[1] = totals[1] + difference
                total_losses = total_losses + difference

    currency_results = [
        CurrencyResult(currency=code, gains=_normalise(per_currency[code][0]),
                       losses=_normalise(per_currency[code][1]))
        for code in sorted(per_currency)
    ]

    return Revaluation(
        items=item_results,
        currencies=currency_results,
        total_gains=_normalise(total_gains),
        total_losses=_normalise(total_losses),
    )
