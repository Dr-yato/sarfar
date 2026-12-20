from dataclasses import dataclass
from datetime import date as _date
from decimal import Decimal


@dataclass
class CashDeposit:
    id: str
    customer: str
    date: str          # "YYYY-MM-DD"
    amount: Decimal    # EUR, always positive


@dataclass
class Report:
    kind: str                # "SINGLE" or "LINKED"
    customer: str
    date: str                # "YYYY-MM-DD", the deposit that caused the report
    total: Decimal
    deposit_ids: list[str]


def cash_reports(deposits: list[CashDeposit], threshold: Decimal, window_days: int) -> list[Report]:
    """`threshold` is in EUR; `window_days` is the window length in calendar days."""
    reports: list[Report] = []
    # customer -> list of (ordinal day, deposit) not yet reported, smaller than threshold
    pending: dict[str, list[tuple[int, CashDeposit]]] = {}

    for dep in deposits:
        day = _date.fromisoformat(dep.date).toordinal()

        if dep.amount >= threshold:
            reports.append(Report("SINGLE", dep.customer, dep.date, dep.amount, [dep.id]))
            continue

        items = pending.setdefault(dep.customer, [])
        items.append((day, dep))
        earliest = day - (window_days - 1)
        items = [(d, x) for d, x in items if d >= earliest]
        pending[dep.customer] = items

        total = sum((x.amount for _, x in items), Decimal(0))
        if total >= threshold:
            reports.append(
                Report("LINKED", dep.customer, dep.date, total, [x.id for _, x in items])
            )
            pending[dep.customer] = []

    return reports
