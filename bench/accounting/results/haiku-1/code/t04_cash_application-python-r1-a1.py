from dataclasses import dataclass
from datetime import date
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


def _cents(x: Decimal) -> Decimal:
    return x.quantize(_CENT, rounding=ROUND_HALF_UP)


def apply_payment(payment: Decimal, payment_date: str, items: list[OpenItem]) -> Application:
    """`payment` is in EUR and positive; `payment_date` is "YYYY-MM-DD"."""
    pay_day = date.fromisoformat(payment_date)

    # Open credit notes are used up together with the payment.
    pool = Decimal(payment)
    for item in items:
        if item.kind == "credit_note":
            pool += item.amount

    # Invoices oldest first; ties broken by lower invoice number.
    invoices = sorted(
        (item for item in items if item.kind == "invoice"),
        key=lambda item: (date.fromisoformat(item.date), item.number),
    )

    lines: list[Applied] = []
    for inv in invoices:
        if pool <= 0:
            break

        discount = Decimal("0")
        days_elapsed = (pay_day - date.fromisoformat(inv.date)).days
        if inv.discount_pct > 0 and days_elapsed <= inv.discount_days:
            discount = _cents(inv.amount * inv.discount_pct / Decimal(100))

        net = inv.amount - discount
        if pool >= net:
            applied = net
        else:
            # Part payment: no discount is earned.
            applied = pool
            discount = Decimal("0")

        pool -= applied

        applied = _cents(applied)
        discount = _cents(discount)
        if applied > 0 or discount > 0:
            lines.append(Applied(number=inv.number, applied=applied, discount=discount))

    return Application(lines=lines, left_on_account=_cents(pool))
