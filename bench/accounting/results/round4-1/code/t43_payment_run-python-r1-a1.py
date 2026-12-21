import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, InvalidOperation, ROUND_HALF_UP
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


def _dec(v, what):
    if isinstance(v, bool) or not isinstance(v, (str, int, Decimal)):
        raise ValueError(f"{what} must be a decimal string")
    try:
        d = Decimal(v)
    except (InvalidOperation, ValueError):
        raise ValueError(f"{what} is not a number")
    if not d.is_finite():
        raise ValueError(f"{what} is not finite")
    return d


def _date(v, what):
    if not isinstance(v, str):
        raise ValueError(f"{what} must be a date string")
    if len(v) != 10:
        raise ValueError(f"{what} is not a valid date")
    return date.fromisoformat(v)


def _money(v, what):
    if not isinstance(v, dict):
        raise ValueError(f"{what} must be an object")
    if v.get("currency") != "EUR":
        raise ValueError(f"{what} must be in EUR")
    d = _dec(v.get("amount"), what)
    if d != d.quantize(CENT):
        raise ValueError(f"{what} has more than two decimal places")
    return d.quantize(CENT)


def _m(d: Decimal) -> dict:
    return {"amount": str(d.quantize(CENT)), "currency": "EUR"}


def _parse(text: str) -> PaymentRunRequest:
    try:
        doc = json.loads(text, parse_float=Decimal)
    except json.JSONDecodeError as e:
        raise ValueError(str(e))
    if not isinstance(doc, dict):
        raise ValueError("document must be an object")
    sups_raw = doc.get("suppliers")
    items_raw = doc.get("open_items")
    if not isinstance(sups_raw, list) or not isinstance(items_raw, list):
        raise ValueError("suppliers and open_items must be lists")
    suppliers = []
    for s in sups_raw:
        if not isinstance(s, dict):
            raise ValueError("supplier must be an object")
        suppliers.append(Supplier(_str(s.get("supplier_id"), "supplier_id"),
                                  _str(s.get("name"), "name"),
                                  _str(s.get("iban"), "iban")))
    items = []
    for it in items_raw:
        if not isinstance(it, dict):
            raise ValueError("open item must be an object")
        du = it.get("discount_until")
        blocked = it.get("blocked")
        if not isinstance(blocked, bool):
            raise ValueError("blocked must be a boolean")
        items.append(OpenItem(
            _str(it.get("supplier_id"), "supplier_id"),
            _str(it.get("document_number"), "document_number"),
            _money(it.get("amount"), "amount"),
            _date(it.get("due_date"), "due_date"),
            None if du is None else _date(du, "discount_until"),
            _dec(it.get("discount_pct"), "discount_pct"),
            blocked))
    return PaymentRunRequest(_date(doc.get("run_date"), "run_date"),
                             _date(doc.get("next_run_date"), "next_run_date"),
                             suppliers, items)


def _sort_key(sid: str):
    if sid.isdigit():
        return (0, int(sid), sid)
    return (1, 0, sid)


def propose_payments(text: str) -> str:
    req = _parse(text)
    run, nxt = req.run_date, req.next_run_date

    sup = {}
    for s in req.suppliers:
        if s.supplier_id in sup:
            raise ValueError("duplicate supplier " + s.supplier_id)
        sup[s.supplier_id] = s

    by_sup: dict[str, list[PaidItem]] = {}
    for it in req.open_items:
        if it.supplier_id not in sup:
            raise ValueError("unknown supplier " + it.supplier_id)
        if it.blocked:
            continue
        discount = Decimal("0.00")
        if it.amount >= 0:
            has_disc = (it.discount_until is not None and it.discount_pct > 0)
            disc_open_now = has_disc and run <= it.discount_until
            can_wait = nxt <= it.due_date
            if has_disc and disc_open_now:
                can_wait = can_wait and nxt <= it.discount_until
            if can_wait:
                continue
            if disc_open_now:
                discount = (it.amount * it.discount_pct / Decimal(100)).quantize(
                    CENT, rounding=ROUND_HALF_UP)
        paid = it.amount - discount
        by_sup.setdefault(it.supplier_id, []).append(
            PaidItem(it.document_number, it.amount, discount, paid))

    payments = []
    for sid in sorted(by_sup, key=_sort_key):
        pitems = by_sup[sid]
        amount = sum((p.paid for p in pitems), Decimal("0.00"))
        if amount <= 0:
            continue
        disc = sum((p.discount for p in pitems), Decimal("0.00"))
        s = sup[sid]
        if len(s.iban) < 4:
            raise ValueError("invalid IBAN")
        payments.append(Payment(sid, s.name, "****" + s.iban[-4:], pitems, disc, amount))

    total = sum((p.amount for p in payments), Decimal("0.00"))
    disc_total = sum((p.discount for p in payments), Decimal("0.00"))

    out = {
        "payments": [
            {
                "supplier_id": p.supplier_id,
                "name": p.name,
                "account": p.account,
                "items": [
                    {
                        "document_number": i.document_number,
                        "amount": _m(i.amount),
                        "discount": _m(i.discount),
                        "paid": _m(i.paid),
                    }
                    for i in p.items
                ],
                "discount": _m(p.discount),
                "amount": _m(p.amount),
            }
            for p in payments
        ],
        "total": _m(total),
        "discount_taken": _m(disc_total),
    }
    return json.dumps(out)
