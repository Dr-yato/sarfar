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
#   a value that may be absent (`Optional`) is null


@dataclass
class OrderLine:
    line: int                        # the line number
    cost_center: str
    account_group: str
    delivery_date: date
    quantity: int                    # above zero
    unit_price: Decimal              # EUR
    discount_pct: Decimal            # percent, 0 to 100

    def __post_init__(self):
        if self.quantity <= 0:
            raise ValueError("quantity must be above zero")
        if not (0 <= self.discount_pct <= 100):
            raise ValueError("discount_pct must be from 0 to 100")


@dataclass
class Budget:
    cost_center: str
    account_group: str
    year: int
    budget: Decimal                  # EUR; the budget of the year
    spent: Decimal                   # EUR; actual costs already posted
    committed: Decimal               # EUR; committed by other open orders


@dataclass
class PurchaseOrder:                 # the document that comes in
    po_number: str
    order_date: date
    tolerance_pct: Decimal
    lines: list[OrderLine]
    budgets: list[Budget]


@dataclass
class LineCheck:
    line: int
    amount: Decimal                  # EUR
    available: Optional[Decimal]     # EUR; available before this line; none when there is no budget
    status: str                      # "ok", "tolerance", "over" or "no budget"


@dataclass
class BudgetCheck:                   # the document to return
    po_number: str
    lines: list[LineCheck]           # in the order of the document
    total: Decimal                   # EUR
    status: str                      # "released", "approval" or "blocked"


CENT = Decimal("0.01")


def _pairs(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key: " + str(k))
        d[k] = v
    return d


def _obj(v, what):
    if not isinstance(v, dict):
        raise ValueError(what + " must be an object")
    return v


def _get(d, k):
    if k not in d:
        raise ValueError("missing field: " + k)
    return d[k]


def _str(v, what):
    if not isinstance(v, str) or v == "":
        raise ValueError(what + " must be a non-empty string")
    return v


def _int(v, what):
    if isinstance(v, bool) or not isinstance(v, int):
        raise ValueError(what + " must be an integer")
    return v


def _dec(v, what):
    if not isinstance(v, str):
        raise ValueError(what + " must be a decimal string")
    try:
        d = Decimal(v.strip())
    except (InvalidOperation, ValueError):
        raise ValueError(what + " is not a number")
    if not d.is_finite():
        raise ValueError(what + " is not finite")
    return d


def _date(v, what):
    if not isinstance(v, str) or len(v) != 10:
        raise ValueError(what + " must be YYYY-MM-DD")
    try:
        return date.fromisoformat(v)
    except ValueError:
        raise ValueError(what + " is not a valid date")


def _money(v, what):
    o = _obj(v, what)
    if o.get("currency") != "EUR":
        raise ValueError(what + " must be in EUR")
    return _dec(_get(o, "amount"), what)


def _out(d: Decimal) -> dict:
    return {"amount": str(d.quantize(CENT, rounding=ROUND_HALF_UP)), "currency": "EUR"}


def _parse(text: str) -> PurchaseOrder:
    try:
        doc = json.loads(text, object_pairs_hook=_pairs)
    except json.JSONDecodeError as e:
        raise ValueError(str(e))
    doc = _obj(doc, "document")
    po_number = _str(_get(doc, "po_number"), "po_number")
    order_date = _date(_get(doc, "order_date"), "order_date")
    tol = _dec(_get(doc, "tolerance_pct"), "tolerance_pct")
    if tol < 0:
        raise ValueError("tolerance_pct must not be negative")
    raw_lines = _get(doc, "lines")
    raw_budgets = _get(doc, "budgets")
    if not isinstance(raw_lines, list) or not isinstance(raw_budgets, list):
        raise ValueError("lines and budgets must be lists")
    lines = []
    for i, r in enumerate(raw_lines):
        r = _obj(r, "line")
        price = _money(_get(r, "unit_price"), "unit_price")
        if price < 0:
            raise ValueError("unit_price must not be negative")
        lines.append(OrderLine(
            line=_int(_get(r, "line"), "line"),
            cost_center=_str(_get(r, "cost_center"), "cost_center"),
            account_group=_str(_get(r, "account_group"), "account_group"),
            delivery_date=_date(_get(r, "delivery_date"), "delivery_date"),
            quantity=_int(_get(r, "quantity"), "quantity"),
            unit_price=price,
            discount_pct=_dec(_get(r, "discount_pct"), "discount_pct"),
        ))
    budgets = []
    for r in raw_budgets:
        r = _obj(r, "budget")
        budgets.append(Budget(
            cost_center=_str(_get(r, "cost_center"), "cost_center"),
            account_group=_str(_get(r, "account_group"), "account_group"),
            year=_int(_get(r, "year"), "year"),
            budget=_money(_get(r, "budget"), "budget"),
            spent=_money(_get(r, "spent"), "spent"),
            committed=_money(_get(r, "committed"), "committed"),
        ))
    return PurchaseOrder(po_number, order_date, tol, lines, budgets)


def check_po_budget(text: str) -> str:
    """`text` is one JSON document with the fields of `PurchaseOrder`. Return one JSON document with the
    fields of `BudgetCheck`."""
    po = _parse(text)

    table = {}
    for b in po.budgets:
        key = (b.cost_center, b.account_group, b.year)
        if key in table:
            raise ValueError("duplicate budget")
        table[key] = b

    remaining = {}  # key -> running available
    results = []
    total = Decimal("0")

    with localcontext() as ctx:
        ctx.prec = 60
        for ln in po.lines:
            amount = (ln.unit_price * ln.quantity * (Decimal(100) - ln.discount_pct) / Decimal(100)
                      ).quantize(CENT, rounding=ROUND_HALF_UP)
            total += amount
            key = (ln.cost_center, ln.account_group, ln.delivery_date.year)
            b = table.get(key)
            if b is None:
                results.append(LineCheck(ln.line, amount, None, "no budget"))
                continue
            if key not in remaining:
                remaining[key] = b.budget - b.spent - b.committed
            avail = remaining[key]
            if amount <= avail:
                status = "ok"
            else:
                over = amount - avail
                allowed = (b.budget * po.tolerance_pct / Decimal(100)).quantize(
                    CENT, rounding=ROUND_HALF_UP)
                status = "tolerance" if over <= allowed else "over"
            results.append(LineCheck(ln.line, amount, avail, status))
            remaining[key] = avail - amount

    statuses = [r.status for r in results]
    if any(s in ("over", "no budget") for s in statuses):
        order_status = "blocked"
    elif any(s == "tolerance" for s in statuses):
        order_status = "approval"
    else:
        order_status = "released"

    out = {
        "po_number": po.po_number,
        "lines": [
            {
                "line": r.line,
                "amount": _out(r.amount),
                "available": None if r.available is None else _out(r.available),
                "status": r.status,
            }
            for r in results
        ],
        "total": _out(total),
        "status": order_status,
    }
    return json.dumps(out)
