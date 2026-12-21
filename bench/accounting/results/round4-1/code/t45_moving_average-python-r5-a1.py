import json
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
    if not isinstance(v, dict):
        raise ValueError(name + " must be an amount")
    if v.get("currency") != "EUR":
        raise ValueError("currency must be EUR")
    s = v.get("amount")
    if not isinstance(s, str):
        raise ValueError(name + " amount must be a string")
    try:
        d = Decimal(s)
    except InvalidOperation:
        raise ValueError("bad amount")
    if not d.is_finite():
        raise ValueError("bad amount")
    if d.as_tuple().exponent < -2:
        raise ValueError("too many decimal places")
    return int(d.scaleb(2))


def _fmt(c: int) -> str:
    sign = "-" if c < 0 else ""
    a = abs(c)
    return f"{sign}{a // 100}.{a % 100:02d}"


def _money(c: int) -> dict:
    return {"amount": _fmt(c), "currency": "EUR"}


def _rdiv(n: int, d: int) -> int:
    q, r = divmod(abs(n), d)
    if 2 * r >= d:
        q += 1
    return -q if n < 0 else q


def _date(v):
    if not isinstance(v, str) or len(v) != 10 or v[4] != "-" or v[7] != "-":
        raise ValueError("bad date")
    return date.fromisoformat(v)


def _compute(text: str) -> dict:
    doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dupes)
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
    seen = set()
    for m in raw:
        if not isinstance(m, dict):
            raise ValueError("movement must be an object")
        name = _str(m.get("doc"), "doc")
        if name in seen:
            raise ValueError("duplicate document number")
        seen.add(name)
        kind = m.get("kind")
        if kind not in ("receipt", "issue", "invoice"):
            raise ValueError("bad kind")
        qty = _int(m.get("quantity"), "quantity")
        posted = _date(m.get("posted"))
        amt_raw = m.get("amount")
        rec = m.get("receipt")
        amt = None
        if kind == "issue":
            if amt_raw is not None or rec is not None:
                raise ValueError("issue must not have amount or receipt")
        else:
            amt = _cents(amt_raw, "amount")
            if amt < 0:
                raise ValueError("negative amount")
            if kind == "receipt":
                if rec is not None:
                    raise ValueError("receipt must not name a receipt")
            else:
                _str(rec, "receipt")
        mv = Movement(name, kind, posted, qty, None, rec)  # validates quantity
        moves.append((mv, amt))

    moves.sort(key=lambda t: t[0].posted)  # stable

    qty_stock = oq
    val = ov
    receipts = {}   # doc -> (quantity, cents)
    invoiced = set()
    lines = []
    issued = 0
    pdiff_total = 0

    for mv, amt in moves:
        change = 0
        pd = 0
        if mv.kind == "receipt":
            change = amt
            qty_stock += mv.quantity
            val += amt
            receipts[mv.doc] = (mv.quantity, amt)
        elif mv.kind == "issue":
            if mv.quantity > qty_stock:
                raise ValueError("issue exceeds stock")
            out = _rdiv(val * mv.quantity, qty_stock)
            change = -out
            val -= out
            qty_stock -= mv.quantity
            issued += out
        else:
            r = receipts.get(mv.receipt)
            if r is None:
                raise ValueError("invoice refers to unknown or later receipt")
            if mv.receipt in invoiced:
                raise ValueError("receipt invoiced twice")
            if mv.quantity != r[0]:
                raise ValueError("invoice quantity differs from receipt")
            invoiced.add(mv.receipt)
            diff = amt - r[1]
            if qty_stock >= r[0]:
                share = diff
            elif qty_stock == 0:
                share = 0
            else:
                share = _rdiv(diff * qty_stock, r[0])
            change = share
            pd = diff - share
            val += share
            pdiff_total += pd
        avg = None
        if qty_stock > 0:
            avg = _money(_rdiv(val, qty_stock))
        lines.append({
            "doc": mv.doc,
            "stock_change": _money(change),
            "price_difference": _money(pd),
            "quantity": qty_stock,
            "value": _money(val),
            "average_price": avg,
        })

    return {
        "material": material,
        "lines": lines,
        "issued": _money(issued),
        "price_differences": _money(pdiff_total),
        "closing_quantity": qty_stock,
        "closing_value": _money(val),
    }


def value_stock(text: str) -> str:
    """`text` is one JSON document with the fields of `StockMovements`. Return one JSON document with the
    fields of `StockValuation`. Raise ValueError to reject the month."""
    try:
        return json.dumps(_compute(text))
    except ValueError:
        raise
    except (InvalidOperation, KeyError, TypeError, AttributeError, OverflowError) as e:
        raise ValueError(str(e))
