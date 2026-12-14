from dataclasses import dataclass
from datetime import date as _date
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class Request:
    requester: str
    vendor_id: int
    date: str        # "YYYY-MM-DD"
    amount: Decimal
    currency: str    # ISO 4217 code


_CENT = Decimal("0.01")


def approvals(requests: list[Request], rates: dict[str, Decimal]) -> list[list[str]]:
    """`rates` maps a currency code to EUR per unit. Raise ValueError for an error."""
    eur: list[Decimal] = []
    days: list[int] = []
    for r in requests:
        if r.currency == "EUR":
            rate = Decimal(1)
        elif r.currency in rates:
            rate = rates[r.currency]
        else:
            raise ValueError(f"no rate for currency {r.currency}")
        eur.append((r.amount * rate).quantize(_CENT, rounding=ROUND_HALF_UP))
        try:
            days.append(_date.fromisoformat(r.date).toordinal())
        except ValueError:
            raise ValueError(f"invalid date {r.date}")

    result: list[list[str]] = []
    for i, r in enumerate(requests):
        total = eur[i]
        for j in range(i):
            p = requests[j]
            if p.requester == r.requester and p.vendor_id == r.vendor_id:
                delta = days[i] - days[j]
                if 0 <= delta <= 30:
                    total += eur[j]
        needed = ["manager"]
        if total > 1000:
            needed.append("finance")
        if total > 10000:
            needed.append("cfo")
        result.append(needed)
    return result
