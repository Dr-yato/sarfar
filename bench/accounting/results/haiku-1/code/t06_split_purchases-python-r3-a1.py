from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP
from typing import Optional


@dataclass
class Request:
    requester: str
    vendor_id: int
    date: str        # "YYYY-MM-DD"
    amount: Decimal
    currency: str    # ISO 4217 code


CENT = Decimal("0.01")
FINANCE_LIMIT = Decimal("1000")
CFO_LIMIT = Decimal("10000")
WINDOW_DAYS = 30


def _rate_for(currency: str, rates: dict[str, Decimal]) -> Decimal:
    if currency == "EUR":
        return Decimal(1)
    if currency not in rates:
        raise ValueError(f"no EUR rate for currency {currency!r}")
    return rates[currency]


def _to_eur(request: Request, rates: dict[str, Decimal]) -> Decimal:
    rate = _rate_for(request.currency, rates)
    return (request.amount * rate).quantize(CENT, rounding=ROUND_HALF_UP)


def _required(total: Decimal) -> list[str]:
    needed = ["manager"]
    if total > FINANCE_LIMIT:
        needed.append("finance")
    if total > CFO_LIMIT:
        needed.append("cfo")
    return needed


def approvals(requests: list[Request], rates: dict[str, Decimal]) -> list[list[str]]:
    """`rates` maps a currency code to EUR per unit. Raise ValueError for an error."""
    # Convert every request first so a missing rate rejects the whole batch.
    eur_amounts = [_to_eur(r, rates) for r in requests]
    dates = [date.fromisoformat(r.date) for r in requests]

    result: list[list[str]] = []
    for i, req in enumerate(requests):
        total = eur_amounts[i]
        for j in range(i):
            earlier = requests[j]
            if earlier.requester != req.requester or earlier.vendor_id != req.vendor_id:
                continue
            age = (dates[i] - dates[j]).days
            if 0 <= age <= WINDOW_DAYS:
                total += eur_amounts[j]
        result.append(_required(total))
    return result
