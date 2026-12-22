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


def _pairs(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key")
        d[k] = v
    return d


def _str(d, key):
    if not isinstance(d, dict) or key not in d:
        raise ValueError(f"missing {key}")
    v = d[key]
    if not isinstance(v, str):
        raise ValueError(f"{key} must be a string")
    return v


def _dec(s):
    if not isinstance(s, str):
        raise ValueError("decimal must be a string")
    try:
        v = Decimal(s.strip())
    except (InvalidOperation, ValueError):
        raise ValueError("bad decimal")
    if not v.is_finite():
        raise ValueError("bad decimal")
    return v


def _date(s):
    if not isinstance(s, str) or len(s) != 10:
        raise ValueError("bad date")
    try:
        return date.fromisoformat(s)
    except ValueError:
        raise ValueError("bad date")


def _money(v):
    if not isinstance(v, dict):
        raise ValueError("bad amount")
    if v.get("currency") != "EUR":
        raise ValueError("currency must be EUR")
    return _dec(v.get("amount"))


def _parse(text: str) -> SupplierInvoice:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_pairs)
    except (json.JSONDecodeError, RecursionError):
        raise ValueError("invalid JSON")
    if not isinstance(doc, dict):
        raise ValueError("document must be an object")
    codes = []
    tcs = doc.get("tax_codes")
    if not isinstance(tcs, list):
        raise ValueError("tax_codes must be a list")
    for t in tcs:
        if not isinstance(t, dict):
            raise ValueError("bad tax code")
        kind = _str(t, "kind")
        if kind not in _KINDS:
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
        if not isinstance(i, dict):
            raise ValueError("bad item")
        q = i.get("quantity")
        if isinstance(q, bool) or not isinstance(q, int):
            raise ValueError("quantity must be an integer")
        pit = i.get("price_includes_tax")
        if not isinstance(pit, bool):
            raise ValueError("price_includes_tax must be boolean")
        items.append(InvoiceLine(_str(i, "description"), _str(i, "tax_code"), q,
                                 _money(i.get("unit_price")), pit))
    return SupplierInvoice(_str(doc, "invoice_number"), _str(doc, "supplier"),
                           _date(doc.get("invoice_date")), _date(doc.get("delivery_date")),
                           codes, items)


def _amt(d: Decimal) -> dict:
    return {"amount": str(d.quantize(_CENT, rounding=ROUND_HALF_UP)), "currency": "EUR"}


def invoice_tax(text: str) -> str:
    """`text` is one JSON document with the fields of `SupplierInvoice`. Return one JSON document with the
    fields of `InvoiceTax`. Raise ValueError to reject the invoice."""
    inv = _parse(text)
    with localcontext() as ctx:
        ctx.prec = 60
        order: list[str] = []
        nets: dict[str, Decimal] = {}
        grosses: dict[str, Decimal] = {}
        for ln in inv.items:
            if ln.tax_code not in nets:
                order.append(ln.tax_code)
                nets[ln.tax_code] = Decimal(0)
                grosses[ln.tax_code] = Decimal(0)
            amount = ln.unit_price * ln.quantity
            if ln.price_includes_tax:
                grosses[ln.tax_code] += amount
            else:
                nets[ln.tax_code] += amount

        tax_lines = []
        net_total = Decimal(0)
        charged = Decimal(0)
        reverse = Decimal(0)
        for code in order:
            matches = [t for t in inv.tax_codes
                       if t.code == code and t.valid_from <= inv.delivery_date
                       and (t.valid_to is None or inv.delivery_date <= t.valid_to)]
            if len(matches) != 1:
                raise ValueError("no unique tax code version in force")
            tc = matches[0]
            net, gross = nets[code], grosses[code]
            if tc.kind == "exempt":
                base = (net + gross).quantize(_CENT, rounding=ROUND_HALF_UP)
                tax = Decimal(0)
            elif tc.kind == "reverse_charge":
                base = (net + gross).quantize(_CENT, rounding=ROUND_HALF_UP)
                tax = ((net + gross) * tc.rate / 100).quantize(_CENT, rounding=ROUND_HALF_UP)
                reverse += tax
            else:
                t_net = (net * tc.rate / 100).quantize(_CENT, rounding=ROUND_HALF_UP)
                t_gross = (gross * tc.rate / (100 + tc.rate)).quantize(_CENT, rounding=ROUND_HALF_UP)
                base = (net + gross).quantize(_CENT, rounding=ROUND_HALF_UP) - t_gross
                tax = t_net + t_gross
                charged += tax
            net_total += base
            tax_lines.append({
                "tax_code": code,
                "kind": tc.kind,
                "rate": str(tc.rate),
                "base": _amt(base),
                "tax": _amt(tax),
            })
        out = {
            "invoice_number": inv.invoice_number,
            "tax_lines": tax_lines,
            "net_total": _amt(net_total),
            "tax_charged": _amt(charged),
            "reverse_charge_tax": _amt(reverse),
            "amount_payable": _amt(net_total + charged),
        }
    return json.dumps(out, ensure_ascii=False)
