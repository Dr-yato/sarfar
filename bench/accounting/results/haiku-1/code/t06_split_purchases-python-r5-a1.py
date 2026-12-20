from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class Request:
    requester: str
    vendor_id: int
    date: str        # "YYYY-MM-DD"
    amount: Decimal
    currency: str    # ISO 4217 code


_CENT = Decimal("0.01")
_WINDOW_DAYS = 30
_FINANCE_LIMIT = Decimal("1000.00")
_CFO_LIMIT = Decimal("10000.00")


def _to_eur(req: Request, rates: dict[str, Decimal]) -> Decimal:
    if req.currency == "EUR":
        rate = Decimal(1)
    elif req.currency in rates:
        rate = rates[req.currency]
    else:
        raise ValueError(f"no EUR rate for currency {req.currency!r}")
    with localcontext() as ctx:
        ctx.prec = 60
        eur = req.amount * rate
        return eur.quantize(_CENT, rounding=ROUND_HALF_UP)


def approvals(requests: list[Request], rates: dict[str, Decimal]) -> list[list[str]]:
    """`rates` maps a currency code to EUR per unit. Raise ValueError for an error."""
    # Convert every request first; any missing rate rejects the whole batch.
    eur_amounts = [_to_eur(r, rates) for r in requests]
    dates = [date.fromisoformat(r.date) for r in requests]

    result: list[list[str]] = []
    for i, req in enumerate(requests):
        total = eur_amounts[i]
        # Add earlier requests by the same requester to the same vendor
        # that fall within the 30-day window.
        for j in range(i):
            prev = requests[j]
            if prev.requester != req.requester or prev.vendor_id != req.vendor_id:
                continue
            gap = (dates[i] - dates[j]).days
            if 0 <= gap <= _WINDOW_DAYS:
                total += eur_amounts[j]

        needed = ["manager"]
        if total > _FINANCE_LIMIT:
            needed.append("finance")
        if total > _CFO_LIMIT:
            needed.append("cfo")
        result.append(needed)

    return result
