from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class OpenItem:
    number: int
    kind: str
    amount: Decimal
    currency: str
    booked_eur: Decimal
    due: str


@dataclass
class ItemResult:
    number: int
    value_eur: Decimal
    difference: Decimal


@dataclass
class CurrencyResult:
    currency: str
    gains: Decimal
    losses: Decimal


@dataclass
class Revaluation:
    items: list[ItemResult]
    currencies: list[CurrencyResult]
    total_gains: Decimal
    total_losses: Decimal


def revalue(closing_date: str, items: list[OpenItem], closing_rates: dict[str, Decimal]) -> Revaluation:
    zero = Decimal("0.00")
    # ISO dates compare as text. The last day that still counts as "within one year".
    one_year_on = f"{int(closing_date[:4]) + 1:04d}{closing_date[4:]}"
    results = []
    per_currency: dict[str, list[Decimal]] = {}
    for item in items:
        if item.currency not in closing_rates:
            raise ValueError(f"no closing rate for {item.currency}")
        at_closing = (item.amount / closing_rates[item.currency]).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        if item.kind == "receivable":
            difference = at_closing - item.booked_eur
        else:
            difference = item.booked_eur - at_closing   # a payable that got cheaper is a gain
        if difference > 0 and item.due > one_year_on:
            difference = zero   # an unrealised gain on a long-term item is not booked
            at_closing = item.booked_eur
        results.append(ItemResult(item.number, at_closing, difference))
        sums = per_currency.setdefault(item.currency, [zero, zero])
        sums[0 if difference > 0 else 1] += difference
    currencies = [CurrencyResult(code, g, l) for code, (g, l) in sorted(per_currency.items())]
    return Revaluation(results, currencies, sum((c.gains for c in currencies), zero), sum((c.losses for c in currencies), zero))
