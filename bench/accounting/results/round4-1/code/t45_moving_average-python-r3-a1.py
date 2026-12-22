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


def _money(v, name) -> int:
    """Return the amount in cents."""
    if not isinstance(v, dict):
        raise ValueError(f"{name} must be an amount object")
    if v.get("currency") != "EUR":
        raise ValueError(f"{name} must be in EUR")
    s = v.get("amount")
    if not isinstance(s, str):
        raise ValueError(f"{name} amount must be a string")
    try:
        d = Decimal(s.strip())
    except InvalidOperation:
        raise ValueError(f"{name} is not a number")
    if not d.is_finite():
        raise ValueError(f"{name} is not finite")
    if d.as_tuple().exponent < -2:
        raise ValueError(f"{name} has more than two decimals")
    return int(d.scaleb(2))


def _rdiv(n: int, d: int) -> int:
    """n / d rounded half away from zero; d > 0."""
    sign = -1 if n < 0 else 1
    q, r = divmod(abs(n), d)
    if 2 * r >= d:
        q += 1
    return sign * q


def _fmt(c: int) -> str:
    sign = "-" if c < 0 else ""
    a, b = divmod(abs(c), 100)
    return f"{sign}{a}.{b:02d}"


def _money_out(c: int) -> dict:
    return {"amount": _fmt(c), "currency": "EUR"}


def _parse(text: str):
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dups)
    except RecursionError:
        raise ValueError("bad document")
    if not isinstance(doc, dict):
        raise ValueError("document must be an object")
    material = _str(doc.get("material"), "material")
    oq = _int(doc.get("opening_quantity"), "opening_quantity")
    if oq < 0:
        raise ValueError("negative opening quantity")
    ov = _money(doc.get("opening_value"), "opening_value")
    if ov < 0 or (oq == 0 and ov != 0):
        raise ValueError("bad opening value")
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
            raise ValueError("unknown kind")
        ps = m.get("posted")
        if not isinstance(ps, str) or len(ps) != 10:
            raise ValueError("bad date")
        posted = date.fromisoformat(ps)
        qty = _int(m.get("quantity"), "quantity")
        amount = None
        receipt = None
        if kind in ("receipt", "invoice"):
            amount = _money(m.get("amount"), "amount")
            if amount < 0:
                raise ValueError("negative amount")
        if kind == "invoice":
            receipt = _str(m.get("receipt"), "receipt")
        mv = Movement(name, kind, posted, qty, None, receipt)
        moves.append((mv, amount))
    return material, oq, ov, moves


def value_stock(text: str) -> str:
    """`text` is one JSON document with the fields of `StockMovements`. Return one JSON document with the
    fields of `StockValuation`. Raise ValueError to reject the month."""
    try:
        material, qty, value, moves = _parse(text)
        order = sorted(moves, key=lambda p: p[0].posted)  # stable
        receipts = {}   # doc -> (quantity, value cents)
        invoiced = set()
        lines = []
        issued = 0
        pdiff_total = 0
        for mv, amount in order:
            change = 0
            pdiff = 0
            if mv.kind == "receipt":
                qty += mv.quantity
                value += amount
                change = amount
                receipts[mv.doc] = (mv.quantity, amount)
            elif mv.kind == "issue":
                if mv.quantity > qty:
                    raise ValueError("issue exceeds stock")
                out = _rdiv(value * mv.quantity, qty)
                qty -= mv.quantity
                value -= out
                change = -out
                issued += out
            else:
                r = receipts.get(mv.receipt)
                if r is None:
                    raise ValueError("invoice for unknown or later receipt")
                if mv.receipt in invoiced:
                    raise ValueError("receipt invoiced twice")
                if mv.quantity != r[0]:
                    raise ValueError("invoice quantity differs from receipt")
                invoiced.add(mv.receipt)
                diff = amount - r[1]
                if qty >= r[0]:
                    share = diff
                elif qty == 0:
                    share = 0
                else:
                    share = _rdiv(diff * qty, r[0])
                value += share
                change = share
                pdiff = diff - share
                pdiff_total += pdiff
            avg = _rdiv(value, qty) if qty > 0 else None
            lines.append({
                "doc": mv.doc,
                "stock_change": _money_out(change),
                "price_difference": _money_out(pdiff),
                "quantity": qty,
                "value": _money_out(value),
                "average_price": _money_out(avg) if avg is not None else None,
            })
        result = {
            "material": material,
            "lines": lines,
            "issued": _money_out(issued),
            "price_differences": _money_out(pdiff_total),
            "closing_quantity": qty,
            "closing_value": _money_out(value),
        }
        return json.dumps(result)
    except ValueError:
        raise
    except (InvalidOperation, KeyError, TypeError, AttributeError, OverflowError) as e:
        raise ValueError(f"invalid document: {e}")
