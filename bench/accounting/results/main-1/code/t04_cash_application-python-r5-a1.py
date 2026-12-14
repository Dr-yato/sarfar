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
    available = Decimal(payment)
    for it in items:
        if it.kind == "credit_note":
            available += it.amount

    invoices = sorted(
        (it for it in items if it.kind == "invoice"),
        key=lambda i: (i.date, i.number),
    )

    lines: list[Applied] = []
    for inv in invoices:
        if available <= 0:
            break
        discount = Decimal("0.00")
        if inv.discount_pct > 0:
            deadline = date.fromisoformat(inv.date) + timedelta(days=inv.discount_days)
            if pay_date <= deadline:
                discount = _q(inv.amount * inv.discount_pct / Decimal(100))
        net = inv.amount - discount
        if available >= net:
            if net <= 0 and discount <= 0:
                continue
            lines.append(Applied(inv.number, _q(net), _q(discount)))
            available -= net
        else:
            lines.append(Applied(inv.number, _q(available), Decimal("0.00")))
            available = Decimal("0")

    return Application(lines=lines, left_on_account=_q(available))
