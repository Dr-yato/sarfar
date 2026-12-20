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
_ZERO = Decimal("0")


def _to_cents(x: Decimal) -> Decimal:
    return x.quantize(_CENT, rounding=ROUND_HALF_UP)


def _discount_if_in_time(item: OpenItem, payment_date: date) -> Decimal | None:
    """Return the discount amount if the payment qualifies for it, else None."""
    if item.discount_pct <= 0:
        return None
    deadline = date.fromisoformat(item.date) + timedelta(days=item.discount_days)
    if payment_date > deadline:
        return None
    return _to_cents(item.amount * item.discount_pct / Decimal(100))


def apply_payment(payment: Decimal, payment_date: str, items: list[OpenItem]) -> Application:
    """`payment` is in EUR and positive; `payment_date` is "YYYY-MM-DD"."""
    pay_day = date.fromisoformat(payment_date)

    # Open credit notes are combined with the payment into one pool of funds.
    pool = payment
    for item in items:
        if item.kind == "credit_note":
            pool += item.amount

    # Settle invoices oldest first; ties broken by lower invoice number.
    invoices = sorted(
        (item for item in items if item.kind == "invoice"),
        key=lambda item: (item.date, item.number),
    )

    lines: list[Applied] = []
    for inv in invoices:
        if pool <= _ZERO:
            break

        discount = _discount_if_in_time(inv, pay_day)
        if discount is not None and pool >= inv.amount - discount:
            # Full settlement with early-payment discount.
            applied = inv.amount - discount
            granted = discount
        else:
            # Full payment without discount, or a part payment (no discount).
            applied = min(pool, inv.amount)
            granted = _ZERO

        if applied <= _ZERO:
            continue

        pool -= applied
        lines.append(Applied(number=inv.number, applied=applied, discount=granted))

    return Application(lines=lines, left_on_account=pool)
