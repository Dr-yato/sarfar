import json
from dataclasses import dataclass
from datetime import date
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


def _get(d, key):
    if key not in d:
        raise ValueError("missing field: " + key)
    return d[key]


def _str(v, what):
    if not isinstance(v, str):
        raise ValueError(what + " must be a string")
    return v


def _int(v, what):
    if isinstance(v, bool) or not isinstance(v, int):
        raise ValueError(what + " must be a whole number")
    return v


def _bool(v, what):
    if not isinstance(v, bool):
        raise ValueError(what + " must be true or false")
    return v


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
    if o.get("currency") != "EUR":
        raise ValueError(what + " must be in EUR")
    s = _str(_get(o, "amount"), what)
    try:
        d = Decimal(s)
    except InvalidOperation:
        raise ValueError(what + " is not a number")
    if not d.is_finite():
        raise ValueError(what + " is not finite")
    if d != d.quantize(_CENT):
        raise ValueError(what + " has too many decimal places")
    return d


def _money_out(d: Decimal) -> dict:
    return {"amount": str(d.quantize(_CENT)), "currency": "EUR"}


def _parse(text: str) -> DunningRun:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dupes)
    except json.JSONDecodeError as e:
        raise ValueError(str(e))
    doc = _obj(doc, "document")
    levels = []
    lv = _get(doc, "levels")
    if not isinstance(lv, list):
        raise ValueError("levels must be a list")
    for l in lv:
        l = _obj(l, "level")
        levels.append(DunningLevel(
            _int(_get(l, "level"), "level"),
            _int(_get(l, "days"), "days"),
            _money(_get(l, "charge"), "charge"),
        ))
    nums = [l.level for l in levels]
    if len(set(nums)) != len(nums) or any(n < 1 for n in nums):
        raise ValueError("invalid level numbers")
    if any(l.days < 0 or l.charge < 0 for l in levels):
        raise ValueError("invalid level values")
    items = []
    it = _get(doc, "items")
    if not isinstance(it, list):
        raise ValueError("items must be a list")
    for i in it:
        i = _obj(i, "item")
        ld = _get(i, "last_dunned")
        last_dunned = None if ld is None else _date(ld, "last_dunned")
        last_level = _int(_get(i, "last_level"), "last_level")
        if last_level < 0:
            raise ValueError("last_level must not be negative")
        if (last_level == 0) != (last_dunned is None):
            raise ValueError("last_level and last_dunned disagree")
        items.append(OpenItem(
            _str(_get(i, "document"), "document"),
            _date(_get(i, "due_date"), "due_date"),
            _money(_get(i, "amount"), "amount"),
            _money(_get(i, "paid"), "paid"),
            last_level,
            last_dunned,
            _bool(_get(i, "blocked"), "blocked"),
        ))
    interval = _int(_get(doc, "interval_days"), "interval_days")
    if interval < 0:
        raise ValueError("interval_days must not be negative")
    return DunningRun(
        _str(_get(doc, "customer"), "customer"),
        _str(_get(doc, "tax_id"), "tax_id"),
        _date(_get(doc, "run_date"), "run_date"),
        interval,
        _money(_get(doc, "min_amount"), "min_amount"),
        levels,
        items,
    )


def _mask(tax_id: str) -> str:
    if len(tax_id) <= 4:
        return "****"
    return "****" + tax_id[-4:]


def dunning_run(text: str) -> str:
    """`text` is one JSON document with the fields of `DunningRun`. Return one JSON document with the
    fields of `DunningNotice`. `tax_id` is a secret: never write it out in full."""
    run = _parse(text)
    levels = sorted(run.levels, key=lambda l: l.level)
    charges = {l.level: l.charge for l in levels}

    dunned: list[DunnedItem] = []
    for it in run.items:
        if it.blocked:
            continue
        open_amt = it.amount - it.paid
        if open_amt < run.min_amount:
            continue
        overdue = (run.run_date - it.due_date).days
        reached = 0
        for l in levels:
            if overdue >= l.days:
                reached = l.level
        if reached < 1:
            continue
        if it.last_dunned is not None:
            if (run.run_date - it.last_dunned).days < run.interval_days:
                continue
        new_level = min(reached, it.last_level + 1)
        if new_level < 1:
            continue
        dunned.append(DunnedItem(it.document, it.due_date, overdue, open_amt, new_level))

    dunned.sort(key=lambda d: d.due_date)  # stable

    if dunned:
        level = max(d.level for d in dunned)
        open_total = sum((d.open for d in dunned), Decimal(0))
        charge = charges[level]
    else:
        level = 0
        open_total = Decimal(0)
        charge = Decimal(0)
    total = open_total + charge

    notice = DunningNotice(
        customer=run.customer,
        tax_id=_mask(run.tax_id),
        level=level,
        items=dunned,
        open_total=open_total,
        charge=charge,
        total=total,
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
                "open": _money_out(d.open),
                "level": d.level,
            }
            for d in notice.items
        ],
        "open_total": _money_out(notice.open_total),
        "charge": _money_out(notice.charge),
        "total": _money_out(notice.total),
    }
    return json.dumps(out)
