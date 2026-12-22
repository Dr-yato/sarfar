import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal

CENT = Decimal("0.01")
ZERO = Decimal("0.00")


def eur(d):
    return {"amount": str(d.quantize(CENT)), "currency": "EUR"}


def read_eur(v):
    if v["currency"] != "EUR":
        raise ValueError("not EUR")
    return Decimal(v["amount"])


def net_intercompany(text: str) -> str:
    doc = json.loads(text, parse_float=Decimal)
    day = date.fromisoformat(doc["settlement_date"])
    centre = doc["netting_centre"]
    members = {p["company"] for p in doc["participants"]}
    recv = {c: ZERO for c in members}
    pay = {c: ZERO for c in members}
    count = 0
    for it in doc["items"]:
        if it["disputed"] or date.fromisoformat(it["due_date"]) > day:
            continue
        if it["creditor"] not in members or it["debtor"] not in members:
            continue
        open_amount = read_eur(it["amount"]) - read_eur(it["paid"])
        if open_amount == 0:
            continue
        recv[it["creditor"]] += open_amount
        pay[it["debtor"]] += open_amount
        count += 1
    positions, settlements, paid_in, paid_out = [], [], ZERO, ZERO
    for c in sorted(members):
        net = recv[c] - pay[c]
        positions.append({"company": c, "receivables": eur(recv[c]), "payables": eur(pay[c]), "net": eur(net)})
        if c == centre or net == 0:
            continue
        if net < 0:
            settlements.append({"payer": c, "payee": centre, "amount": eur(-net)})
            paid_in += -net
        else:
            settlements.append({"payer": centre, "payee": c, "amount": eur(net)})
            paid_out += net
    return json.dumps({"positions": positions, "settlements": settlements, "netted_items": count,
                       "paid_in": eur(paid_in), "paid_out": eur(paid_out)})
