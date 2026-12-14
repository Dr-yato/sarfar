from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext

from dataclasses import dataclass
from decimal import Decimal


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


def _charge_for_invoice(inv: Invoice, rate_pct: Decimal) -> LateCharge:
    due = date.fromisoformat(inv.due_date)
    paid_in_full = max(date.fromisoformat(p.date) for p in inv.payments)
    days_late = (paid_in_full - due).days

    if days_late <= 0:
        return LateCharge(inv.number, 0, Decimal("0.00"), Decimal("0.00"))

    with localcontext() as ctx:
        ctx.prec = 60
        # Interest days run from the day after the due date up to and including
        # the day the invoice was paid in full (T). A payment dated pd reduces the
        # balance on days d with d > pd, and d > due, so it is outstanding for
        # (T - max(pd, due)) interest days less than the full period.
        balance_days = inv.amount * days_late
        for p in inv.payments:
            pd = date.fromisoformat(p.date)
            effective_start = max(pd, due)
            reduced_days = (paid_in_full - effective_start).days
            if reduced_days > 0:
                balance_days -= p.amount * reduced_days

        interest = (balance_days * rate_pct / Decimal(36500)).quantize(
            CENT, rounding=ROUND_HALF_UP
        )

    return LateCharge(inv.number, days_late, interest, LATE_FEE)


def late_charges(invoices: list[Invoice], rate_pct: Decimal) -> LateCharges:
    """`rate_pct` is the annual interest rate in percent, e.g. 11.27. Every amount is in EUR."""
    lines = [_charge_for_invoice(inv, rate_pct) for inv in invoices]
    total = sum((line.interest + line.fee for line in lines), Decimal("0.00"))
    return LateCharges(lines=lines, total=total)
