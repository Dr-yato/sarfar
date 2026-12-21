import json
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


CENT = Decimal("0.01")
KINDS = ("standard", "reduced", "exempt", "reverse_charge")


def _no_dups(pairs):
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
        raise ValueError(f"{name} must be a string")
    try:
        d = Decimal(v.strip())
    except InvalidOperation:
        raise ValueError(f"{name} is not a number")
    if not d.is_finite():
        raise ValueError(f"{name} is not finite")
    return d


def _date(v, name):
    if not isinstance(v, str) or len(v) != 10:
        raise ValueError(f"{name} must be YYYY-MM-DD")
    return date.fromisoformat(v)


def _money(v, name):
    if not isinstance(v, dict):
        raise ValueError(f"{name} must be an object")
    if v.get("currency") != "EUR":
        raise ValueError("currency must be EUR")
    return _dec(v.get("amount"), name)


def _r(d: Decimal) -> Decimal:
    return d.quantize(CENT, rounding=ROUND_HALF_UP)


def _money_out(d: Decimal) -> dict:
    return {"amount": str(_r(d)), "currency": "EUR"}


def _parse(text: str) -> SupplierInvoice:
    doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dups)
    if not isinstance(doc, dict):
        raise ValueError("document must be an object")
    codes = []
    tcs = doc["tax_codes"]
    if not isinstance(tcs, list):
        raise ValueError("tax_codes must be a list")
    for t in tcs:
        if not isinstance(t, dict):
            raise ValueError("tax code must be an object")
        kind = _str(t["kind"], "kind")
        if kind not in KINDS:
            raise ValueError("unknown kind")
        rate = _dec(t["rate"], "rate")
        if rate < 0:
            raise ValueError("negative rate")
        vf = _date(t["valid_from"], "valid_from")
        vt = t.get("valid_to")
        vt = None if vt is None else _date(vt, "valid_to")
        if vt is not None and vt < vf:
            raise ValueError("valid_to before valid_from")
        codes.append(TaxCode(_str(t["code"], "code"), kind, rate, vf, vt))
    items = []
    its = doc["items"]
    if not isinstance(its, list) or not its:
        raise ValueError("items must be a non-empty list")
    for i in its:
        if not isinstance(i, dict):
            raise ValueError("item must be an object")
        q = i["quantity"]
        if isinstance(q, bool) or not isinstance(q, int):
            raise ValueError("quantity must be an integer")
        pit = i["price_includes_tax"]
        if not isinstance(pit, bool):
            raise ValueError("price_includes_tax must be boolean")
        items.append(InvoiceLine(
            _str(i.get("description", ""), "description"),
            _str(i["tax_code"], "tax_code"),
            q,
            _money(i["unit_price"], "unit_price"),
            pit,
        ))
    return SupplierInvoice(
        _str(doc["invoice_number"], "invoice_number"),
        _str(doc.get("supplier", ""), "supplier"),
        _date(doc["invoice_date"], "invoice_date"),
        _date(doc["delivery_date"], "delivery_date"),
        codes,
        items,
    )


def invoice_tax(text: str) -> str:
    """`text` is one JSON document with the fields of `SupplierInvoice`. Return one JSON document with the
    fields of `InvoiceTax`. Raise ValueError to reject the invoice."""
    try:
        inv = _parse(text)
        dd = inv.delivery_date

        groups: dict = {}  # code -> [TaxCode, net_sum, gross_sum]
        for line in inv.items:
            if line.tax_code not in groups:
                matches = [
                    t for t in inv.tax_codes
                    if t.code == line.tax_code and t.valid_from <= dd
                    and (t.valid_to is None or dd <= t.valid_to)
                ]
                if not matches:
                    raise ValueError(f"no tax code version in force: {line.tax_code}")
                if len(matches) > 1:
                    raise ValueError(f"ambiguous tax code versions: {line.tax_code}")
                groups[line.tax_code] = [matches[0], Decimal(0), Decimal(0)]
            g = groups[line.tax_code]
            amount = line.quantity * line.unit_price
            if line.price_includes_tax and g[0].kind in ("standard", "reduced"):
                g[2] += amount
            else:
                g[1] += amount

        tax_lines = []
        net_total = Decimal(0)
        charged = Decimal(0)
        rc = Decimal(0)
        for code, (tc, net, gross) in groups.items():
            rate = tc.rate
            if tc.kind in ("standard", "reduced"):
                t_net = _r(net * rate / 100)
                t_gross = _r(gross * rate / (100 + rate))
                tax = t_net + t_gross
                base = _r(net + gross - t_gross)
                charged += tax
            elif tc.kind == "reverse_charge":
                base = _r(net + gross)
                tax = _r(base * rate / 100)
                rc += tax
            else:
                base = _r(net + gross)
                tax = Decimal(0)
            net_total += base
            tax_lines.append({
                "tax_code": code,
                "kind": tc.kind,
                "rate": str(rate),
                "base": _money_out(base),
                "tax": _money_out(tax),
            })

        out = {
            "invoice_number": inv.invoice_number,
            "tax_lines": tax_lines,
            "net_total": _money_out(net_total),
            "tax_charged": _money_out(charged),
            "reverse_charge_tax": _money_out(rc),
            "amount_payable": _money_out(net_total + charged),
        }
        return json.dumps(out)
    except ValueError:
        raise
    except (KeyError, TypeError, AttributeError, InvalidOperation, ArithmeticError) as e:
        raise ValueError(f"invalid invoice: {e}")
