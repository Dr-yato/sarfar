from dataclasses import dataclass
from datetime import date as _date
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class Request:
    requester: str
    vendor_id: int
    date: str        # "YYYY-MM-DD"
    amount: Decimal
    currency: str    # ISO 4217 code


def approvals(requests: list[Request], rates: dict[str, Decimal]) -> list[list[str]]:
    """`rates` maps a currency code to EUR per unit. Raise ValueError for an error."""
    cent = Decimal("0.01")

    # Convert everything first so a missing rate rejects the whole batch.
    eur: list[Decimal] = []
    days: list[int] = []
    for r in requests:
        if r.currency == "EUR":
            value = r.amount.quantize(cent, rounding=ROUND_HALF_UP)
        else:
            if r.currency not in rates:
                raise ValueError(f"no rate for currency {r.currency}")
            with localcontext() as ctx:
                ctx.prec = 60
                value = (r.amount * rates[r.currency]).quantize(
                    cent, rounding=ROUND_HALF_UP
                )
        eur.append(value)
        days.append(_date.fromisoformat(r.date).toordinal())

    result: list[list[str]] = []
    for i, r in enumerate(requests):
        total = eur[i]
        for j in range(i):
            p = requests[j]
            if p.requester == r.requester and p.vendor_id == r.vendor_id:
                if 0 <= days[i] - days[j] <= 30:
                    total += eur[j]
        out = ["manager"]
        if total > Decimal("1000"):
            out.append("finance")
        if total > Decimal("10000"):
            out.append("cfo")
        result.append(out)
    return result
