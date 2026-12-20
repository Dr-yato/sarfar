from dataclasses import dataclass
from datetime import date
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
    # Unreported smaller deposits per customer, in the order they were made.
    pending: dict[str, list[CashDeposit]] = {}

    for dep in deposits:
        if dep.amount >= threshold:
            reports.append(Report("SINGLE", dep.customer, dep.date, dep.amount, [dep.id]))
            continue

        when = date.fromisoformat(dep.date)
        # Keep only unreported deposits whose date is within the window ending on `when`.
        kept = [
            p for p in pending.get(dep.customer, [])
            if (when - date.fromisoformat(p.date)).days < window_days
        ]
        kept.append(dep)

        total = sum((p.amount for p in kept), Decimal(0))
        if total >= threshold:
            reports.append(
                Report("LINKED", dep.customer, dep.date, total, [p.id for p in kept])
            )
            kept = []

        pending[dep.customer] = kept

    return reports
