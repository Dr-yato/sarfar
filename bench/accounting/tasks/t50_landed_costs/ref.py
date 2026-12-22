import json
from datetime import date
from decimal import Decimal, ROUND_DOWN, ROUND_HALF_UP

CENT = Decimal("0.01")
BASIS = {"freight": "weight", "storage": "weight", "insurance": "value", "customs_duty": "value", "handling": "quantity"}


def eur(d):
    return {"amount": str(d.quantize(CENT)), "currency": "EUR"}


def spread(total, weights):
    """Largest remainder: exact shares cut down to the cent, missing cents to the biggest cuts, ties to the earlier line."""
    whole = sum(weights)
    exact = [total * w / whole for w in weights]
    shares = [e.quantize(CENT, rounding=ROUND_DOWN) for e in exact]
    missing = int((total - sum(shares)) / CENT)
    order = sorted(range(len(weights)), key=lambda i: (-(exact[i] - shares[i]), i))
    for i in order[:missing]:
        shares[i] += CENT
    return shares


def landed_costs(text: str) -> str:
    doc = json.loads(text, parse_float=Decimal)
    items = doc["items"]
    totals = {k: Decimal("0.00") for k in BASIS}
    for c in doc["charges"]:
        if c["kind"] not in BASIS or c["kind"] == "storage":
            raise ValueError("unknown kind of charge " + c["kind"])
        totals[c["kind"]] += Decimal(c["amount"]["amount"])
    days = (date.fromisoformat(doc["pickup_date"]) - date.fromisoformat(doc["arrival_date"])).days + 1
    chargeable = max(0, days - doc["free_days"])
    totals["storage"] = chargeable * Decimal(doc["storage_fee_per_day"]["amount"])
    values = [l["quantity"] * Decimal(l["unit_price"]["amount"]) for l in items]
    basis = {"weight": [Decimal(l["weight_kg"]) for l in items], "value": values,
             "quantity": [Decimal(l["quantity"]) for l in items]}
    charges = [Decimal("0.00")] * len(items)
    for kind, total in totals.items():
        if total == 0:
            continue
        for i, s in enumerate(spread(total, basis[BASIS[kind]])):
            charges[i] += s
    lines = []
    for l, v, ch in zip(items, values, charges):
        landed = v + ch
        lines.append({"item": l["item"], "quantity": l["quantity"], "goods_value": eur(v), "charges": eur(ch),
                      "landed_cost": eur(landed),
                      "unit_cost": str((landed / l["quantity"]).quantize(Decimal("0.0001"), rounding=ROUND_HALF_UP))})
    tc = sum(totals.values())
    return json.dumps({"receipt_number": doc["receipt_number"], "storage": eur(totals["storage"]), "lines": lines,
                       "total_charges": eur(tc), "total_landed_cost": eur(sum(values) + tc)})
