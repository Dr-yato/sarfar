import json
from datetime import date
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")
TAXED = ("standard", "reduced")


def eur(d):
    return {"amount": str(d.quantize(CENT)), "currency": "EUR"}


def cents(d):
    return d.quantize(CENT, rounding=ROUND_HALF_UP)


def rate_in_force(table, code, day):
    for t in table:
        if t["code"] != code:
            continue
        if date.fromisoformat(t["valid_from"]) <= day and (t["valid_to"] is None or day <= date.fromisoformat(t["valid_to"])):
            return t
    raise ValueError(f"no rate in force for tax code {code}")


def invoice_tax(text: str) -> str:
    doc = json.loads(text, parse_float=Decimal)
    day = date.fromisoformat(doc["delivery_date"])
    groups = {}                     # code -> [tax code row, net-priced total, gross-priced total]; insertion order = first use
    for l in doc["items"]:
        t = rate_in_force(doc["tax_codes"], l["tax_code"], day)
        g = groups.setdefault(l["tax_code"], [t, Decimal("0.00"), Decimal("0.00")])
        amount = l["quantity"] * Decimal(l["unit_price"]["amount"])
        if l["price_includes_tax"]:
            g[2] += amount
        else:
            g[1] += amount
    tax_lines = []
    net_total = charged = rc = Decimal("0.00")
    for code, (t, net_part, gross_part) in groups.items():
        rate = Decimal(t["rate"])
        kind = t["kind"]
        if kind == "exempt":
            base, tax = net_part + gross_part, Decimal("0.00")
        else:
            if kind == "reverse_charge":   # a gross price on a reverse-charge line holds no tax: it is the net
                inside = Decimal("0.00")
            else:
                inside = cents(gross_part * rate / (100 + rate))
            base = net_part + gross_part - inside
            tax = cents(net_part * rate / 100) + inside if kind in TAXED else cents(base * rate / 100)
        tax_lines.append({"tax_code": code, "kind": kind, "rate": str(rate), "base": eur(base), "tax": eur(tax)})
        net_total += base
        if kind in TAXED:
            charged += tax
        elif kind == "reverse_charge":
            rc += tax
    return json.dumps({"invoice_number": doc["invoice_number"], "tax_lines": tax_lines, "net_total": eur(net_total),
                       "tax_charged": eur(charged), "reverse_charge_tax": eur(rc), "amount_payable": eur(net_total + charged)})
