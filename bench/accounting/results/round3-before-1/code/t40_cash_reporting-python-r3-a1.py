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
    # customer -> list of (date, deposit) for unreported smaller deposits, in order made
    pending: dict[str, list[tuple[_date, CashDeposit]]] = {}

    for dep in deposits:
        if dep.amount >= threshold:
            reports.append(Report("SINGLE", dep.customer, dep.date, dep.amount, [dep.id]))
            continue

        d = _date.fromisoformat(dep.date)
        start = d - timedelta(days=max(window_days, 1) - 1)
        items = pending.get(dep.customer, [])
        # Dates only move forward, so older entries can never count again.
        items = [(dd, x) for dd, x in items if dd >= start]
        items.append((d, dep))

        total = sum((x.amount for _, x in items), Decimal(0))
        if total >= threshold:
            reports.append(
                Report("LINKED", dep.customer, dep.date, total, [x.id for _, x in items])
            )
            items = []
        pending[dep.customer] = items

    return reports
