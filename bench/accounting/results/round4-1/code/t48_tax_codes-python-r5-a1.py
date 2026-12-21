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


_KINDS = ("standard", "reduced", "exempt", "reverse_charge")
_CENT = Decimal("0.01")


def _no_dupes(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key: " + str(k))
        d[k] = v
    return d


def _str(d, key):
    if not isinstance(d, dict) or key not in d:
        raise ValueError("missing field " + key)
    v = d[key]
    if not isinstance(v, str):
        raise ValueError("field " + key + " must be a string")
    return v


def _dec(s, what):
    if not isinstance(s, str):
        raise ValueError(what + " must be a string")
    try:
        v = Decimal(s.strip())
    except (InvalidOperation, ValueError):
        raise ValueError(what + " is not a number")
    if not v.is_finite():
        raise ValueError(what + " is not finite")
    return v


def _date(s, what):
    if not isinstance(s, str) or len(s) != 10:
        raise ValueError(what + " must be YYYY-MM-DD")
    try:
        return date.fromisoformat(s)
    except ValueError:
        raise ValueError(what + " is not a valid date")


def _money(v, what):
    if not isinstance(v, dict):
        raise ValueError(what + " must be an amount object")
    if v.get("currency") != "EUR":
        raise ValueError(what + " must be in EUR")
    return _dec(v.get("amount"), what)


def _parse(text: str) -> SupplierInvoice:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dupes)
    except (json.JSONDecodeError, RecursionError) as e:
        raise ValueError("invalid JSON: " + str(e))
    if not isinstance(doc, dict):
        raise ValueError("document must be an object")

    number = _str(doc, "invoice_number")
    supplier = _str(doc, "supplier")
    inv_date = _date(doc.get("invoice_date"), "invoice_date")
    del_date = _date(doc.get("delivery_date"), "delivery_date")

    raw_codes = doc.get("tax_codes")
    if not isinstance(raw_codes, list):
        raise ValueError("tax_codes must be a list")
    codes = []
    for rc in raw_codes:
        if not isinstance(rc, dict):
            raise ValueError("tax code must be an object")
        kind = _str(rc, "kind")
        if kind not in _KINDS:
            raise ValueError("unknown kind")
        rate = _dec(rc.get("rate"), "rate")
        if rate < 0:
            raise ValueError("rate must not be negative")
        vf = _date(rc.get("valid_from"), "valid_from")
        vt_raw = rc.get("valid_to")
        vt = None if vt_raw is None else _date(vt_raw, "valid_to")
        if vt is not None and vt < vf:
            raise ValueError("valid_to before valid_from")
        codes.append(TaxCode(_str(rc, "code"), kind, rate, vf, vt))

    raw_items = doc.get("items")
    if not isinstance(raw_items, list):
        raise ValueError("items must be a list")
    items = []
    for ri in raw_items:
        if not isinstance(ri, dict):
            raise ValueError("item must be an object")
        q = ri.get("quantity")
        if not isinstance(q, int) or isinstance(q, bool):
            raise ValueError("quantity must be an integer")
        pit = ri.get("price_includes_tax")
        if not isinstance(pit, bool):
            raise ValueError("price_includes_tax must be a boolean")
        price = _money(ri.get("unit_price"), "unit_price")
        items.append(InvoiceLine(_str(ri, "description"), _str(ri, "tax_code"), q, price, pit))

    return SupplierInvoice(number, supplier, inv_date, del_date, codes, items)


def _fmt(d: Decimal) -> dict:
    return {"amount": str(d.quantize(_CENT, rounding=ROUND_HALF_UP)), "currency": "EUR"}


def _compute(inv: SupplierInvoice) -> InvoiceTax:
    def find(code: str) -> TaxCode:
        found = [
            t for t in inv.tax_codes
            if t.code == code and t.valid_from <= inv.delivery_date
            and (t.valid_to is None or inv.delivery_date <= t.valid_to)
        ]
        if not found:
            raise ValueError("no tax code version in force for " + code)
        if len(found) > 1:
            raise ValueError("ambiguous tax code versions for " + code)
        return found[0]

    order: list[str] = []
    net_sum: dict[str, Decimal] = {}
    gross_sum: dict[str, Decimal] = {}
    applied: dict[str, TaxCode] = {}

    with localcontext() as ctx:
        ctx.prec = 60
        for line in inv.items:
            tc = applied.get(line.tax_code)
            if tc is None:
                tc = find(line.tax_code)
                applied[line.tax_code] = tc
                order.append(line.tax_code)
                net_sum[line.tax_code] = Decimal(0)
                gross_sum[line.tax_code] = Decimal(0)
            amount = line.unit_price * line.quantity
            if line.price_includes_tax and tc.kind in ("standard", "reduced"):
                gross_sum[line.tax_code] += amount
            else:
                net_sum[line.tax_code] += amount

        tax_lines = []
        net_total = Decimal(0)
        charged = Decimal(0)
        reverse = Decimal(0)
        for code in order:
            tc = applied[code]
            n = net_sum[code]
            g = gross_sum[code]
            if tc.kind == "exempt":
                tax = Decimal(0)
                gtax = Decimal(0)
            elif tc.kind == "reverse_charge":
                tax = (n * tc.rate / 100).quantize(_CENT, rounding=ROUND_HALF_UP)
                gtax = Decimal(0)
            else:
                t_net = (n * tc.rate / 100).quantize(_CENT, rounding=ROUND_HALF_UP)
                gtax = (g * tc.rate / (100 + tc.rate)).quantize(_CENT, rounding=ROUND_HALF_UP)
                tax = t_net + gtax
            base = (n + g - gtax).quantize(_CENT, rounding=ROUND_HALF_UP)
            tax = tax.quantize(_CENT, rounding=ROUND_HALF_UP)
            tax_lines.append(TaxLine(code, tc.kind, tc.rate, base, tax))
            net_total += base
            if tc.kind == "reverse_charge":
                reverse += tax
            elif tc.kind != "exempt":
                charged += tax

        return InvoiceTax(inv.invoice_number, tax_lines, net_total, charged, reverse, net_total + charged)


def invoice_tax(text: str) -> str:
    """`text` is one JSON document with the fields of `SupplierInvoice`. Return one JSON document with the
    fields of `InvoiceTax`. Raise ValueError to reject the invoice."""
    inv = _parse(text)
    res = _compute(inv)
    out = {
        "invoice_number": res.invoice_number,
        "tax_lines": [
            {
                "tax_code": t.tax_code,
                "kind": t.kind,
                "rate": str(t.rate),
                "base": _fmt(t.base),
                "tax": _fmt(t.tax),
            }
            for t in res.tax_lines
        ],
        "net_total": _fmt(res.net_total),
        "tax_charged": _fmt(res.tax_charged),
        "reverse_charge_tax": _fmt(res.reverse_charge_tax),
        "amount_payable": _fmt(res.amount_payable),
    }
    return json.dumps(out)
