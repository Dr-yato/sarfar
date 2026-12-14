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


_CENT = Decimal("0.01")
_FEE = Decimal("40.00")


def late_charges(invoices: list[Invoice], rate_pct: Decimal) -> LateCharges:
    """`rate_pct` is the annual interest rate in percent, e.g. 11.27. Every amount is in EUR."""
    lines: list[LateCharge] = []
    total = Decimal("0.00")
    for inv in invoices:
        due = date.fromisoformat(inv.due_date)
        # Each part payment bears interest from the day after the due date
        # up to and including the day it reaches us.
        weighted = Decimal(0)
        last_days = 0
        for p in inv.payments:
            d = (date.fromisoformat(p.date) - due).days
            if d > 0:
                weighted += p.amount * d
            if d > last_days:
                last_days = d
        if last_days > 0:
            with localcontext() as ctx:
                ctx.prec = 60
                interest = (weighted * rate_pct / Decimal(36500)).quantize(
                    _CENT, rounding=ROUND_HALF_UP
                )
            fee = _FEE
        else:
            interest = Decimal("0.00")
            fee = Decimal("0.00")
        lines.append(LateCharge(inv.number, last_days, interest, fee))
        total += interest + fee
    return LateCharges(lines, total)
