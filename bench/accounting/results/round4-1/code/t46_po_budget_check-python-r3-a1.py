import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, InvalidOperation, ROUND_HALF_UP, localcontext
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


def _no_dupes(pairs):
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


def _str(d, k):
    v = d.get(k)
    if not isinstance(v, str) or v == "":
        raise ValueError(k + " must be a non-empty string")
    return v


def _int(d, k):
    v = d.get(k)
    if isinstance(v, bool) or not isinstance(v, int):
        raise ValueError(k + " must be an integer")
    return v


def _dec_str(v, what):
    if not isinstance(v, str):
        raise ValueError(what + " must be a string")
    try:
        d = Decimal(v.strip())
    except InvalidOperation:
        raise ValueError(what + " is not a number")
    if not d.is_finite():
        raise ValueError(what + " is not finite")
    return d


def _dec(d, k):
    return _dec_str(d.get(k), k)


def _money(d, k):
    m = _obj(d.get(k), k)
    if m.get("currency") != "EUR":
        raise ValueError(k + " must be in EUR")
    return _dec_str(m.get("amount"), k)


def _date(d, k):
    v = d.get(k)
    if not isinstance(v, str) or len(v) != 10:
        raise ValueError(k + " must be YYYY-MM-DD")
    return date.fromisoformat(v)


def _parse(text: str) -> PurchaseOrder:
    doc = _obj(json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dupes), "document")
    raw_lines = doc.get("lines")
    raw_budgets = doc.get("budgets")
    if not isinstance(raw_lines, list) or not isinstance(raw_budgets, list):
        raise ValueError("lines and budgets must be lists")
    tol = _dec(doc, "tolerance_pct")
    if tol < 0:
        raise ValueError("tolerance_pct must not be negative")
    lines = []
    for r in raw_lines:
        r = _obj(r, "line")
        price = _money(r, "unit_price")
        if price < 0:
            raise ValueError("unit_price must not be negative")
        lines.append(OrderLine(
            line=_int(r, "line"),
            cost_center=_str(r, "cost_center"),
            account_group=_str(r, "account_group"),
            delivery_date=_date(r, "delivery_date"),
            quantity=_int(r, "quantity"),
            unit_price=price,
            discount_pct=_dec(r, "discount_pct"),
        ))
    budgets = []
    for r in raw_budgets:
        r = _obj(r, "budget")
        budgets.append(Budget(
            cost_center=_str(r, "cost_center"),
            account_group=_str(r, "account_group"),
            year=_int(r, "year"),
            budget=_money(r, "budget"),
            spent=_money(r, "spent"),
            committed=_money(r, "committed"),
        ))
    return PurchaseOrder(
        po_number=_str(doc, "po_number"),
        order_date=_date(doc, "order_date"),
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
        bmap = {}
        for b in po.budgets:
            key = (b.cost_center, b.account_group, b.year)
            if key in bmap:
                raise ValueError("duplicate budget")
            bmap[key] = b
        remaining = {}
        results = []
        total = Decimal(0)
        for ln in po.lines:
            amount = (ln.quantity * ln.unit_price * (Decimal(100) - ln.discount_pct) / Decimal(100)
                      ).quantize(CENT, rounding=ROUND_HALF_UP)
            total += amount
            key = (ln.cost_center, ln.account_group, ln.delivery_date.year)
            b = bmap.get(key)
            if b is None:
                results.append(LineCheck(ln.line, amount, None, "no budget"))
                continue
            if key not in remaining:
                remaining[key] = b.budget - b.spent - b.committed
            avail = remaining[key]
            if amount <= avail:
                status = "ok"
            else:
                tol_amt = (b.budget * po.tolerance_pct / Decimal(100)).quantize(CENT, rounding=ROUND_HALF_UP)
                if amount - avail <= tol_amt:
                    status = "tolerance"
                else:
                    status = "over"
            results.append(LineCheck(ln.line, amount, avail, status))
            remaining[key] = avail - amount
        statuses = {r.status for r in results}
        if "over" in statuses or "no budget" in statuses:
            order_status = "blocked"
        elif "tolerance" in statuses:
            order_status = "approval"
        else:
            order_status = "released"
        out = BudgetCheck(po.po_number, results, total, order_status)
        return json.dumps({
            "po_number": out.po_number,
            "lines": [
                {
                    "line": r.line,
                    "amount": _m(r.amount),
                    "available": None if r.available is None else _m(r.available),
                    "status": r.status,
                }
                for r in out.lines
            ],
            "total": _m(out.total),
            "status": out.status,
        })
