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
    # Per customer: unreported smaller deposits, as (date, deposit) in input order.
    pending: dict[str, list[tuple[date, CashDeposit]]] = {}

    for d in deposits:
        day = date.fromisoformat(d.date)

        if d.amount >= threshold:
            reports.append(Report("SINGLE", d.customer, d.date, d.amount, [d.id]))
            continue

        # Window ends on the day of the new deposit and spans window_days calendar days.
        earliest = day.toordinal() - (window_days - 1)
        items = [
            (dt, dep)
            for dt, dep in pending.get(d.customer, [])
            if dt.toordinal() >= earliest
        ]
        items.append((day, d))

        total = sum((dep.amount for _, dep in items), Decimal(0))
        if total >= threshold:
            reports.append(
                Report("LINKED", d.customer, d.date, total, [dep.id for _, dep in items])
            )
            pending[d.customer] = []
        else:
            pending[d.customer] = items

    return reports
