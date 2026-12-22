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


def _no_dupes(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key: " + str(k))
        d[k] = v
    return d


def _obj(v, what):
    if not isinstance(v, dict):
        raise ValueError(what + " must be an object")
    return v


def _str(d, key):
    v = d.get(key)
    if not isinstance(v, str):
        raise ValueError(key + " must be a string")
    return v


def _dec(s, what):
    if not isinstance(s, str):
        raise ValueError(what + " must be a string")
    try:
        d = Decimal(s.strip())
    except (InvalidOperation, ValueError):
        raise ValueError(what + " is not a number")
    if not d.is_finite():
        raise ValueError(what + " is not a finite number")
    return d


def _date(s, what):
    if not isinstance(s, str) or len(s) != 10:
        raise ValueError(what + " must be a date YYYY-MM-DD")
    try:
        return date.fromisoformat(s)
    except ValueError:
        raise ValueError(what + " is not a valid date")


def _money(v, what):
    o = _obj(v, what)
    if o.get("currency") != "EUR":
        raise ValueError(what + " must be in EUR")
    d = _dec(o.get("amount"), what)
    if d != d.quantize(CENT):
        raise ValueError(what + " has more than two decimals")
    return d


def _out(d: Decimal) -> dict:
    return {"amount": str(d.quantize(CENT)), "currency": "EUR"}


def _parse(text: str) -> PaymentRunRequest:
    try:
        doc = json.loads(text, object_pairs_hook=_no_dupes)
    except ValueError as e:
        raise ValueError("invalid JSON: " + str(e))
    doc = _obj(doc, "document")
    run = _date(doc.get("run_date"), "run_date")
    nxt = _date(doc.get("next_run_date"), "next_run_date")
    sups_raw = doc.get("suppliers")
    items_raw = doc.get("open_items")
    if not isinstance(sups_raw, list) or not isinstance(items_raw, list):
        raise ValueError("suppliers and open_items must be lists")
    suppliers = []
    for s in sups_raw:
        s = _obj(s, "supplier")
        suppliers.append(Supplier(_str(s, "supplier_id"), _str(s, "name"), _str(s, "iban")))
    items = []
    for it in items_raw:
        it = _obj(it, "open item")
        du = it.get("discount_until")
        du = None if du is None else _date(du, "discount_until")
        blocked = it.get("blocked")
        if not isinstance(blocked, bool):
            raise ValueError("blocked must be a boolean")
        items.append(OpenItem(
            supplier_id=_str(it, "supplier_id"),
            document_number=_str(it, "document_number"),
            amount=_money(it.get("amount"), "amount"),
            due_date=_date(it.get("due_date"), "due_date"),
            discount_until=du,
            discount_pct=_dec(it.get("discount_pct"), "discount_pct"),
            blocked=blocked,
        ))
    return PaymentRunRequest(run, nxt, suppliers, items)


def _sup_key(sid: str):
    return (0, int(sid), sid) if sid.isdigit() else (1, 0, sid)


def propose_payments(text: str) -> str:
    req = _parse(text)
    by_id = {}
    for s in req.suppliers:
        if s.supplier_id in by_id:
            raise ValueError("duplicate supplier " + s.supplier_id)
        by_id[s.supplier_id] = s
    for it in req.open_items:
        if it.supplier_id not in by_id:
            raise ValueError("unknown supplier " + it.supplier_id)

    run, nxt = req.run_date, req.next_run_date
    payments = []
    for sid in sorted(by_id, key=_sup_key):
        sup = by_id[sid]
        paid_items = []
        total = Decimal("0")
        disc_total = Decimal("0")
        for it in req.open_items:
            if it.supplier_id != sid or it.blocked:
                continue
            if it.amount < 0:
                paid_items.append(PaidItem(it.document_number, it.amount, Decimal("0.00"), it.amount))
                total += it.amount
                continue
            discount_open = (it.discount_until is not None and it.discount_pct > 0
                             and it.discount_until >= run)
            can_wait = nxt <= it.due_date
            if discount_open:
                can_wait = can_wait and nxt <= it.discount_until
            if can_wait:
                continue
            disc = Decimal("0.00")
            if discount_open:
                disc = (it.amount * it.discount_pct / Decimal(100)).quantize(CENT, rounding=ROUND_HALF_UP)
            paid = it.amount - disc
            paid_items.append(PaidItem(it.document_number, it.amount, disc, paid))
            total += paid
            disc_total += disc
        if not paid_items or total <= 0:
            continue
        payments.append(Payment(sid, sup.name, "****" + sup.iban[-4:], paid_items, disc_total, total))

    grand = sum((p.amount for p in payments), Decimal("0"))
    grand_disc = sum((p.discount for p in payments), Decimal("0"))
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
        "total": _out(grand),
        "discount_taken": _out(grand_disc),
    }
    return json.dumps(result)
