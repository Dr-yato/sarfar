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


def _one_year_after(d: date) -> date:
    """Return the date one year after d; Feb 29 maps to Feb 28."""
    try:
        return d.replace(year=d.year + 1)
    except ValueError:
        return d.replace(year=d.year + 1, month=2, day=28)


def revalue(closing_date: str, items: list[OpenItem], closing_rates: dict[str, Decimal]) -> Revaluation:
    """`closing_date` is "YYYY-MM-DD". `closing_rates` maps a currency code to the units of that
    currency for 1 EUR. Raise ValueError when the run must be stopped."""
    closing = date.fromisoformat(closing_date)
    horizon = _one_year_after(closing)

    results: list[ItemResult] = []
    per_currency: dict[str, list[Decimal]] = {}

    for item in items:
        if item.kind not in ("receivable", "payable"):
            raise ValueError(f"item {item.number}: unknown kind {item.kind!r}")
        if item.currency == "EUR":
            raise ValueError(f"item {item.number}: EUR items cannot be revalued")
        if item.amount <= 0:
            raise ValueError(f"item {item.number}: open amount must be positive")
        if item.booked_eur <= 0:
            raise ValueError(f"item {item.number}: booked EUR amount must be positive")

        rate = closing_rates.get(item.currency)
        if rate is None:
            raise ValueError(f"no closing rate for currency {item.currency}")
        if rate <= 0:
            raise ValueError(f"closing rate for currency {item.currency} must be positive")

        due = date.fromisoformat(item.due)
        booked = item.booked_eur.quantize(CENT, rounding=ROUND_HALF_UP)

        with localcontext() as ctx:
            ctx.prec = 50
            value = (item.amount / rate).quantize(CENT, rounding=ROUND_HALF_UP)

        if item.kind == "receivable":
            difference = value - booked
        else:
            difference = booked - value
        difference = difference.quantize(CENT, rounding=ROUND_HALF_UP)

        # Gains on items due after one year must not be shown; the item stays at booked.
        if difference > 0 and due > horizon:
            difference = ZERO
            value = booked

        if difference == 0:
            difference = ZERO

        results.append(ItemResult(number=item.number, value_eur=value, difference=difference))

        totals = per_currency.setdefault(item.currency, [ZERO, ZERO])
        if difference > 0:
            totals[0] = totals[0] + difference
        elif difference < 0:
            totals[1] = totals[1] + difference

    currencies = [
        CurrencyResult(currency=code, gains=per_currency[code][0], losses=per_currency[code][1])
        for code in sorted(per_currency)
    ]

    total_gains = sum((c.gains for c in currencies), ZERO)
    total_losses = sum((c.losses for c in currencies), ZERO)

    return Revaluation(
        items=results,
        currencies=currencies,
        total_gains=total_gains,
        total_losses=total_losses,
    )
