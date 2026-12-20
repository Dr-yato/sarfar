from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class Request:
    requester: str
    vendor_id: int
    date: str
    amount: Decimal
    currency: str


def approvals(requests: list[Request], rates: dict[str, Decimal]) -> list[list[str]]:
    eur = []
    for r in requests:
        if r.currency == "EUR":
            rate = Decimal(1)
        elif r.currency in rates:
            rate = rates[r.currency]
        else:
            raise ValueError(f"no rate for {r.currency}")
        eur.append((r.amount * rate).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP))
    out = []
    for i, r in enumerate(requests):
        day = date.fromisoformat(r.date)
        total = eur[i]
        for j in range(i):
            p = requests[j]
            if p.requester == r.requester and p.vendor_id == r.vendor_id and (day - date.fromisoformat(p.date)).days <= 30:
                total += eur[j]
        roles = ["manager"]
        if total > Decimal("1000.00"):
            roles.append("finance")
        if total > Decimal("10000.00"):
            roles.append("cfo")
        out.append(roles)
    return out
