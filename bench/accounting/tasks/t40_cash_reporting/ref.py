from dataclasses import dataclass
from datetime import date
from decimal import Decimal


@dataclass
class CashDeposit:
    id: str
    customer: str
    date: str
    amount: Decimal


@dataclass
class Report:
    kind: str
    customer: str
    date: str
    total: Decimal
    deposit_ids: list[str]


def cash_reports(deposits: list[CashDeposit], threshold: Decimal, window_days: int) -> list[Report]:
    reports = []
    reported = set()
    for i, d in enumerate(deposits):
        if d.amount >= threshold:
            reported.add(i)
            reports.append(Report("SINGLE", d.customer, d.date, d.amount, [d.id]))
            continue
        today = date.fromisoformat(d.date)
        group = [j for j in range(i + 1)
                 if j not in reported and deposits[j].customer == d.customer
                 and deposits[j].amount < threshold
                 and (today - date.fromisoformat(deposits[j].date)).days < window_days]
        total = sum((deposits[j].amount for j in group), Decimal("0"))
        if total >= threshold:
            reported.update(group)
            reports.append(Report("LINKED", d.customer, d.date, total, [deposits[j].id for j in group]))
    return reports
