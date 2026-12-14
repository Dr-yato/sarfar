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


CENT = Decimal("0.01")
FEE = Decimal("40.00")


def late_charges(invoices: list[Invoice], rate_pct: Decimal) -> LateCharges:
    """`rate_pct` is the annual interest rate in percent, e.g. 11.27. Every amount is in EUR."""
    lines: list[LateCharge] = []
    total = Decimal("0.00")
    with localcontext() as ctx:
        ctx.prec = 60
        rate = Decimal(rate_pct)
        for inv in invoices:
            due = date.fromisoformat(inv.due_date)
            pays = [(date.fromisoformat(p.date), p.amount) for p in inv.payments]
            end = max(d for d, _ in pays)
            days_late = max(0, (end - due).days)
            if days_late == 0:
                interest = Decimal("0.00")
                fee = Decimal("0.00")
            else:
                balance_days = inv.amount * days_late
                for d, amt in pays:
                    start = max(d, due)
                    n = (end - start).days
                    if n > 0:
                        balance_days -= amt * n
                interest = (balance_days * rate / Decimal(100) / Decimal(365)).quantize(
                    CENT, rounding=ROUND_HALF_UP
                )
                fee = FEE
            lines.append(LateCharge(inv.number, days_late, interest, fee))
            total += interest + fee
    return LateCharges(lines, total.quantize(CENT))
