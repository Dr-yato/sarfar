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
    # Validate and convert the whole batch first.
    converted: list[Decimal] = []
    days: list[int] = []
    for r in requests:
        if r.currency == "EUR":
            rate = Decimal(1)
        else:
            if r.currency not in rates:
                raise ValueError(f"no rate for currency {r.currency}")
            rate = rates[r.currency]
        converted.append((r.amount * rate).quantize(_CENT, rounding=ROUND_HALF_UP))
        days.append(_date.fromisoformat(r.date).toordinal())

    history: dict[tuple[str, int], list[tuple[int, Decimal]]] = {}
    result: list[list[str]] = []
    for i, r in enumerate(requests):
        key = (r.requester, r.vendor_id)
        entries = history.setdefault(key, [])
        total = converted[i]
        for d, amt in entries:
            if 0 <= days[i] - d <= 30:
                total += amt
        entries.append((days[i], converted[i]))

        out = ["manager"]
        if total > 1000:
            out.append("finance")
        if total > 10000:
            out.append("cfo")
        result.append(out)
    return result
