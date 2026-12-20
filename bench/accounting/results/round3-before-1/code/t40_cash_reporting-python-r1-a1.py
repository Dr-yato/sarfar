from dataclasses import dataclass
from datetime import date as _date, timedelta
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
    pending: dict[str, list[tuple[_date, CashDeposit]]] = {}
    span = timedelta(days=max(window_days, 1) - 1)

    for dep in deposits:
        d = _date.fromisoformat(dep.date)
        if dep.amount >= threshold:
            reports.append(Report("SINGLE", dep.customer, dep.date, dep.amount, [dep.id]))
            continue
        start = d - span
        items = [(pd, p) for pd, p in pending.get(dep.customer, []) if pd >= start]
        items.append((d, dep))
        total = sum((p.amount for _, p in items), Decimal(0))
        if total >= threshold:
            reports.append(Report("LINKED", dep.customer, dep.date, total,
                                  [p.id for _, p in items]))
            pending[dep.customer] = []
        else:
            pending[dep.customer] = items

    return reports
