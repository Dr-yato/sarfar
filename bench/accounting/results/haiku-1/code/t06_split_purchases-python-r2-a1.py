from dataclasses import dataclass
from datetime import date
from decimal import Decimal
from decimal import ROUND_HALF_UP, localcontext


@dataclass
class Request:
    requester: str
    vendor_id: int
    date: str        # "YYYY-MM-DD"
    amount: Decimal
    currency: str    # ISO 4217 code


_CENT = Decimal("0.01")
_FINANCE_LIMIT = Decimal("1000.00")
_CFO_LIMIT = Decimal("10000.00")
_WINDOW_DAYS = 30


def _to_eur(req: Request, rates: dict[str, Decimal]) -> Decimal:
    if req.currency == "EUR":
        rate = Decimal("1")
    else:
        rate = rates.get(req.currency)
        if rate is None:
            raise ValueError(f"no EUR rate for currency {req.currency!r}")
    with localcontext() as ctx:
        ctx.prec = 50
        return (req.amount * rate).quantize(_CENT, rounding=ROUND_HALF_UP)


def approvals(requests: list[Request], rates: dict[str, Decimal]) -> list[list[str]]:
    """`rates` maps a currency code to EUR per unit. Raise ValueError for an error."""
    # Validate and convert the whole batch first, so a missing rate rejects everything.
    eur = [_to_eur(r, rates) for r in requests]
    dates = [date.fromisoformat(r.date) for r in requests]

    result: list[list[str]] = []
    for i, req in enumerate(requests):
        total = eur[i]
        for j in range(i):
            prev = requests[j]
            if prev.requester != req.requester or prev.vendor_id != req.vendor_id:
                continue
            days = (dates[i] - dates[j]).days
            if 0 <= days <= _WINDOW_DAYS:
                total += eur[j]

        levels = ["manager"]
        if total > _FINANCE_LIMIT:
            levels.append("finance")
        if total > _CFO_LIMIT:
            levels.append("cfo")
        result.append(levels)

    return result
