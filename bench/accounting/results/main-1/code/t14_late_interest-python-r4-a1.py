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
    for inv in invoices:
        due = date.fromisoformat(inv.due_date)
        pays = sorted(
            ((date.fromisoformat(p.date), p.amount) for p in inv.payments),
            key=lambda x: x[0],
        )
        paid_in_full = pays[-1][0] if pays else due
        days_late = max(0, (paid_in_full - due).days)

        if days_late == 0:
            interest = Decimal("0.00")
            fee = Decimal("0.00")
        else:
            balance = inv.amount
            for d, a in pays:
                if d <= due:
                    balance -= a
            cur = due
            weight = Decimal(0)
            for d, a in pays:
                if d <= due:
                    continue
                weight += balance * (d - cur).days
                balance -= a
                cur = d
            with localcontext() as ctx:
                ctx.prec = 60
                raw = weight * rate_pct / Decimal(36500)
                interest = raw.quantize(CENT, rounding=ROUND_HALF_UP)
            fee = FEE

        lines.append(LateCharge(inv.number, days_late, interest, fee))
        total += interest + fee

    return LateCharges(lines, total)
