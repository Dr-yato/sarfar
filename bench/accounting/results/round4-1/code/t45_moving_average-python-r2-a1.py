import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, InvalidOperation
from fractions import Fraction
from typing import Optional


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


def _no_dups(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key")
        d[k] = v
    return d


def _cents(obj, allow_negative=False) -> int:
    if not isinstance(obj, dict):
        raise ValueError("amount must be an object")
    if obj.get("currency") != "EUR":
        raise ValueError("currency must be EUR")
    s = obj.get("amount")
    if not isinstance(s, str):
        raise ValueError("amount must be a string")
    try:
        d = Decimal(s.strip())
    except InvalidOperation:
        raise ValueError("bad amount")
    if not d.is_finite():
        raise ValueError("bad amount")
    q = d.quantize(Decimal("0.01"))
    if q != d:
        raise ValueError("too many decimal places")
    c = int(q.scaleb(2))
    if c < 0 and not allow_negative:
        raise ValueError("negative amount")
    return c


def _int(v, minimum) -> int:
    if isinstance(v, bool) or not isinstance(v, int):
        raise ValueError("expected integer")
    if v < minimum:
        raise ValueError("integer out of range")
    return v


def _round(fr: Fraction) -> int:
    """Round half away from zero to an integer."""
    sign = -1 if fr < 0 else 1
    n, d = abs(fr.numerator), fr.denominator
    return sign * ((2 * n + d) // (2 * d))


def _fmt(c: int) -> dict:
    sign = "-" if c < 0 else ""
    whole, frac = divmod(abs(c), 100)
    return {"amount": f"{sign}{whole}.{frac:02d}", "currency": "EUR"}


def value_stock(text: str) -> str:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dups)
    except RecursionError:
        raise ValueError("bad document")
    if not isinstance(doc, dict):
        raise ValueError("document must be an object")
    material = doc.get("material")
    if not isinstance(material, str):
        raise ValueError("material must be a string")
    qty = _int(doc.get("opening_quantity"), 0)
    value = _cents(doc.get("opening_value"))
    raw = doc.get("movements")
    if not isinstance(raw, list):
        raise ValueError("movements must be a list")

    moves = []
    seen = set()
    for m in raw:
        if not isinstance(m, dict):
            raise ValueError("movement must be an object")
        d = m.get("doc")
        kind = m.get("kind")
        if not isinstance(d, str) or d in seen:
            raise ValueError("bad or duplicate doc")
        seen.add(d)
        if kind not in ("receipt", "issue", "invoice"):
            raise ValueError("bad kind")
        ps = m.get("posted")
        if not isinstance(ps, str) or len(ps) != 10:
            raise ValueError("bad date")
        posted = date.fromisoformat(ps)
        q = _int(m.get("quantity"), 1)
        amt = None
        ref = None
        if kind in ("receipt", "invoice"):
            amt = _cents(m.get("amount"))
        if kind == "invoice":
            ref = m.get("receipt")
            if not isinstance(ref, str):
                raise ValueError("invoice needs a receipt")
        mv = Movement(d, kind, posted, q, None, ref)
        moves.append((mv, amt))

    moves.sort(key=lambda t: t[0].posted)  # stable

    receipts = {}  # doc -> (qty, cents)
    invoiced = set()
    lines = []
    issued = 0
    pdiff_total = 0

    for mv, amt in moves:
        change = 0
        pdiff = 0
        if mv.kind == "receipt":
            receipts[mv.doc] = (mv.quantity, amt)
            change = amt
            qty += mv.quantity
            value += change
        elif mv.kind == "issue":
            if mv.quantity > qty:
                raise ValueError("issue exceeds stock")
            out = _round(Fraction(value * mv.quantity, qty))
            change = -out
            issued += out
            qty -= mv.quantity
            value += change
        else:
            if mv.receipt not in receipts or mv.receipt in invoiced:
                raise ValueError("invoice without open receipt")
            rq, rv = receipts[mv.receipt]
            if rq != mv.quantity:
                raise ValueError("invoice quantity differs from receipt")
            invoiced.add(mv.receipt)
            diff = amt - rv
            if qty >= rq:
                share = diff
            elif qty == 0:
                share = 0
            else:
                share = _round(Fraction(diff * qty, rq))
            change = share
            pdiff = diff - share
            value += change
            pdiff_total += pdiff
        avg = None
        if qty > 0:
            avg = _fmt(_round(Fraction(value, qty)))
        lines.append({
            "doc": mv.doc,
            "stock_change": _fmt(change),
            "price_difference": _fmt(pdiff),
            "quantity": qty,
            "value": _fmt(value),
            "average_price": avg,
        })

    return json.dumps({
        "material": material,
        "lines": lines,
        "issued": _fmt(issued),
        "price_differences": _fmt(pdiff_total),
        "closing_quantity": qty,
        "closing_value": _fmt(value),
    })
