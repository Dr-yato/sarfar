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
    # Per customer: unreported smaller deposits, as (deposit date, deposit), in the order made.
    pending: dict[str, list[tuple[date, CashDeposit]]] = {}

    for d in deposits:
        if d.amount >= threshold:
            reports.append(Report("SINGLE", d.customer, d.date, d.amount, [d.id]))
            continue

        today = date.fromisoformat(d.date)
        # The window covers `window_days` calendar days ending on today.
        cutoff = today - timedelta(days=window_days - 1)

        # Keep only unreported deposits still inside the window, then add this one.
        queue = [(when, item) for when, item in pending.get(d.customer, []) if when >= cutoff]
        queue.append((today, d))

        total = sum((item.amount for _, item in queue), Decimal(0))
        if total >= threshold:
            reports.append(
                Report("LINKED", d.customer, d.date, total, [item.id for _, item in queue])
            )
            pending[d.customer] = []
        else:
            pending[d.customer] = queue

    return reports
