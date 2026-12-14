from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class Payment:
    date: str
    amount: Decimal


@dataclass
class Invoice:
    number: int
    amount: Decimal
    due_date: str
    payments: list[Payment]


@dataclass
class LateCharge:
    number: int
    days_late: int
    interest: Decimal
    fee: Decimal


@dataclass
class LateCharges:
    lines: list[LateCharge]
    total: Decimal


def late_charges(invoices: list[Invoice], rate_pct: Decimal) -> LateCharges:
    lines = []
    total = Decimal("0.00")
    for inv in invoices:
        due = date.fromisoformat(inv.due_date)
        balance = inv.amount
        last = due          # interest has been counted up to and including this day
        euro_days = Decimal(0)
        for p in inv.payments:
            day = date.fromisoformat(p.date)
            if day > last:
                euro_days += balance * (day - last).days
                last = day
            balance -= p.amount
        days_late = max(0, (date.fromisoformat(inv.payments[-1].date) - due).days)
        interest = (euro_days * rate_pct / 36500).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        fee = Decimal("40.00") if days_late > 0 else Decimal("0.00")
        lines.append(LateCharge(inv.number, days_late, interest, fee))
        total += interest + fee
    return LateCharges(lines, total)
