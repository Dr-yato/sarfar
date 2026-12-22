import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP
from typing import Optional

CENT = Decimal("0.01")
ZERO = Decimal("0.00")


def eur(d):
    return {"amount": str((d if d != 0 else ZERO).quantize(CENT)), "currency": "EUR"}


def read_eur(v):
    if v["currency"] != "EUR":
        raise ValueError("not EUR")
    return Decimal(v["amount"])


def r2(d):
    return d.quantize(CENT, rounding=ROUND_HALF_UP)


def value_stock(text: str) -> str:
    doc = json.loads(text, parse_float=Decimal)
    qty = doc["opening_quantity"]
    val = read_eur(doc["opening_value"])
    moves = sorted(enumerate(doc["movements"]), key=lambda im: (date.fromisoformat(im[1]["posted"]), im[0]))
    received = {}
    lines, issued, prd_total = [], ZERO, ZERO
    for _, m in moves:
        if m["quantity"] <= 0:
            raise ValueError("quantity must be above zero")
        change, prd = ZERO, ZERO
        if m["kind"] == "receipt":
            change = read_eur(m["amount"])
            received[m["doc"]] = (m["quantity"], change)
            qty += m["quantity"]
        elif m["kind"] == "issue":
            if m["quantity"] > qty:
                raise ValueError("issue of more units than in stock")
            out = r2(val * m["quantity"] / qty)
            change = ZERO - out
            issued += out
            qty -= m["quantity"]
        elif m["kind"] == "invoice":
            rq, rv = received[m["receipt"]]
            diff = read_eur(m["amount"]) - rv
            if qty >= rq:
                change = diff
            elif qty == 0:
                change = ZERO
            else:
                change = r2(diff * qty / rq)
            prd = diff - change
            prd_total += prd
        else:
            raise ValueError("unknown kind")
        val += change
        lines.append({"doc": m["doc"], "stock_change": eur(change), "price_difference": eur(prd), "quantity": qty,
                      "value": eur(val), "average_price": eur(r2(val / qty)) if qty else None})
    return json.dumps({"material": doc["material"], "lines": lines, "issued": eur(issued),
                       "price_differences": eur(prd_total), "closing_quantity": qty, "closing_value": eur(val)})
