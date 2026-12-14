from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext
from decimal import Decimal as _Decimal


@dataclass
class Request:
    requester: str
    vendor_id: int
    date: str        # "YYYY-MM-DD"
    amount: Decimal
    currency: str    # ISO 4217 code


_CENT = Decimal("0.01")
_WINDOW_DAYS = 30
_FINANCE_LIMIT = Decimal("1000")
_CFO_LIMIT = Decimal("10000")


def _to_eur(amount: Decimal, currency: str, rates: dict[str, Decimal]) -> Decimal:
    if currency == "EUR":
        rate = Decimal("1")
    else:
        if currency not in rates:
            raise ValueError(f"no EUR rate for currency {currency!r}")
        rate = rates[currency]
    with localcontext() as ctx:
        ctx.prec = 60
        return (Decimal(amount) * Decimal(rate)).quantize(_CENT, rounding=ROUND_HALF_UP)


def approvals(requests: list[Request], rates: dict[str, Decimal]) -> list[list[str]]:
    """`rates` maps a currency code to EUR per unit. Raise ValueError for an error."""
    # Convert every request first so that a missing rate rejects the whole batch.
    eur = [_to_eur(r.amount, r.currency, rates) for r in requests]
    dates = [date.fromisoformat(r.date) for r in requests]

    result: list[list[str]] = []
    for i, req in enumerate(requests):
        total = eur[i]
        # Add earlier requests by the same requester to the same vendor
        # made within the last 30 days.
        for j in range(i):
            prev = requests[j]
            if prev.requester != req.requester or prev.vendor_id != req.vendor_id:
                continue
            age = (dates[i] - dates[j]).days
            if 0 <= age <= _WINDOW_DAYS:
                total += eur[j]

        levels = ["manager"]
        if total > _FINANCE_LIMIT:
            levels.append("finance")
        if total > _CFO_LIMIT:
            levels.append("cfo")
        result.append(levels)
    return result
