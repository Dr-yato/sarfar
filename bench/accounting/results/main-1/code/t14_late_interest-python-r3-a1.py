from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class Payment:
    date: str         # "YYYY-MM-DD", the day the money reached us
    amount: Decimal   # EUR, positive


@dataclass
class Invoice:
    number: int
    amount: Decimal           # EUR, positive
    due_date: str             # "YYYY-MM-DD"
    payments: list[Payment]   # in date order; they add up to the invoice amount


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
    """`rate_pct` is the annual interest rate in percent, e.g. 11.27. Every amount is in EUR."""
    cent = Decimal("0.01")
    fee_amount = Decimal("40.00")
    lines: list[LateCharge] = []
    total = Decimal("0.00")
    rate = Decimal(rate_pct)

    for inv in invoices:
        due = date.fromisoformat(inv.due_date)
        if inv.payments:
            final = max(date.fromisoformat(p.date) for p in inv.payments)
        else:
            final = due
        days_late = max(0, (final - due).days)

        if days_late == 0:
            interest = Decimal("0.00")
            fee = Decimal("0.00")
        else:
            balance_days = inv.amount * days_late
            for p in inv.payments:
                pd = date.fromisoformat(p.date)
                reduced_days = (final - max(pd, due)).days
                balance_days -= p.amount * reduced_days
            with localcontext() as ctx:
                ctx.prec = 60
                raw = balance_days * rate / Decimal(36500)
                interest = raw.quantize(cent, rounding=ROUND_HALF_UP)
            fee = fee_amount

        lines.append(LateCharge(inv.number, days_late, interest, fee))
        total += interest + fee

    return LateCharges(lines, total)
