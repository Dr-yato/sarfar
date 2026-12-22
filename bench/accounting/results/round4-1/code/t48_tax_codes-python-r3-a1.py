import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, InvalidOperation, localcontext
from typing import Optional

# How the JSON documents write values:
#   an amount of money (`Decimal` below, always EUR) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3
#   true/false are true and false; a value that may be absent (`Optional`) is null


@dataclass
class TaxCode:
    code: str
    kind: str                     # "standard", "reduced", "exempt" or "reverse_charge"
    rate: Decimal                 # percent, such as 19
    valid_from: date              # first day of validity
    valid_to: Optional[date]      # last day of validity; None for the current version


@dataclass
class InvoiceLine:
    description: str
    tax_code: str
    quantity: int                 # negative for returned goods
    unit_price: Decimal           # EUR; net, or gross when price_includes_tax
    price_includes_tax: bool

    def __post_init__(self):
        if self.unit_price < 0:
            raise ValueError("unit price must not be negative")


@dataclass
class SupplierInvoice:            # the document that comes in
    invoice_number: str
    supplier: str
    invoice_date: date
    delivery_date: date
    tax_codes: list[TaxCode]
    items: list[InvoiceLine]


@dataclass
class TaxLine:
    tax_code: str
    kind: str
    rate: Decimal                 # the rate that applied
    base: Decimal                 # EUR
    tax: Decimal                  # EUR


@dataclass
class InvoiceTax:                 # the document to return
    invoice_number: str
    tax_lines: list[TaxLine]      # one for each tax code used, in the order the codes first appear on the lines
    net_total: Decimal            # EUR
    tax_charged: Decimal          # EUR; the tax the supplier charges us
    reverse_charge_tax: Decimal   # EUR; the tax we declare ourselves
    amount_payable: Decimal       # EUR; what we pay the supplier


KINDS = ("standard", "reduced", "exempt", "reverse_charge")
CENT = Decimal("0.01")


def _pairs(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key")
        d[k] = v
    return d


def _str(d, k):
    v = d.get(k)
    if not isinstance(v, str):
        raise ValueError(f"{k} must be a string")
    return v


def _dec(s):
    if not isinstance(s, str):
        raise ValueError("decimal must be a string")
    try:
        d = Decimal(s.strip())
    except InvalidOperation:
        raise ValueError("bad decimal")
    if not d.is_finite():
        raise ValueError("bad decimal")
    return d


def _date(s):
    if not isinstance(s, str) or len(s) != 10:
        raise ValueError("bad date")
    return date.fromisoformat(s)


def _obj(v):
    if not isinstance(v, dict):
        raise ValueError("object expected")
    return v


def _r(x):
    return x.quantize(CENT, rounding=ROUND_HALF_UP) + Decimal(0)


def _money(x):
    return {"amount": str(_r(x)), "currency": "EUR"}


def _parse(text) -> SupplierInvoice:
    if not isinstance(text, str):
        raise ValueError("text expected")
    doc = _obj(json.loads(text, parse_float=Decimal, object_pairs_hook=_pairs))
    codes = []
    tcs = doc.get("tax_codes")
    if not isinstance(tcs, list):
        raise ValueError("tax_codes must be a list")
    for t in tcs:
        t = _obj(t)
        kind = _str(t, "kind")
        if kind not in KINDS:
            raise ValueError("unknown kind")
        rate = _dec(t.get("rate"))
        if rate < 0:
            raise ValueError("negative rate")
        vf = _date(t.get("valid_from"))
        vt = t.get("valid_to")
        vt = None if vt is None else _date(vt)
        if vt is not None and vt < vf:
            raise ValueError("bad validity")
        codes.append(TaxCode(_str(t, "code"), kind, rate, vf, vt))
    items = []
    its = doc.get("items")
    if not isinstance(its, list):
        raise ValueError("items must be a list")
    for i in its:
        i = _obj(i)
        q = i.get("quantity")
        if isinstance(q, bool) or not isinstance(q, int):
            raise ValueError("quantity must be an int")
        up = _obj(i.get("unit_price"))
        if up.get("currency") != "EUR":
            raise ValueError("currency must be EUR")
        pit = i.get("price_includes_tax")
        if not isinstance(pit, bool):
            raise ValueError("price_includes_tax must be bool")
        desc = i.get("description")
        if not isinstance(desc, str):
            desc = "" if desc is None else str(desc)
        items.append(InvoiceLine(desc, _str(i, "tax_code"), q, _dec(up.get("amount")), pit))
    sup = doc.get("supplier")
    return SupplierInvoice(
        _str(doc, "invoice_number"),
        sup if isinstance(sup, str) else "",
        _date(doc.get("invoice_date")),
        _date(doc.get("delivery_date")),
        codes,
        items,
    )


def _compute(inv: SupplierInvoice) -> InvoiceTax:
    order = []
    net = {}
    gross = {}
    for ln in inv.items:
        if ln.tax_code not in net:
            order.append(ln.tax_code)
            net[ln.tax_code] = Decimal(0)
            gross[ln.tax_code] = Decimal(0)
        amt = ln.unit_price * ln.quantity
        if ln.price_includes_tax:
            gross[ln.tax_code] += amt
        else:
            net[ln.tax_code] += amt

    lines = []
    net_total = Decimal(0)
    charged = Decimal(0)
    rc = Decimal(0)
    for code in order:
        matches = [
            t for t in inv.tax_codes
            if t.code == code and t.valid_from <= inv.delivery_date
            and (t.valid_to is None or inv.delivery_date <= t.valid_to)
        ]
        if len(matches) != 1:
            raise ValueError(f"no unique tax code version for {code}")
        tc = matches[0]
        n, g, rate = net[code], gross[code], tc.rate
        if tc.kind in ("standard", "reduced"):
            tn = _r(n * rate / 100)
            tg = _r(g * rate / (100 + rate))
            base = _r(n + g - tg)
            tax = tn + tg
            charged += tax
        elif tc.kind == "exempt":
            base = _r(n + g)
            tax = Decimal(0)
        else:
            base = _r(n + g)
            tax = _r(base * rate / 100)
            rc += tax
        net_total += base
        lines.append(TaxLine(code, tc.kind, rate, base, tax))
    return InvoiceTax(inv.invoice_number, lines, net_total, charged, rc, net_total + charged)


def invoice_tax(text: str) -> str:
    """`text` is one JSON document with the fields of `SupplierInvoice`. Return one JSON document with the
    fields of `InvoiceTax`. Raise ValueError to reject the invoice."""
    try:
        with localcontext() as ctx:
            ctx.prec = 50
            res = _compute(_parse(text))
            out = {
                "invoice_number": res.invoice_number,
                "tax_lines": [
                    {
                        "tax_code": l.tax_code,
                        "kind": l.kind,
                        "rate": str(l.rate),
                        "base": _money(l.base),
                        "tax": _money(l.tax),
                    }
                    for l in res.tax_lines
                ],
                "net_total": _money(res.net_total),
                "tax_charged": _money(res.tax_charged),
                "reverse_charge_tax": _money(res.reverse_charge_tax),
                "amount_payable": _money(res.amount_payable),
            }
            return json.dumps(out, ensure_ascii=False)
    except ValueError:
        raise
    except (InvalidOperation, TypeError, KeyError, AttributeError, OverflowError) as e:
        raise ValueError(str(e))
