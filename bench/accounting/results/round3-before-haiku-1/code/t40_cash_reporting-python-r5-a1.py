from dataclasses import dataclass
from datetime import date, timedelta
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
    if window_days < 1:
        raise ValueError("window_days must be at least 1")

    reports: list[Report] = []
    # Unreported smaller deposits per customer, as (deposit, parsed date) in order made.
    pending: dict[str, list[tuple[CashDeposit, date]]] = {}

    for dep in deposits:
        day = date.fromisoformat(dep.date)

        if dep.amount >= threshold:
            reports.append(Report("SINGLE", dep.customer, dep.date, dep.amount, [dep.id]))
            continue

        # A window of N days ending on `day` covers day - (N - 1) through day inclusive.
        cutoff = day - timedelta(days=window_days - 1)
        items = [(x, xd) for (x, xd) in pending.get(dep.customer, []) if xd >= cutoff]
        items.append((dep, day))

        total = sum((x.amount for x, _ in items), Decimal(0))
        if total >= threshold:
            reports.append(
                Report("LINKED", dep.customer, dep.date, total, [x.id for x, _ in items])
            )
            pending[dep.customer] = []
        else:
            pending[dep.customer] = items

    return reports
