from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class OpenItem:
    number: int
    kind: str
    date: str
    amount: Decimal
    discount_pct: Decimal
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


def apply_payment(payment: Decimal, payment_date: str, items: list[OpenItem]) -> Application:
    funds = payment + sum((i.amount for i in items if i.kind == "credit_note"), Decimal(0))
    paid_on = date.fromisoformat(payment_date)
    lines = []
    for inv in sorted((i for i in items if i.kind == "invoice"), key=lambda i: (i.date, i.number)):
        if funds <= 0:
            break
        days = (paid_on - date.fromisoformat(inv.date)).days
        discount = Decimal(0)
        if inv.discount_pct > 0 and days <= inv.discount_days:
            discount = (inv.amount * inv.discount_pct / 100).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        due = inv.amount - discount
        if funds >= due:
            lines.append(Applied(inv.number, due, discount))
            funds -= due
        else:
            lines.append(Applied(inv.number, funds, Decimal(0)))
            funds = Decimal(0)
    return Application(lines, funds)
