import json
from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")


def eur(d):
    return {"amount": str(d.quantize(CENT)), "currency": "EUR"}


def read_eur(v):
    if v["currency"] != "EUR":
        raise ValueError("not EUR")
    return Decimal(v["amount"])


def accrue_uninvoiced(text: str) -> str:
    doc = json.loads(text, parse_float=Decimal)
    end = date.fromisoformat(doc["period_end"])
    accrued, per_account = [], {}
    for l in doc["po_lines"]:
        if l["price_unit"] <= 0:
            raise ValueError("the price unit must be above zero")
        received = sum(r["quantity"] for r in l["receipts"] if date.fromisoformat(r["received"]) <= end)
        invs = [i for i in l["invoices"] if date.fromisoformat(i["posted"]) <= end]
        if any(i["final_invoice"] for i in invs):
            continue
        qty = received - sum(i["quantity"] for i in invs)
        if qty <= 0:
            continue
        value = (read_eur(l["price"]) * qty / l["price_unit"]).quantize(CENT, rounding=ROUND_HALF_UP)
        accrued.append({"po_number": l["po_number"], "line_no": l["line_no"], "quantity": qty, "amount": eur(value)})
        per_account[l["expense_account"]] = per_account.get(l["expense_account"], Decimal("0")) + value
    lines, rev = [], []
    if accrued:
        total = sum(per_account.values(), Decimal("0"))
        for acc in sorted(per_account):
            lines.append({"account": acc, "side": "D", "amount": eur(per_account[acc])})
            rev.append({"account": acc, "side": "C", "amount": eur(per_account[acc])})
        lines.append({"account": doc["accrual_account"], "side": "C", "amount": eur(total)})
        rev.append({"account": doc["accrual_account"], "side": "D", "amount": eur(total)})
    return json.dumps({"accrued": accrued,
                       "accrual": {"posting_date": end.isoformat(), "lines": lines},
                       "reversal": {"posting_date": (end + timedelta(days=1)).isoformat(), "lines": rev}})
