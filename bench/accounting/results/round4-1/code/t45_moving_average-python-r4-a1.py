import json
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, InvalidOperation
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


_DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")


def _no_dupes(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key")
        d[k] = v
    return d


def _int(v, name):
    if isinstance(v, bool) or not isinstance(v, int):
        raise ValueError(name + " must be an integer")
    return v


def _str(v, name):
    if not isinstance(v, str) or not v:
        raise ValueError(name + " must be a non-empty string")
    return v


def _cents(v, name):
    """Parse an amount object into integer cents."""
    if not isinstance(v, dict):
        raise ValueError(name + " must be an amount")
    if v.get("currency") != "EUR":
        raise ValueError(name + " must be in EUR")
    a = v.get("amount")
    if not isinstance(a, str):
        raise ValueError(name + " amount must be a string")
    try:
        d = Decimal(a.strip())
    except InvalidOperation:
        raise ValueError(name + " is not a number")
    if not d.is_finite():
        raise ValueError(name + " is not finite")
    if d.as_tuple().exponent < -2 and d != d.quantize(Decimal("0.01")):
        raise ValueError(name + " has more than two decimals")
    c = d.quantize(Decimal("0.01"))
    return int(c.scaleb(2))


def _rdiv(n: int, d: int) -> int:
    """n / d rounded half away from zero; d > 0."""
    q, r = divmod(abs(n), d)
    if 2 * r >= d:
        q += 1
    return -q if n < 0 else q


def _fmt(c: int) -> str:
    sign = "-" if c < 0 else ""
    w, f = divmod(abs(c), 100)
    return "%s%d.%02d" % (sign, w, f)


def _money(c: int) -> dict:
    return {"amount": _fmt(c), "currency": "EUR"}


def _parse(text: str) -> StockMovements:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dupes)
    except (TypeError, RecursionError):
        raise ValueError("invalid document")
    if not isinstance(doc, dict):
        raise ValueError("document must be an object")
    material = _str(doc.get("material"), "material")
    oq = _int(doc.get("opening_quantity"), "opening_quantity")
    if oq < 0:
        raise ValueError("negative opening quantity")
    ov = _cents(doc.get("opening_value"), "opening_value")
    if ov < 0:
        raise ValueError("negative opening value")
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
        d = _str(m.get("doc"), "doc")
        ps = m.get("posted")
        if not isinstance(ps, str) or not _DATE_RE.match(ps):
            raise ValueError("bad date")
        posted = date.fromisoformat(ps)
        q = _int(m.get("quantity"), "quantity")
        amt = None
        rec = None
        if kind in ("receipt", "invoice"):
            amt = _cents(m.get("amount"), "amount")
            if amt < 0:
                raise ValueError("negative amount")
        if kind == "invoice":
            rec = _str(m.get("receipt"), "receipt")
        moves.append(Movement(d, kind, posted, q, amt, rec))
    # amounts stored as integer cents in the Decimal-typed field is avoided below:
    return StockMovements(material, oq, ov, moves)  # type: ignore[arg-type]


def value_stock(text: str) -> str:
    """`text` is one JSON document with the fields of `StockMovements`. Return one JSON document with the
    fields of `StockValuation`. Raise ValueError to reject the month."""
    if not isinstance(text, str):
        raise ValueError("text expected")
    sm = _parse(text)
    # amount fields hold integer cents internally
    seen = set()
    for m in sm.movements:
        if m.doc in seen:
            raise ValueError("duplicate document number")
        seen.add(m.doc)

    order = sorted(sm.movements, key=lambda m: m.posted)  # stable
    units = sm.opening_quantity
    value = int(sm.opening_value)
    receipts = {}      # doc -> Movement, processed
    invoiced = set()
    issued = 0
    pdiff_total = 0
    lines = []

    for m in order:
        change = 0
        pd = 0
        if m.kind == "receipt":
            change = m.amount
            units += m.quantity
            value += change
            receipts[m.doc] = m
        elif m.kind == "issue":
            if m.quantity > units:
                raise ValueError("issue exceeds stock")
            out = _rdiv(value * m.quantity, units)
            change = -out
            issued += out
            units -= m.quantity
            value -= out
        else:
            r = receipts.get(m.receipt)
            if r is None:
                raise ValueError("invoice receipt unknown or not yet posted")
            if m.receipt in invoiced:
                raise ValueError("receipt invoiced twice")
            if m.quantity != r.quantity:
                raise ValueError("invoice quantity differs from receipt")
            invoiced.add(m.receipt)
            diff = m.amount - r.amount
            if units >= r.quantity:
                share = diff
            elif units == 0:
                share = 0
            else:
                share = _rdiv(diff * units, r.quantity)
            change = share
            pd = diff - share
            value += share
            pdiff_total += pd
        avg = None
        if units > 0:
            avg = _money(_rdiv(value, units))
        lines.append({
            "doc": m.doc,
            "stock_change": _money(change),
            "price_difference": _money(pd),
            "quantity": units,
            "value": _money(value),
            "average_price": avg,
        })

    out = {
        "material": sm.material,
        "lines": lines,
        "issued": _money(issued),
        "price_differences": _money(pdiff_total),
        "closing_quantity": units,
        "closing_value": _money(value),
    }
    return json.dumps(out)
