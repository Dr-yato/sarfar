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


def apply_payment(payment: Decimal, payment_date: str, items: list[OpenItem]) -> Application:
    """`payment` is in EUR and positive; `payment_date` is "YYYY-MM-DD"."""
    if payment < 0:
        raise ValueError("payment must not be negative")

    pay_day = date.fromisoformat(payment_date)

    # Open credit notes are used up together with the payment.
    pool = Decimal(payment)
    invoices: list[OpenItem] = []
    for item in items:
        if item.kind == "credit_note":
            pool += item.amount
        elif item.kind == "invoice":
            invoices.append(item)
        else:
            raise ValueError(f"unknown item kind: {item.kind!r}")

    # Oldest first by invoice date, then by lower invoice number.
    invoices.sort(key=lambda inv: (inv.date, inv.number))

    lines: list[Applied] = []
    for inv in invoices:
        if pool <= 0:
            break

        # Early-payment discount applies only if paid on or before the deadline.
        discount = Decimal("0.00")
        if inv.discount_pct > 0:
            deadline = date.fromisoformat(inv.date) + timedelta(days=inv.discount_days)
            if pay_day <= deadline:
                discount = (inv.amount * inv.discount_pct / Decimal(100)).quantize(
                    Decimal("0.01"), rounding=ROUND_HALF_UP
                )

        net_due = inv.amount - discount
        if pool >= net_due:
            # Fully settled, with discount if granted.
            lines.append(Applied(number=inv.number, applied=net_due, discount=discount))
            pool -= net_due
        else:
            # Part payment: whatever is left, no discount.
            lines.append(Applied(number=inv.number, applied=pool, discount=Decimal("0.00")))
            pool = Decimal("0")

    return Application(lines=lines, left_on_account=pool)
