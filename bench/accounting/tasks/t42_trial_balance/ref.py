import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal

PLACES = {"EUR": 2, "USD": 2, "GBP": 2, "CHF": 2, "JPY": 0, "KWD": 3}


def money(d, cur):
    return {"amount": str(d.quantize(Decimal(1).scaleb(-PLACES[cur]))), "currency": cur}


def trial_balance(text: str) -> str:
    doc = json.loads(text, parse_float=Decimal)
    start, end = date.fromisoformat(doc["period_start"]), date.fromisoformat(doc["period_end"])
    rows = {}   # (account, currency) -> [opening, debit, credit]
    for o in doc["opening_balances"]:
        rows[(o["account"], o["balance"]["currency"])] = [Decimal(o["balance"]["amount"]), Decimal(0), Decimal(0)]
    posted = 0
    turnover = {}
    for e in doc["entries"]:
        if e["status"] != "posted":
            continue
        if not start <= date.fromisoformat(e["posting_date"]) <= end:
            continue
        currencies = {l["amount"]["currency"] for l in e["lines"]}
        if len(currencies) != 1:
            raise ValueError(f"entry {e['entry_number']} mixes currencies")
        dr = sum((Decimal(l["amount"]["amount"]) for l in e["lines"] if l["side"] == "D"), Decimal(0))
        cr = sum((Decimal(l["amount"]["amount"]) for l in e["lines"] if l["side"] == "C"), Decimal(0))
        if dr != cr:
            raise ValueError(f"entry {e['entry_number']} does not balance")
        posted += 1
        for l in e["lines"]:
            key = (l["account"], l["amount"]["currency"])
            r = rows.setdefault(key, [Decimal(0), Decimal(0), Decimal(0)])
            r[1 if l["side"] == "D" else 2] += Decimal(l["amount"]["amount"])
            r.append("moved")
    out, totals = [], {}
    for (acc, cur) in sorted(rows):
        r = rows[(acc, cur)]
        opening, dr, cr = r[0], r[1], r[2]
        moved = len(r) > 3
        if opening == 0 and not moved:
            continue
        out.append({"account": acc, "currency": cur, "opening": money(opening, cur), "debit": money(dr, cur),
                    "credit": money(cr, cur), "closing": money(opening + dr - cr, cur)})
        t = totals.setdefault(cur, [Decimal(0), Decimal(0)])
        t[0] += dr
        t[1] += cr
    return json.dumps({"rows": out,
                       "totals": [{"currency": c, "debit": money(totals[c][0], c), "credit": money(totals[c][1], c)}
                                  for c in sorted(totals)],
                       "posted_entries": posted})
