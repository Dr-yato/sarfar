import json
from datetime import date
from decimal import Decimal

CENT = Decimal("0.01")


def eur(d):
    return {"amount": str(d.quantize(CENT)), "currency": "EUR"}


def read_eur(v):
    if v["currency"] != "EUR":
        raise ValueError("not EUR")
    return Decimal(v["amount"])


def dunning_run(text: str) -> str:
    doc = json.loads(text, parse_float=Decimal)
    run = date.fromisoformat(doc["run_date"])
    minimum = read_eur(doc["min_amount"])
    levels = doc["levels"]
    dunned = []
    for pos, it in enumerate(doc["items"]):
        amount, paid = read_eur(it["amount"]), read_eur(it["paid"])
        if not (paid >= 0 and paid < amount):
            raise ValueError("declared rule broken")
        if it["blocked"]:
            continue
        open_amount = amount - paid
        if open_amount < minimum:
            continue
        if it["last_dunned"] is not None and (run - date.fromisoformat(it["last_dunned"])).days < doc["interval_days"]:
            continue
        due = date.fromisoformat(it["due_date"])
        days = (run - due).days
        by_days = 0
        for lv in levels:
            if days >= lv["days"]:
                by_days = lv["level"]
        level = min(by_days, it["last_level"] + 1)
        if level < 1:
            continue
        dunned.append((due, pos, {"document": it["document"], "due_date": it["due_date"], "days_overdue": days,
                                  "open": eur(open_amount), "level": level}, open_amount))
    dunned.sort(key=lambda d: (d[0], d[1]))
    top = max((d[2]["level"] for d in dunned), default=0)
    charge = Decimal("0.00")
    for lv in levels:
        if lv["level"] == top:
            charge = read_eur(lv["charge"])
    open_total = sum((d[3] for d in dunned), Decimal("0.00"))
    tid = doc["tax_id"]
    return json.dumps({"customer": doc["customer"], "tax_id": "****" + tid[-4:], "level": top,
                       "items": [d[2] for d in dunned], "open_total": eur(open_total), "charge": eur(charge),
                       "total": eur(open_total + charge)})
