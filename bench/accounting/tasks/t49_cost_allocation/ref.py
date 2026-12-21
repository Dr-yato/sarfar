import json
from datetime import date
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")
KEYS = ("headcount", "square_metres", "pcs")


def eur(d):
    return {"amount": str(d.quantize(CENT)), "currency": "EUR"}


def allocate_costs(text: str) -> str:
    doc = json.loads(text, parse_float=Decimal)
    start, end = date.fromisoformat(doc["period_from"]), date.fromisoformat(doc["period_to"])
    centres = [c["code"] for c in doc["cost_centres"]]
    key_of = {c["code"]: c for c in doc["cost_centres"]}
    own = {c: Decimal("0.00") for c in centres}
    for p in doc["postings"]:
        if p["cost_centre"] not in own:
            raise ValueError("unknown cost centre " + p["cost_centre"])
        if start <= date.fromisoformat(p["posting_date"]) <= end:
            own[p["cost_centre"]] += Decimal(p["amount"]["amount"])
    for s in doc["senders"]:
        if s["cost_centre"] not in own:
            raise ValueError("unknown cost centre " + s["cost_centre"])
    received = {c: Decimal("0.00") for c in centres}
    passed = {c: Decimal("0.00") for c in centres}
    done = set()
    lines = []
    for s in doc["senders"]:
        sender, key = s["cost_centre"], s["key"]
        done.add(sender)
        pool = own[sender] + received[sender]
        receivers = [(c, Decimal(key_of[c][key])) for c in centres if c not in done and Decimal(key_of[c][key]) > 0]
        if not receivers:
            raise ValueError("nobody to pass the costs of " + sender + " on to")
        whole = sum(w for _, w in receivers)
        shares = [(pool * w / whole).quantize(CENT, rounding=ROUND_HALF_UP) for _, w in receivers]
        biggest = max(range(len(receivers)), key=lambda i: (receivers[i][1], -i))
        shares[biggest] += pool - sum(shares)
        for (c, _), a in zip(receivers, shares):
            lines.append({"sender": sender, "receiver": c, "amount": eur(a)})
            received[c] += a
        passed[sender] = pool
    out = [{"cost_centre": c, "own_costs": eur(own[c]), "received": eur(received[c]), "passed_on": eur(passed[c]),
            "final_cost": eur(own[c] + received[c] - passed[c])} for c in centres]
    return json.dumps({"run_id": doc["run_id"], "allocations": lines, "cost_centres": out})
