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


def _cents(value: Decimal) -> Decimal:
    return value.quantize(_CENT, rounding=ROUND_HALF_UP)


def _discount_eligible(item: OpenItem, payment_date: date) -> bool:
    if item.discount_pct <= 0 or item.discount_days <= 0:
        return False
    invoice_date = date.fromisoformat(item.date)
    return (payment_date - invoice_date).days <= item.discount_days


def apply_payment(payment: Decimal, payment_date: str, items: list[OpenItem]) -> Application:
    """`payment` is in EUR and positive; `payment_date` is "YYYY-MM-DD"."""
    if payment < 0:
        raise ValueError("payment must not be negative")

    pay_on = date.fromisoformat(payment_date)

    # Credit notes are used up together with the payment.
    pool = payment
    for item in items:
        if item.kind == "credit_note":
            pool += item.amount

    # Invoices are settled oldest first; ties broken by lower invoice number.
    invoices = sorted(
        (item for item in items if item.kind == "invoice"),
        key=lambda item: (date.fromisoformat(item.date), item.number),
    )

    lines: list[Applied] = []
    for invoice in invoices:
        if pool <= 0:
            break

        granted = Decimal("0.00")
        if _discount_eligible(invoice, pay_on):
            discount = _cents(invoice.amount * invoice.discount_pct.scaleb(-2))
            needed = invoice.amount - discount
            if pool >= needed:
                applied = needed
                granted = discount
            else:
                # Part payment: no discount is earned.
                applied = pool
        else:
            applied = min(pool, invoice.amount)

        if applied > 0:
            lines.append(
                Applied(
                    number=invoice.number,
                    applied=_cents(applied),
                    discount=_cents(granted),
                )
            )
            pool -= applied

    return Application(lines=lines, left_on_account=_cents(pool))
