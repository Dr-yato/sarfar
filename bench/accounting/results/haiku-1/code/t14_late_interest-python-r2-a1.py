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


_FEE = Decimal("40.00")
_CENT = Decimal("0.01")


def _ordinal(s: str) -> int:
    return date.fromisoformat(s).toordinal()


def _balance_days(invoice: Invoice, start: int, end: int) -> Decimal:
    """Sum of outstanding balance over each day in [start, end] (ordinals, inclusive).

    A payment received on day P reduces the balance from day P + 1 onward.
    Payments received before `start` are already reflected in the opening balance.
    """
    if end < start:
        return Decimal(0)

    balance = invoice.amount
    total = Decimal(0)
    current = start

    for p in sorted(invoice.payments, key=lambda q: _ordinal(q.date)):
        pd = _ordinal(p.date)
        if pd < start:
            balance -= p.amount
            continue
        if pd > end:
            break
        # Days current..pd are charged at the balance before this payment.
        total += balance * (pd - current + 1)
        balance -= p.amount
        current = pd + 1

    if current <= end:
        total += balance * (end - current + 1)

    return total


def late_charges(invoices: list[Invoice], rate_pct: Decimal) -> LateCharges:
    """`rate_pct` is the annual interest rate in percent, e.g. 11.27. Every amount is in EUR."""
    lines: list[LateCharge] = []
    total = Decimal("0.00")

    with localcontext() as ctx:
        ctx.prec = 60
        for inv in invoices:
            due = _ordinal(inv.due_date)
            paid_in_full = max(_ordinal(p.date) for p in inv.payments)
            days_late = max(0, paid_in_full - due)

            if days_late > 0:
                # Interest runs from the day after the due date through the day of final payment.
                bd = _balance_days(inv, due + 1, paid_in_full)
                # rate is annual percent over a 365-day year: bd * rate / 100 / 365
                interest = (bd * rate_pct / Decimal(36500)).quantize(_CENT, rounding=ROUND_HALF_UP)
                fee = _FEE
            else:
                interest = Decimal("0.00")
                fee = Decimal("0.00")

            lines.append(LateCharge(number=inv.number, days_late=days_late,
                                    interest=interest, fee=fee))
            total += interest + fee

    return LateCharges(lines=lines, total=total)
