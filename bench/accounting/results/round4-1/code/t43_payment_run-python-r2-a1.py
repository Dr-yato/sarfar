import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, InvalidOperation
from typing import Optional

# How the JSON documents write values:
#   an amount of money (`Decimal` below, always EUR) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3
#   a value that may be absent (`Optional`) is null


@dataclass
class Supplier:
    supplier_id: str
    name: str
    iban: str                # a secret: never write it out in full


@dataclass
class OpenItem:
    supplier_id: str
    document_number: str
    amount: Decimal          # EUR; negative for a credit note
    due_date: date
    discount_until: Optional[date]   # last day of the cash discount; None when there is none
    discount_pct: Decimal    # percent; 0 when there is no discount
    blocked: bool            # payment block

    def __post_init__(self):
        if self.discount_pct < 0:
            raise ValueError("the discount percentage must not be negative")


@dataclass
class PaymentRunRequest:     # the document that comes in
    run_date: date
    next_run_date: date
    suppliers: list[Supplier]
    open_items: list[OpenItem]


@dataclass
class PaidItem:
    document_number: str
    amount: Decimal          # EUR, the open amount
    discount: Decimal        # EUR
    paid: Decimal            # EUR


@dataclass
class Payment:
    supplier_id: str
    name: str
    account: str             # the supplier's IBAN, masked: "****" and its last four characters
    items: list[PaidItem]    # in the order of `open_items`
    discount: Decimal        # EUR
    amount: Decimal          # EUR


@dataclass
class PaymentProposal:       # the document to return
    payments: list[Payment]  # in order of supplier number
    total: Decimal           # EUR
    discount_taken: Decimal  # EUR


CENT = Decimal("0.01")


def _str(v, what):
    if not isinstance(v, str):
        raise ValueError(f"{what} must be a string")
    return v


def _date(v, what) -> date:
    try:
        return date.fromisoformat(_str(v, what))
    except ValueError:
        raise ValueError(f"{what} is not a valid date")


def _dec(v, what) -> Decimal:
    s = _str(v, what)
    try:
        d = Decimal(s)
    except InvalidOperation:
        raise ValueError(f"{what} is not a valid number")
    if not d.is_finite():
        raise ValueError(f"{what} is not a finite number")
    return d


def _money(v, what) -> Decimal:
    if not isinstance(v, dict):
        raise ValueError(f"{what} must be an amount object")
    if v.get("currency") != "EUR":
        raise ValueError(f"{what} must be in EUR")
    d = _dec(v.get("amount"), what)
    if d != d.quantize(CENT):
        raise ValueError(f"{what} has more than two decimal places")
    return d.quantize(CENT)


def _out(d: Decimal) -> dict:
    return {"amount": str(d.quantize(CENT)), "currency": "EUR"}


def _sort_key(sid: str):
    return (0, int(sid), sid) if sid.isdigit() else (1, 0, sid)


def propose_payments(text: str) -> str:
    try:
        doc = json.loads(text)
    except ValueError:
        raise ValueError("not valid JSON")
    if not isinstance(doc, dict):
        raise ValueError("document must be an object")
    run = _date(doc.get("run_date"), "run_date")
    nxt = _date(doc.get("next_run_date"), "next_run_date")

    sup_raw = doc.get("suppliers")
    items_raw = doc.get("open_items")
    if not isinstance(sup_raw, list) or not isinstance(items_raw, list):
        raise ValueError("suppliers and open_items must be lists")

    suppliers: dict[str, Supplier] = {}
    for s in sup_raw:
        if not isinstance(s, dict):
            raise ValueError("supplier must be an object")
        sup = Supplier(_str(s.get("supplier_id"), "supplier_id"),
                       _str(s.get("name"), "name"),
                       _str(s.get("iban"), "iban"))
        if sup.supplier_id in suppliers:
            raise ValueError("duplicate supplier")
        suppliers[sup.supplier_id] = sup

    items: list[OpenItem] = []
    for it in items_raw:
        if not isinstance(it, dict):
            raise ValueError("item must be an object")
        du = it.get("discount_until")
        blocked = it.get("blocked")
        if not isinstance(blocked, bool):
            raise ValueError("blocked must be a boolean")
        items.append(OpenItem(
            supplier_id=_str(it.get("supplier_id"), "supplier_id"),
            document_number=_str(it.get("document_number"), "document_number"),
            amount=_money(it.get("amount"), "amount"),
            due_date=_date(it.get("due_date"), "due_date"),
            discount_until=None if du is None else _date(du, "discount_until"),
            discount_pct=_dec(it.get("discount_pct"), "discount_pct"),
            blocked=blocked,
        ))

    by_supplier: dict[str, list[PaidItem]] = {}
    for it in items:
        if it.supplier_id not in suppliers:
            raise ValueError("item for unknown supplier")
        if it.blocked:
            continue
        discount = Decimal("0.00")
        if it.amount < 0:
            pass  # credit note: always in the run, full amount
        else:
            open_now = (it.discount_until is not None
                        and it.discount_pct > 0
                        and it.discount_until >= run)
            can_wait = nxt <= it.due_date
            if open_now and nxt > it.discount_until:
                can_wait = False
            if can_wait:
                continue
            if open_now:
                discount = (it.amount * it.discount_pct / 100).quantize(
                    CENT, rounding=ROUND_HALF_UP)
        by_supplier.setdefault(it.supplier_id, []).append(
            PaidItem(it.document_number, it.amount, discount, it.amount - discount))

    payments: list[Payment] = []
    total = Decimal("0.00")
    total_disc = Decimal("0.00")
    for sid in sorted(by_supplier, key=_sort_key):
        pitems = by_supplier[sid]
        amount = sum((p.paid for p in pitems), Decimal("0.00"))
        if amount <= 0:
            continue
        disc = sum((p.discount for p in pitems), Decimal("0.00"))
        sup = suppliers[sid]
        payments.append(Payment(sid, sup.name, "****" + sup.iban[-4:], pitems, disc, amount))
        total += amount
        total_disc += disc

    result = {
        "payments": [
            {
                "supplier_id": p.supplier_id,
                "name": p.name,
                "account": p.account,
                "items": [
                    {
                        "document_number": i.document_number,
                        "amount": _out(i.amount),
                        "discount": _out(i.discount),
                        "paid": _out(i.paid),
                    }
                    for i in p.items
                ],
                "discount": _out(p.discount),
                "amount": _out(p.amount),
            }
            for p in payments
        ],
        "total": _out(total),
        "discount_taken": _out(total_disc),
    }
    return json.dumps(result)
