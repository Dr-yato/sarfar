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
    # Per customer: unreported smaller deposits, with their parsed dates, in the order made.
    pending: dict[str, list[tuple[CashDeposit, date]]] = {}

    for dep in deposits:
        d = date.fromisoformat(dep.date)

        if dep.amount >= threshold:
            reports.append(Report("SINGLE", dep.customer, dep.date, dep.amount, [dep.id]))
            continue

        queue = pending.setdefault(dep.customer, [])
        # Keep only deposits whose date falls within the window ending on this deposit's date.
        # A deposit on date pd is in the window if (d - pd) is at most window_days - 1.
        queue[:] = [(p, pd) for (p, pd) in queue if (d - pd).days < window_days]
        queue.append((dep, d))

        total = sum((p.amount for p, _ in queue), Decimal(0))
        if total >= threshold:
            reports.append(
                Report("LINKED", dep.customer, dep.date, total, [p.id for p, _ in queue])
            )
            queue.clear()

    return reports
