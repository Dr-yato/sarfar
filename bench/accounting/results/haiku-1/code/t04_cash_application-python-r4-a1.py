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
_HUNDRED = Decimal("100")
_ZERO = Decimal("0.00")


def _cents(value: Decimal) -> Decimal:
    return value.quantize(_CENT, rounding=ROUND_HALF_UP)


def _parse_date(text: str) -> date:
    return date.fromisoformat(text)


def apply_payment(payment: Decimal, payment_date: str, items: list[OpenItem]) -> Application:
    """`payment` is in EUR and positive; `payment_date` is "YYYY-MM-DD"."""
    pay_day = _parse_date(payment_date)

    credits: list[OpenItem] = []
    invoices: list[OpenItem] = []
    for item in items:
        if item.kind == "credit_note":
            credits.append(item)
        elif item.kind == "invoice":
            invoices.append(item)
        else:
            raise ValueError(f"unknown item kind: {item.kind!r}")

    # Open credit notes are used up together with the payment.
    pool = payment
    for credit in credits:
        pool += credit.amount

    # Settle invoices oldest first; ties broken by lower invoice number.
    ordered = sorted(invoices, key=lambda inv: (_parse_date(inv.date), inv.number))

    lines: list[Applied] = []
    for inv in ordered:
        amount = _cents(inv.amount)

        discount = _ZERO
        eligible = (
            inv.discount_pct > 0
            and inv.discount_days > 0
            and (pay_day - _parse_date(inv.date)).days <= inv.discount_days
        )
        if eligible:
            discount = _cents(amount * inv.discount_pct / _HUNDRED)

        cash_needed = amount - discount

        if pool >= cash_needed:
            # Fully settled; the discount (if any) is granted.
            applied = cash_needed
            granted = discount
        else:
            # Part payment with whatever is left; no discount.
            applied = pool
            granted = _ZERO

        pool -= applied

        if applied > 0 or granted > 0:
            lines.append(Applied(number=inv.number, applied=_cents(applied), discount=_cents(granted)))

    return Application(lines=lines, left_on_account=_cents(pool))
