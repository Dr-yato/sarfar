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
    if not isinstance(v, str):
        raise ValueError(what + " must be a string")
    return v


def _int(v, what):
    if isinstance(v, bool) or not isinstance(v, int):
        raise ValueError(what + " must be an integer")
    return v


def _dec(v, what):
    if isinstance(v, bool):
        raise ValueError(what + " must be a decimal")
    if isinstance(v, str):
        try:
            d = Decimal(v.strip())
        except InvalidOperation:
            raise ValueError(what + " is not a number")
    elif isinstance(v, (int, Decimal)):
        d = Decimal(v)
    else:
        raise ValueError(what + " must be a decimal")
    if not d.is_finite():
        raise ValueError(what + " must be finite")
    return d


def _date(v, what):
    s = _str(v, what)
    if len(s) != 10:
        raise ValueError(what + " must be YYYY-MM-DD")
    try:
        return date.fromisoformat(s)
    except ValueError:
        raise ValueError(what + " is not a valid date")


def _money(v, what):
    o = _obj(v, what)
    cur = _get(o, "currency")
    if cur != "EUR":
        raise ValueError(what + " must be in EUR")
    return _dec(_get(o, "amount"), what)


def _parse(text: str) -> PurchaseOrder:
    doc = _obj(json.loads(text, parse_float=Decimal, object_pairs_hook=_pairs), "document")
    lines_raw = _get(doc, "lines")
    budgets_raw = _get(doc, "budgets")
    if not isinstance(lines_raw, list) or not isinstance(budgets_raw, list):
        raise ValueError("lines and budgets must be lists")
    lines = []
    for r in lines_raw:
        r = _obj(r, "line")
        lines.append(OrderLine(
            line=_int(_get(r, "line"), "line"),
            cost_center=_str(_get(r, "cost_center"), "cost_center"),
            account_group=_str(_get(r, "account_group"), "account_group"),
            delivery_date=_date(_get(r, "delivery_date"), "delivery_date"),
            quantity=_int(_get(r, "quantity"), "quantity"),
            unit_price=_money(_get(r, "unit_price"), "unit_price"),
            discount_pct=_dec(_get(r, "discount_pct"), "discount_pct"),
        ))
    budgets = []
    for r in budgets_raw:
        r = _obj(r, "budget")
        budgets.append(Budget(
            cost_center=_str(_get(r, "cost_center"), "cost_center"),
            account_group=_str(_get(r, "account_group"), "account_group"),
            year=_int(_get(r, "year"), "year"),
            budget=_money(_get(r, "budget"), "budget"),
            spent=_money(_get(r, "spent"), "spent"),
            committed=_money(_get(r, "committed"), "committed"),
        ))
    tol = _dec(_get(doc, "tolerance_pct"), "tolerance_pct")
    if tol < 0:
        raise ValueError("tolerance_pct must not be negative")
    return PurchaseOrder(
        po_number=_str(_get(doc, "po_number"), "po_number"),
        order_date=_date(_get(doc, "order_date"), "order_date"),
        tolerance_pct=tol,
        lines=lines,
        budgets=budgets,
    )


def _m(d: Decimal) -> dict:
    return {"amount": str(d.quantize(CENT, rounding=ROUND_HALF_UP)), "currency": "EUR"}


def check_po_budget(text: str) -> str:
    """`text` is one JSON document with the fields of `PurchaseOrder`. Return one JSON document with the
    fields of `BudgetCheck`."""
    po = _parse(text)
    with localcontext() as ctx:
        ctx.prec = 60
        index: dict = {}
        for b in po.budgets:
            key = (b.cost_center, b.account_group, b.year)
            if key in index:
                raise ValueError("duplicate budget")
            index[key] = b
        remaining: dict = {}
        results = []
        total = Decimal(0)
        for ln in po.lines:
            amount = (ln.quantity * ln.unit_price * (Decimal(100) - ln.discount_pct) / Decimal(100)
                      ).quantize(CENT, rounding=ROUND_HALF_UP)
            total += amount
            key = (ln.cost_center, ln.account_group, ln.delivery_date.year)
            b = index.get(key)
            if b is None:
                results.append(LineCheck(ln.line, amount, None, "no budget"))
                continue
            if key not in remaining:
                remaining[key] = b.budget - b.spent - b.committed
            avail = remaining[key]
            tol = (b.budget * po.tolerance_pct / Decimal(100)).quantize(CENT, rounding=ROUND_HALF_UP)
            if amount <= avail:
                status = "ok"
            elif amount - avail <= tol:
                status = "tolerance"
            else:
                status = "over"
            remaining[key] = avail - amount
            results.append(LineCheck(ln.line, amount, avail, status))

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
                    "amount": _m(r.amount),
                    "available": None if r.available is None else _m(r.available),
                    "status": r.status,
                }
                for r in results
            ],
            "total": _m(total),
            "status": order_status,
        }
        return json.dumps(out)
