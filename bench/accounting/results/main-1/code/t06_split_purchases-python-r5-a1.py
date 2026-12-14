from dataclasses import dataclass
from datetime import date as _date, timedelta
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
    converted: list[Decimal] = []
    dates: list[_date] = []

    # Validate the whole batch first, so nothing is partially processed.
    with localcontext() as ctx:
        ctx.prec = 60
        for r in requests:
            if r.currency == "EUR":
                eur = r.amount
            else:
                if r.currency not in rates:
                    raise ValueError(f"no rate for currency {r.currency}")
                eur = r.amount * rates[r.currency]
            converted.append(eur.quantize(cent, rounding=ROUND_HALF_UP))
            dates.append(_date.fromisoformat(r.date))

    history: dict[tuple[str, int], list[tuple[_date, Decimal]]] = {}
    result: list[list[str]] = []
    for r, eur, d in zip(requests, converted, dates):
        key = (r.requester, r.vendor_id)
        prior = history.setdefault(key, [])
        cutoff = d - timedelta(days=30)
        total = eur + sum((a for pd, a in prior if cutoff <= pd <= d), Decimal(0))
        out = ["manager"]
        if total > Decimal(1000):
            out.append("finance")
        if total > Decimal(10000):
            out.append("cfo")
        result.append(out)
        prior.append((d, eur))
    return result
