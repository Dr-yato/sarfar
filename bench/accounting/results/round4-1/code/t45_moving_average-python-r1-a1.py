import json
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, InvalidOperation, localcontext
from typing import Optional

# How the JSON documents write values:
#   an amount of money (`Decimal` below, always EUR) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3
#   a value that may be absent (`Optional`) is null


@dataclass
class Movement:
    doc: str                         # the document number
    kind: str                        # "receipt", "issue" or "invoice"
    posted: date                     # the posting date
    quantity: int                    # units; for an invoice, the units of its receipt
    amount: Optional[Decimal]        # EUR; receipt: its value at the order price; invoice: the invoiced amount; issue: none
    receipt: Optional[str]           # invoice: the document number of its receipt; otherwise none

    def __post_init__(self):
        if self.quantity <= 0:
            raise ValueError("quantity must be above zero")


@dataclass
class StockMovements:                # the document that comes in
    material: str
    opening_quantity: int
    opening_value: Decimal           # EUR
    movements: list[Movement]


@dataclass
class StockLine:
    doc: str
    stock_change: Decimal            # EUR; what the movement changed in the stock value; negative for an issue
    price_difference: Decimal        # EUR; what it put on the price difference account
    quantity: int                    # units in stock after the movement
    value: Decimal                   # EUR; stock value after the movement
    average_price: Optional[Decimal] # EUR; value / units after the movement; none when no units are left


@dataclass
class StockValuation:                # the document to return
    material: str
    lines: list[StockLine]           # one per movement, by posting date, same date in the order of the document
    issued: Decimal                  # EUR; the value of all issues, positive
    price_differences: Decimal       # EUR; the total put on the price difference account
    closing_quantity: int
    closing_value: Decimal           # EUR


CENT = Decimal("0.01")
DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")


def _no_dups(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key")
        d[k] = v
    return d


def _int(v, name):
    if isinstance(v, bool) or not isinstance(v, int):
        raise ValueError(f"{name} must be an integer")
    return v


def _str(v, name):
    if not isinstance(v, str) or not v:
        raise ValueError(f"{name} must be a non-empty string")
    return v


def _amount(v, name):
    if not isinstance(v, dict):
        raise ValueError(f"{name} must be an amount")
    if v.get("currency") != "EUR":
        raise ValueError(f"{name} must be in EUR")
    s = v.get("amount")
    if not isinstance(s, str):
        raise ValueError(f"{name} amount must be a string")
    try:
        d = Decimal(s.strip())
    except (InvalidOperation, ValueError):
        raise ValueError(f"{name} is not a number")
    if not d.is_finite():
        raise ValueError(f"{name} is not finite")
    if d.as_tuple().exponent < -2:
        raise ValueError(f"{name} has too many decimal places")
    return d


def _q(d: Decimal) -> Decimal:
    r = d.quantize(CENT, rounding=ROUND_HALF_UP)
    if r == 0:
        r = Decimal("0.00")
    return r


def _ratio(value: Decimal, num: int, den: int) -> Decimal:
    with localcontext() as ctx:
        ctx.prec = 60
        return _q(value * num / den)


def _parse(text: str) -> StockMovements:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dups)
    except (json.JSONDecodeError, RecursionError):
        raise ValueError("invalid JSON")
    if not isinstance(doc, dict):
        raise ValueError("document must be an object")
    material = _str(doc.get("material"), "material")
    oq = _int(doc.get("opening_quantity"), "opening_quantity")
    if oq < 0:
        raise ValueError("opening quantity negative")
    ov = _amount(doc.get("opening_value"), "opening_value")
    if ov < 0:
        raise ValueError("opening value negative")
    raw = doc.get("movements")
    if not isinstance(raw, list):
        raise ValueError("movements must be a list")
    moves = []
    for m in raw:
        if not isinstance(m, dict):
            raise ValueError("movement must be an object")
        kind = m.get("kind")
        if kind not in ("receipt", "issue", "invoice"):
            raise ValueError("unknown kind")
        p = m.get("posted")
        if not isinstance(p, str) or not DATE_RE.match(p):
            raise ValueError("bad date")
        try:
            posted = date.fromisoformat(p)
        except ValueError:
            raise ValueError("bad date")
        q = _int(m.get("quantity"), "quantity")
        amt = m.get("amount")
        rec = m.get("receipt")
        if kind == "issue":
            amount = None
            if rec is not None:
                raise ValueError("issue must not name a receipt")
        elif kind == "receipt":
            amount = _amount(amt, "amount")
            if amount < 0:
                raise ValueError("negative receipt amount")
            if rec is not None:
                raise ValueError("receipt must not name a receipt")
        else:
            amount = _amount(amt, "amount")
            if amount < 0:
                raise ValueError("negative invoice amount")
            rec = _str(rec, "receipt")
        moves.append(Movement(_str(m.get("doc"), "doc"), kind, posted, q, amount, rec))
    return StockMovements(material, oq, ov, moves)


def _money(d: Decimal) -> dict:
    return {"amount": str(_q(d)), "currency": "EUR"}


def value_stock(text: str) -> str:
    """`text` is one JSON document with the fields of `StockMovements`. Return one JSON document with the
    fields of `StockValuation`. Raise ValueError to reject the month."""
    sm = _parse(text)
    docs = set()
    for m in sm.movements:
        if m.doc in docs:
            raise ValueError("duplicate document number")
        docs.add(m.doc)

    ordered = sorted(sm.movements, key=lambda m: m.posted)  # stable

    qty = sm.opening_quantity
    value = _q(sm.opening_value)
    receipts: dict[str, Movement] = {}
    invoiced: set[str] = set()
    lines = []
    issued = Decimal("0.00")
    pdiff_total = Decimal("0.00")

    for m in ordered:
        change = Decimal("0.00")
        pd = Decimal("0.00")
        if m.kind == "receipt":
            change = _q(m.amount)
            qty += m.quantity
            value += change
            receipts[m.doc] = m
        elif m.kind == "issue":
            if m.quantity > qty:
                raise ValueError("issue exceeds stock")
            out = _ratio(value, m.quantity, qty)
            change = -out
            qty -= m.quantity
            value -= out
            issued += out
        else:
            r = receipts.get(m.receipt)
            if r is None:
                raise ValueError("invoice without earlier receipt")
            if m.receipt in invoiced:
                raise ValueError("receipt invoiced twice")
            if m.quantity != r.quantity:
                raise ValueError("invoice quantity differs from receipt")
            invoiced.add(m.receipt)
            diff = _q(m.amount) - _q(r.amount)
            if qty >= r.quantity:
                to_stock = diff
            elif qty == 0:
                to_stock = Decimal("0.00")
            else:
                to_stock = _ratio(diff, qty, r.quantity)
            pd = diff - to_stock
            change = to_stock
            value += to_stock
            pdiff_total += pd
        avg = None
        if qty > 0:
            with localcontext() as ctx:
                ctx.prec = 60
                avg = _q(value / qty)
        lines.append({
            "doc": m.doc,
            "stock_change": _money(change),
            "price_difference": _money(pd),
            "quantity": qty,
            "value": _money(value),
            "average_price": _money(avg) if avg is not None else None,
        })

    out = {
        "material": sm.material,
        "lines": lines,
        "issued": _money(issued),
        "price_differences": _money(pdiff_total),
        "closing_quantity": qty,
        "closing_value": _money(value),
    }
    return json.dumps(out)
