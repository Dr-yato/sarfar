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


_CENT = Decimal("0.01")


def apply_payment(payment: Decimal, payment_date: str, items: list[OpenItem]) -> Application:
    """`payment` is in EUR and positive; `payment_date` is "YYYY-MM-DD"."""
    pay_date = date.fromisoformat(payment_date)

    pool = payment
    for it in items:
        if it.kind == "credit_note":
            pool += it.amount

    invoices = sorted(
        (it for it in items if it.kind == "invoice"),
        key=lambda i: (i.date, i.number),
    )

    lines: list[Applied] = []
    for inv in invoices:
        if pool <= 0:
            break
        discount = Decimal("0.00")
        if inv.discount_pct > 0:
            deadline = date.fromisoformat(inv.date) + timedelta(days=inv.discount_days)
            if pay_date <= deadline:
                discount = (inv.amount * inv.discount_pct / Decimal(100)).quantize(
                    _CENT, rounding=ROUND_HALF_UP
                )
        net = inv.amount - discount
        if pool >= net:
            lines.append(Applied(inv.number, net.quantize(_CENT), discount.quantize(_CENT)))
            pool -= net
        else:
            lines.append(Applied(inv.number, pool.quantize(_CENT), Decimal("0.00")))
            pool = Decimal("0.00")

    return Application(lines=lines, left_on_account=pool.quantize(_CENT))
