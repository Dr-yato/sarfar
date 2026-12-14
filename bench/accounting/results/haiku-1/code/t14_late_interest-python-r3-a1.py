from dataclasses import dataclass
from datetime import date, timedelta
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


LATE_FEE = Decimal("40.00")
CENT = Decimal("0.01")


def _invoice_charge(inv: Invoice, rate_pct: Decimal) -> LateCharge:
    if not inv.payments:
        raise ValueError(f"invoice {inv.number} has no payments")

    due = date.fromisoformat(inv.due_date)
    pays = [(date.fromisoformat(p.date), p.amount) for p in inv.payments]
    paid_on = max(d for d, _ in pays)
    days_late = max(0, (paid_on - due).days)

    if days_late == 0:
        return LateCharge(inv.number, 0, Decimal("0.00"), Decimal("0.00"))

    with localcontext() as ctx:
        ctx.prec = 60
        # Sum of outstanding balance over each interest-bearing day:
        # days after the due date up to and including the final payment day.
        # A payment reduces the balance from the day after it arrives, so on
        # day D the outstanding amount is invoice amount minus payments dated before D.
        balance_days = Decimal(0)
        day = due + timedelta(days=1)
        while day <= paid_on:
            received = sum((amt for d, amt in pays if d < day), Decimal(0))
            balance_days += inv.amount - received
            day += timedelta(days=1)

        # Actual days over a 365-day year; round once, to the cent.
        interest = (
            balance_days * rate_pct / (Decimal(100) * Decimal(365))
        ).quantize(CENT, rounding=ROUND_HALF_UP)

    return LateCharge(inv.number, days_late, interest, LATE_FEE)


def late_charges(invoices: list[Invoice], rate_pct: Decimal) -> LateCharges:
    """`rate_pct` is the annual interest rate in percent, e.g. 11.27. Every amount is in EUR."""
    lines = [_invoice_charge(inv, rate_pct) for inv in invoices]
    total = sum((line.interest + line.fee for line in lines), Decimal("0.00"))
    return LateCharges(lines=lines, total=total)
