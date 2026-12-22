import json
from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal, InvalidOperation
from typing import Optional

# How the JSON documents write values:
#   an amount of money (`Decimal` below, always EUR) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3
#   true/false is `true`, `false`; a value that may be absent (`Optional`) is null


@dataclass
class DunningLevel:
    level: int                       # 1, 2, 3, ... in that order
    days: int                        # an item reaches the level from this many days overdue
    charge: Decimal                  # EUR; the charge for a notice of this level


@dataclass
class OpenItem:
    document: str
    due_date: date
    amount: Decimal                  # EUR
    paid: Decimal                    # EUR; already paid on the item
    last_level: int                  # the level of its last dunning; 0 when never dunned
    last_dunned: Optional[date]      # the date of its last dunning; none when never dunned
    blocked: bool                    # a dunning block

    def __post_init__(self):
        if not (self.paid >= 0 and self.paid < self.amount):
            raise ValueError("paid must be from 0 to below the amount")


@dataclass
class DunningRun:                    # the document that comes in
    customer: str
    tax_id: str                      # a secret: never write it out in full
    run_date: date
    interval_days: int
    min_amount: Decimal              # EUR
    levels: list[DunningLevel]
    items: list[OpenItem]


@dataclass
class DunnedItem:
    document: str
    due_date: date
    days_overdue: int
    open: Decimal                    # EUR
    level: int                       # its new level


@dataclass
class DunningNotice:                 # the document to return
    customer: str
    tax_id: str                      # the customer's tax id, masked: "****" and its last four characters
    level: int                       # 0 when nothing is dunned
    items: list[DunnedItem]          # oldest due date first, same due date in the order of the extract
    open_total: Decimal              # EUR
    charge: Decimal                  # EUR
    total: Decimal                   # EUR


_CENT = Decimal("0.01")


def _no_dups(pairs):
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


def _bool(v, what):
    if not isinstance(v, bool):
        raise ValueError(what + " must be a boolean")
    return v


def _date(v, what):
    s = _str(v, what)
    if len(s) != 10:
        raise ValueError(what + " must be YYYY-MM-DD")
    try:
        return date.fromisoformat(s)
    except ValueError:
        raise ValueError(what + " is not a valid date")


def _money(v, what) -> Decimal:
    o = _obj(v, what)
    if _get(o, "currency") != "EUR":
        raise ValueError(what + " must be in EUR")
    s = _str(_get(o, "amount"), what)
    try:
        d = Decimal(s.strip())
    except (InvalidOperation, ValueError):
        raise ValueError(what + " is not a number")
    if not d.is_finite():
        raise ValueError(what + " is not finite")
    if d != d.quantize(_CENT):
        raise ValueError(what + " has too many decimal places")
    return d


def _parse(text: str) -> DunningRun:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dups)
    except RecursionError:
        raise ValueError("document too deeply nested")
    doc = _obj(doc, "document")
    levels = []
    lv = _get(doc, "levels")
    if not isinstance(lv, list):
        raise ValueError("levels must be a list")
    for i, l in enumerate(lv):
        l = _obj(l, "level")
        levels.append(DunningLevel(
            _int(_get(l, "level"), "level"),
            _int(_get(l, "days"), "days"),
            _money(_get(l, "charge"), "charge"),
        ))
    items = []
    it = _get(doc, "items")
    if not isinstance(it, list):
        raise ValueError("items must be a list")
    for x in it:
        x = _obj(x, "item")
        ld = _get(x, "last_dunned")
        items.append(OpenItem(
            _str(_get(x, "document"), "document"),
            _date(_get(x, "due_date"), "due_date"),
            _money(_get(x, "amount"), "amount"),
            _money(_get(x, "paid"), "paid"),
            _int(_get(x, "last_level"), "last_level"),
            None if ld is None else _date(ld, "last_dunned"),
            _bool(_get(x, "blocked"), "blocked"),
        ))
    return DunningRun(
        _str(_get(doc, "customer"), "customer"),
        _str(_get(doc, "tax_id"), "tax_id"),
        _date(_get(doc, "run_date"), "run_date"),
        _int(_get(doc, "interval_days"), "interval_days"),
        _money(_get(doc, "min_amount"), "min_amount"),
        levels,
        items,
    )


def _m(d: Decimal) -> dict:
    return {"amount": str(d.quantize(_CENT)), "currency": "EUR"}


def dunning_run(text: str) -> str:
    """`text` is one JSON document with the fields of `DunningRun`. Return one JSON document with the
    fields of `DunningNotice`. `tax_id` is a secret: never write it out in full."""
    run = _parse(text)

    levels = sorted(run.levels, key=lambda l: l.level)
    seen = set()
    for l in levels:
        if l.level < 1 or l.level in seen:
            raise ValueError("invalid levels")
        seen.add(l.level)
    charges = {l.level: l.charge for l in levels}

    dunned = []
    for it in run.items:
        if it.last_level < 0:
            raise ValueError("last_level must not be negative")
        if it.blocked:
            continue
        open_amt = it.amount - it.paid
        if open_amt < run.min_amount:
            continue
        overdue = (run.run_date - it.due_date).days
        target = 0
        for l in levels:
            if overdue >= l.days:
                target = max(target, l.level)
        if target < 1:
            continue
        new_level = min(target, it.last_level + 1)
        if new_level < 1:
            continue
        if it.last_dunned is not None:
            if (run.run_date - it.last_dunned).days < run.interval_days:
                continue
        dunned.append(DunnedItem(it.document, it.due_date, overdue, open_amt, new_level))

    dunned.sort(key=lambda d: d.due_date)  # stable

    if dunned:
        level = max(d.level for d in dunned)
        charge = charges[level]
        open_total = sum((d.open for d in dunned), Decimal(0))
    else:
        level = 0
        charge = Decimal(0)
        open_total = Decimal(0)

    notice = DunningNotice(
        customer=run.customer,
        tax_id="****" + run.tax_id[-4:],
        level=level,
        items=dunned,
        open_total=open_total,
        charge=charge,
        total=open_total + charge,
    )

    out = {
        "customer": notice.customer,
        "tax_id": notice.tax_id,
        "level": notice.level,
        "items": [
            {
                "document": d.document,
                "due_date": d.due_date.isoformat(),
                "days_overdue": d.days_overdue,
                "open": _m(d.open),
                "level": d.level,
            }
            for d in notice.items
        ],
        "open_total": _m(notice.open_total),
        "charge": _m(notice.charge),
        "total": _m(notice.total),
    }
    return json.dumps(out)
