from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class OpenItem:
    number: int
    kind: str               # "invoice" or "credit_note"
    date: str               # "YYYY-MM-DD"
    amount: Decimal         # EUR, always positive (also for a credit note)
    discount_pct: Decimal   # 0 for no discount; always 0 on a credit note
    discount_days: int


@dataclass
class Applied:
    number: int
    applied: Decimal
    discount: Decimal


@dataclass
class Application:
    lines: list[Applied]
    left_on_account: Decimal


CENT = Decimal("0.01")


def _q(d: Decimal) -> Decimal:
    return d.quantize(CENT, rounding=ROUND_HALF_UP)


def apply_payment(payment: Decimal, payment_date: str, items: list[OpenItem]) -> Application:
    """`payment` is in EUR and positive; `payment_date` is "YYYY-MM-DD"."""
    pay_date = date.fromisoformat(payment_date)
    pool = _q(payment)
    for it in items:
        if it.kind == "credit_note":
            pool += _q(it.amount)

    invoices = sorted(
        (it for it in items if it.kind == "invoice"),
        key=lambda i: (date.fromisoformat(i.date), i.number),
    )

    lines: list[Applied] = []
    zero = Decimal("0.00")
    for inv in invoices:
        if pool <= 0:
            break
        amount = _q(inv.amount)
        discount = zero
        due = amount
        if inv.discount_pct and inv.discount_pct > 0:
            deadline = date.fromisoformat(inv.date) + timedelta(days=inv.discount_days)
            if pay_date <= deadline:
                disc = _q(amount * inv.discount_pct / Decimal(100))
                if pool >= amount - disc:
                    discount = disc
                    due = amount - disc
        if pool >= due:
            applied = due
        else:
            applied = pool
            discount = zero
        pool -= applied
        if applied > 0 or discount > 0:
            lines.append(Applied(inv.number, applied, discount))

    return Application(lines, pool)
