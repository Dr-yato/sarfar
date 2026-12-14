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


def _to_eur(req: Request, rates: dict[str, Decimal]) -> Decimal:
    with localcontext() as ctx:
        ctx.prec = 60
        if req.currency == "EUR":
            rate = Decimal(1)
        else:
            rate = rates.get(req.currency)
            if rate is None:
                raise ValueError(f"no rate for currency {req.currency}")
        return (req.amount * rate).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)


def approvals(requests: list[Request], rates: dict[str, Decimal]) -> list[list[str]]:
    """`rates` maps a currency code to EUR per unit. Raise ValueError for an error."""
    # Validate and convert the whole batch first so any missing rate rejects everything.
    eur = [_to_eur(r, rates) for r in requests]
    dates = []
    for r in requests:
        try:
            dates.append(_date.fromisoformat(r.date))
        except (ValueError, TypeError) as e:
            raise ValueError(f"invalid date {r.date!r}") from e

    result: list[list[str]] = []
    for i, r in enumerate(requests):
        total = eur[i]
        for j in range(i):
            o = requests[j]
            if o.requester != r.requester or o.vendor_id != r.vendor_id:
                continue
            if 0 <= (dates[i] - dates[j]).days <= 30:
                total += eur[j]
        out = ["manager"]
        if total > Decimal(1000):
            out.append("finance")
        if total > Decimal(10000):
            out.append("cfo")
        result.append(out)
    return result
