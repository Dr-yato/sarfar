import json
from datetime import date
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")


def eur(d):
    return {"amount": str(d.quantize(CENT)), "currency": "EUR"}


def read_eur(v):
    if v["currency"] != "EUR":
        raise ValueError("not EUR")
    return Decimal(v["amount"])


def r2(d):
    return d.quantize(CENT, rounding=ROUND_HALF_UP)


def check_po_budget(text: str) -> str:
    doc = json.loads(text, parse_float=Decimal)
    pct = Decimal(doc["tolerance_pct"])
    budgets = {}
    for b in doc["budgets"]:
        budgets[(b["cost_center"], b["account_group"], b["year"])] = (
            read_eur(b["budget"]), read_eur(b["spent"]) + read_eur(b["committed"]))
    used = {}            # this order's lines so far, per budget
    out, total, statuses = [], Decimal("0.00"), []
    for l in doc["lines"]:
        if l["quantity"] <= 0 or not (0 <= Decimal(l["discount_pct"]) <= 100):
            raise ValueError("declared rule broken")
        amt = r2(l["quantity"] * read_eur(l["unit_price"]) * (100 - Decimal(l["discount_pct"])) / 100)
        total += amt
        key = (l["cost_center"], l["account_group"], date.fromisoformat(l["delivery_date"]).year)
        if key not in budgets:
            out.append({"line": l["line"], "amount": eur(amt), "available": None, "status": "no budget"})
            statuses.append("no budget")
            continue
        budget, taken = budgets[key]
        before = used.get(key, Decimal("0.00"))
        available = budget - taken - before
        used[key] = before + amt
        tol = r2(budget * pct / 100)
        if amt <= available:
            st = "ok"
        elif amt <= available + tol:
            st = "tolerance"
        else:
            st = "over"
        statuses.append(st)
        out.append({"line": l["line"], "amount": eur(amt), "available": eur(available), "status": st})
    if any(s in ("over", "no budget") for s in statuses):
        order = "blocked"
    elif "tolerance" in statuses:
        order = "approval"
    else:
        order = "released"
    return json.dumps({"po_number": doc["po_number"], "lines": out, "total": eur(total), "status": order})
