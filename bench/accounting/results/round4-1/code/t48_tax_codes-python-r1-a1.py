import json
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, InvalidOperation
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


_CENT = Decimal("0.01")
_DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")
_KINDS = ("standard", "reduced", "exempt", "reverse_charge")


def _pairs(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key")
        d[k] = v
    return d


def _str(v, name):
    if not isinstance(v, str):
        raise ValueError(f"{name} must be a string")
    return v


def _dec(v, name):
    if not isinstance(v, str):
        raise ValueError(f"{name} must be a decimal string")
    try:
        d = Decimal(v.strip())
    except (InvalidOperation, ValueError):
        raise ValueError(f"{name} is not a number")
    if not d.is_finite():
        raise ValueError(f"{name} is not finite")
    return d


def _date(v, name):
    if not isinstance(v, str) or not _DATE_RE.match(v):
        raise ValueError(f"{name} must be YYYY-MM-DD")
    try:
        return date.fromisoformat(v)
    except ValueError:
        raise ValueError(f"{name} is not a valid date")


def _money(v, name):
    if not isinstance(v, dict):
        raise ValueError(f"{name} must be an object")
    if v.get("currency") != "EUR":
        raise ValueError(f"{name} must be in EUR")
    return _dec(v.get("amount"), name)


def _q(d: Decimal) -> Decimal:
    return d.quantize(_CENT, rounding=ROUND_HALF_UP)


def _m(d: Decimal) -> dict:
    return {"amount": str(_q(d)), "currency": "EUR"}


def _parse(text: str) -> SupplierInvoice:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_pairs)
    except ValueError:
        raise ValueError("invalid JSON")
    if not isinstance(doc, dict):
        raise ValueError("document must be an object")

    codes = []
    tcs = doc.get("tax_codes")
    if not isinstance(tcs, list):
        raise ValueError("tax_codes must be a list")
    for t in tcs:
        if not isinstance(t, dict):
            raise ValueError("tax code must be an object")
        kind = _str(t.get("kind"), "kind")
        if kind not in _KINDS:
            raise ValueError("unknown kind")
        rate = _dec(t.get("rate"), "rate")
        if rate < 0:
            raise ValueError("negative rate")
        vf = _date(t.get("valid_from"), "valid_from")
        vt = t.get("valid_to")
        vt = None if vt is None else _date(vt, "valid_to")
        if vt is not None and vt < vf:
            raise ValueError("valid_to before valid_from")
        codes.append(TaxCode(_str(t.get("code"), "code"), kind, rate, vf, vt))

    items = []
    its = doc.get("items")
    if not isinstance(its, list):
        raise ValueError("items must be a list")
    for i in its:
        if not isinstance(i, dict):
            raise ValueError("item must be an object")
        q = i.get("quantity")
        if isinstance(q, bool) or not isinstance(q, int):
            raise ValueError("quantity must be an integer")
        pit = i.get("price_includes_tax")
        if not isinstance(pit, bool):
            raise ValueError("price_includes_tax must be boolean")
        desc = i.get("description", "")
        if desc is None:
            desc = ""
        items.append(InvoiceLine(_str(desc, "description"),
                                 _str(i.get("tax_code"), "tax_code"),
                                 q, _money(i.get("unit_price"), "unit_price"), pit))

    return SupplierInvoice(
        _str(doc.get("invoice_number"), "invoice_number"),
        _str(doc.get("supplier", ""), "supplier"),
        _date(doc.get("invoice_date"), "invoice_date"),
        _date(doc.get("delivery_date"), "delivery_date"),
        codes, items)


def invoice_tax(text: str) -> str:
    """`text` is one JSON document with the fields of `SupplierInvoice`. Return one JSON document with the
    fields of `InvoiceTax`. Raise ValueError to reject the invoice."""
    inv = _parse(text)

    # per code accumulation, in order of first appearance
    acc: dict[str, dict] = {}
    for line in inv.items:
        code = line.tax_code
        if code not in acc:
            matches = [
                t for t in inv.tax_codes
                if t.code == code and t.valid_from <= inv.delivery_date
                and (t.valid_to is None or inv.delivery_date <= t.valid_to)
            ]
            if not matches:
                raise ValueError(f"tax code {code!r} unknown or not in force")
            if len(matches) > 1:
                raise ValueError(f"tax code {code!r} has overlapping versions")
            acc[code] = {"tc": matches[0], "net": Decimal(0), "gross": Decimal(0)}
        amount = line.unit_price * line.quantity
        tc = acc[code]["tc"]
        if line.price_includes_tax and tc.kind in ("standard", "reduced"):
            acc[code]["gross"] += amount
        else:
            acc[code]["net"] += amount

    tax_lines = []
    net_total = Decimal(0)
    charged = Decimal(0)
    reverse = Decimal(0)
    for code, a in acc.items():
        tc = a["tc"]
        n, g = a["net"], a["gross"]
        rate = tc.rate
        if tc.kind in ("standard", "reduced"):
            tax_n = _q(n * rate / 100)
            tax_g = _q(g * rate / (100 + rate))
            base = _q(n + g - tax_g)
            tax = tax_n + tax_g
            charged += tax
        elif tc.kind == "reverse_charge":
            base = _q(n)
            tax = _q(base * rate / 100)
            reverse += tax
        else:
            base = _q(n)
            tax = Decimal(0)
        net_total += base
        tax_lines.append({
            "tax_code": code,
            "kind": tc.kind,
            "rate": format(rate, "f"),
            "base": _m(base),
            "tax": _m(tax),
        })

    out = {
        "invoice_number": inv.invoice_number,
        "tax_lines": tax_lines,
        "net_total": _m(net_total),
        "tax_charged": _m(charged),
        "reverse_charge_tax": _m(reverse),
        "amount_payable": _m(net_total + charged),
    }
    return json.dumps(out)
