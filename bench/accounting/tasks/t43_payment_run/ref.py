import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")
ZERO = Decimal("0.00")


def eur(d):
    return {"amount": str(d.quantize(CENT)), "currency": "EUR"}


def read_eur(v):
    if v["currency"] != "EUR":
        raise ValueError("not EUR")
    return Decimal(v["amount"])


def propose_payments(text: str) -> str:
    doc = json.loads(text, parse_float=Decimal)
    run, nxt = date.fromisoformat(doc["run_date"]), date.fromisoformat(doc["next_run_date"])
    picked = {}   # supplier id -> list of (document number, amount, discount)
    for it in doc["open_items"]:
        if Decimal(it["discount_pct"]) < 0:
            raise ValueError("the discount percentage must not be negative")
        if it["blocked"]:
            continue
        amount = read_eur(it["amount"])
        if amount < 0:
            picked.setdefault(it["supplier_id"], []).append((it["document_number"], amount, ZERO))
            continue
        until = date.fromisoformat(it["discount_until"]) if it["discount_until"] else None
        discount_open = until is not None and until >= run
        if discount_open:
            pay_now = until < nxt
        else:
            pay_now = date.fromisoformat(it["due_date"]) < nxt
        if not pay_now:
            continue
        disc = ZERO
        if discount_open:
            disc = (amount * Decimal(it["discount_pct"]) / 100).quantize(CENT, rounding=ROUND_HALF_UP)
        picked.setdefault(it["supplier_id"], []).append((it["document_number"], amount, disc))
    sup = {s["supplier_id"]: s for s in doc["suppliers"]}
    payments, total, taken = [], ZERO, ZERO
    for sid in sorted(picked):
        items = picked[sid]
        amount = sum((a - d for _, a, d in items), ZERO)
        if amount <= 0:
            continue
        disc = sum((d for _, _, d in items), ZERO)
        s = sup[sid]
        payments.append({"supplier_id": sid, "name": s["name"], "account": "****" + s["iban"][-4:],
                         "items": [{"document_number": n, "amount": eur(a), "discount": eur(d), "paid": eur(a - d)}
                                   for n, a, d in items],
                         "discount": eur(disc), "amount": eur(amount)})
        total += amount
        taken += disc
    return json.dumps({"payments": payments, "total": eur(total), "discount_taken": eur(taken)})
