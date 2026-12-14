import math
from dataclasses import dataclass
from datetime import date
from decimal import Decimal
from fractions import Fraction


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


def _round_half_up_to_cents(x: Fraction) -> int:
    """Round an exact rational amount (in EUR) to whole cents, halves away from zero."""
    cents = x * 100
    if cents >= 0:
        return math.floor(cents + Fraction(1, 2))
    return -math.floor(-cents + Fraction(1, 2))


def late_charges(invoices: list[Invoice], rate_pct: Decimal) -> LateCharges:
    """`rate_pct` is the annual interest rate in percent, e.g. 11.27. Every amount is in EUR."""
    rate = Fraction(rate_pct)
    lines: list[LateCharge] = []
    total = Decimal("0.00")

    for inv in invoices:
        due = date.fromisoformat(inv.due_date)
        pays = sorted(
            ((date.fromisoformat(p.date), Fraction(p.amount)) for p in inv.payments),
            key=lambda t: t[0],
        )
        if not pays:
            raise ValueError(f"invoice {inv.number} has no payments")

        final = pays[-1][0]
        days_late = max(0, (final - due).days)

        # Balance-days: sum over each day d in (due, final] of the balance that
        # bears interest on day d. A payment received on day P reduces the balance
        # from day P+1 onward; payments on or before the due date reduce it from the start.
        bal = Fraction(inv.amount)
        cur = due
        balance_days = Fraction(0)
        for when, amt in pays:
            if when > cur:
                balance_days += bal * (when - cur).days
                cur = when
            bal -= amt

        if days_late > 0:
            interest_exact = balance_days * rate / 36500   # rate/100 per year, over 365 days
            interest = Decimal(_round_half_up_to_cents(interest_exact)).scaleb(-2)
            fee = _FEE
        else:
            interest = Decimal("0.00")
            fee = Decimal("0.00")

        lines.append(LateCharge(number=inv.number, days_late=days_late,
                                interest=interest, fee=fee))
        total += interest + fee

    return LateCharges(lines=lines, total=total)
