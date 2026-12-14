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
_ZERO = Decimal("0.00")
_CENT = Decimal("0.01")
_DAYS_TIMES_PCT_BASE = Decimal("36500")  # 100 (percent) * 365 (day-count basis)


def late_charges(invoices: list[Invoice], rate_pct: Decimal) -> LateCharges:
    """`rate_pct` is the annual interest rate in percent, e.g. 11.27. Every amount is in EUR."""
    rate = Decimal(str(rate_pct))
    lines: list[LateCharge] = []
    total = _ZERO

    with localcontext() as ctx:
        ctx.prec = 50
        for inv in invoices:
            if not inv.payments:
                raise ValueError(f"invoice {inv.number} has no payments")

            due = date.fromisoformat(inv.due_date)
            paid_full = max(date.fromisoformat(p.date) for p in inv.payments)
            days_late = max(0, (paid_full - due).days)

            if days_late == 0:
                interest = _ZERO
                fee = _ZERO
            else:
                # Balance-days: each day from due+1 through paid_full, counting the
                # outstanding amount. A payment on date p reduces the balance from
                # max(due, p) onward (payments on/before due reduce it from the start).
                balance_days = inv.amount * days_late
                for p in inv.payments:
                    p_date = date.fromisoformat(p.date)
                    reduced_from = max(due, p_date)
                    balance_days -= p.amount * (paid_full - reduced_from).days

                interest = (
                    balance_days * rate / _DAYS_TIMES_PCT_BASE
                ).quantize(_CENT, rounding=ROUND_HALF_UP)
                fee = _FEE

            lines.append(
                LateCharge(
                    number=inv.number,
                    days_late=days_late,
                    interest=interest,
                    fee=fee,
                )
            )
            total = total + interest + fee

    return LateCharges(lines=lines, total=total)
