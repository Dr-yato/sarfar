import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, InvalidOperation, ROUND_HALF_UP
from typing import Optional

CENT = Decimal("0.01")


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


def _no_dupes(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key: " + str(k))
        d[k] = v
    return d


def _str(v, what):
    if not isinstance(v, str):
        raise ValueError(what + " must be a string")
    return v


def _date(v, what):
    if not isinstance(v, str) or len(v) != 10:
        raise ValueError(what + " must be a date")
    try:
        return date.fromisoformat(v)
    except ValueError:
        raise ValueError(what + " is not a valid date")


def _dec(v, what):
    if not isinstance(v, str):
        raise ValueError(what + " must be a decimal string")
    try:
        d = Decimal(v.strip())
    except InvalidOperation:
        raise ValueError(what + " is not a number")
    if not d.is_finite():
        raise ValueError(what + " is not finite")
    return d


def _money(v, what):
    if not isinstance(v, dict):
        raise ValueError(what + " must be an amount object")
    if v.get("currency") != "EUR":
        raise ValueError(what + " must be in EUR")
    d = _dec(v.get("amount"), what)
    if d != d.quantize(CENT):
        raise ValueError(what + " has more than two decimals")
    return d


def _money_out(d: Decimal) -> dict:
    return {"amount": str(d.quantize(CENT)), "currency": "EUR"}


def _sort_key(sid: str):
    if sid.isascii() and sid.isdigit():
        return (0, int(sid), sid)
    return (1, 0, sid)


def _parse(text: str) -> PaymentRunRequest:
    doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dupes)
    if not isinstance(doc, dict):
        raise ValueError("document must be an object")
    run = _date(doc.get("run_date"), "run_date")
    nxt = _date(doc.get("next_run_date"), "next_run_date")
    sups_raw = doc.get("suppliers")
    items_raw = doc.get("open_items")
    if not isinstance(sups_raw, list) or not isinstance(items_raw, list):
        raise ValueError("suppliers and open_items must be lists")
    sups = []
    for s in sups_raw:
        if not isinstance(s, dict):
            raise ValueError("supplier must be an object")
        sups.append(Supplier(_str(s.get("supplier_id"), "supplier_id"),
                             _str(s.get("name"), "name"),
                             _str(s.get("iban"), "iban")))
    items = []
    for it in items_raw:
        if not isinstance(it, dict):
            raise ValueError("item must be an object")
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
    return PaymentRunRequest(run, nxt, sups, items)


def propose_payments(text: str) -> str:
    """`text` is one JSON document with the fields of `PaymentRunRequest`. Return one JSON document with the
    fields of `PaymentProposal`. `iban` is a secret: never write it out in full."""
    req = _parse(text)
    suppliers: dict[str, Supplier] = {}
    for s in req.suppliers:
        if s.supplier_id in suppliers:
            raise ValueError("duplicate supplier")
        suppliers[s.supplier_id] = s

    per: dict[str, list[PaidItem]] = {}
    for it in req.open_items:
        if it.supplier_id not in suppliers:
            raise ValueError("unknown supplier " + it.supplier_id)
        if it.blocked:
            continue
        discount = Decimal("0")
        if it.amount < 0:
            pass  # credit note: always in the run, full amount
        else:
            has_disc = it.discount_until is not None and it.discount_pct > 0
            can_wait = req.next_run_date <= it.due_date
            if has_disc and req.next_run_date > it.discount_until:
                can_wait = False
            if can_wait:
                continue
            if has_disc and req.run_date <= it.discount_until:
                discount = (it.amount * it.discount_pct / Decimal(100)).quantize(
                    CENT, rounding=ROUND_HALF_UP)
        paid = it.amount - discount
        per.setdefault(it.supplier_id, []).append(
            PaidItem(it.document_number, it.amount, discount, paid))

    payments = []
    for sid in sorted(per, key=_sort_key):
        items = per[sid]
        amount = sum((i.paid for i in items), Decimal("0"))
        if amount <= 0:
            continue
        disc = sum((i.discount for i in items), Decimal("0"))
        sup = suppliers[sid]
        payments.append(Payment(sid, sup.name, "****" + sup.iban[-4:], items, disc, amount))

    total = sum((p.amount for p in payments), Decimal("0"))
    dtotal = sum((p.discount for p in payments), Decimal("0"))
    out = {
        "payments": [
            {
                "supplier_id": p.supplier_id,
                "name": p.name,
                "account": p.account,
                "items": [
                    {
                        "document_number": i.document_number,
                        "amount": _money_out(i.amount),
                        "discount": _money_out(i.discount),
                        "paid": _money_out(i.paid),
                    }
                    for i in p.items
                ],
                "discount": _money_out(p.discount),
                "amount": _money_out(p.amount),
            }
            for p in payments
        ],
        "total": _money_out(total),
        "discount_taken": _money_out(dtotal),
    }
    return json.dumps(out)
