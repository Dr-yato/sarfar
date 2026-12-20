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

    with localcontext() as ctx:
        ctx.prec = 60
        for inv in invoices:
            due = date.fromisoformat(inv.due_date)
            pays = sorted(
                ((date.fromisoformat(p.date), p.amount) for p in inv.payments),
                key=lambda x: x[0],
            )
            # Day the invoice was paid in full
            cum = Decimal(0)
            paid = None
            for d, a in pays:
                cum += a
                if cum >= inv.amount:
                    paid = d
                    break
            if paid is None:
                paid = pays[-1][0] if pays else due

            days_late = max((paid - due).days, 0)
            if days_late > 0:
                balance_days = inv.amount * days_late
                for d, a in pays:
                    reduce_days = (paid - max(d, due)).days
                    if reduce_days > 0:
                        balance_days -= a * reduce_days
                interest = (balance_days * rate_pct / Decimal(100) / Decimal(365)).quantize(
                    cent, rounding=ROUND_HALF_UP
                )
                fee = fee_amount
            else:
                interest = Decimal("0.00")
                fee = Decimal("0.00")

            lines.append(LateCharge(inv.number, days_late, interest, fee))
            total += interest + fee

    return LateCharges(lines=lines, total=total)
