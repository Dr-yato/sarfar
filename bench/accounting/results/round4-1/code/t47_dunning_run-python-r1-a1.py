import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, InvalidOperation
from typing import Optional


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
            raise ValueError("duplicate key " + str(k))
        d[k] = v
    return d


def _obj(v, what):
    if not isinstance(v, dict):
        raise ValueError(what + " must be an object")
    return v


def _get(d, k):
    if k not in d:
        raise ValueError("missing " + k)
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


def _money(v, what):
    d = _obj(v, what)
    if _get(d, "currency") != "EUR":
        raise ValueError(what + " must be in EUR")
    s = _str(_get(d, "amount"), what)
    try:
        a = Decimal(s)
    except InvalidOperation:
        raise ValueError(what + " is not a number")
    if not a.is_finite():
        raise ValueError(what + " is not finite")
    if a.as_tuple().exponent < -2:
        raise ValueError(what + " has more than 2 decimals")
    return a


def _money_out(a: Decimal) -> dict:
    return {"amount": str(a.quantize(_CENT)), "currency": "EUR"}


def _parse(text: str) -> DunningRun:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dups)
    except json.JSONDecodeError as e:
        raise ValueError(str(e))
    d = _obj(doc, "document")
    levels_raw = _get(d, "levels")
    items_raw = _get(d, "items")
    if not isinstance(levels_raw, list) or not isinstance(items_raw, list):
        raise ValueError("levels and items must be lists")
    levels = []
    for i, l in enumerate(levels_raw):
        lo = _obj(l, "level")
        levels.append(DunningLevel(
            _int(_get(lo, "level"), "level"),
            _int(_get(lo, "days"), "days"),
            _money(_get(lo, "charge"), "charge"),
        ))
    for i, l in enumerate(levels):
        if l.level != i + 1:
            raise ValueError("levels must be numbered 1, 2, 3 in order")
        if l.charge < 0:
            raise ValueError("negative charge")
        if i > 0 and l.days < levels[i - 1].days:
            raise ValueError("level days must not decrease")
    items = []
    for it in items_raw:
        o = _obj(it, "item")
        ld = _get(o, "last_dunned")
        items.append(OpenItem(
            _str(_get(o, "document"), "document"),
            _date(_get(o, "due_date"), "due_date"),
            _money(_get(o, "amount"), "amount"),
            _money(_get(o, "paid"), "paid"),
            _int(_get(o, "last_level"), "last_level"),
            None if ld is None else _date(ld, "last_dunned"),
            _bool(_get(o, "blocked"), "blocked"),
        ))
        if items[-1].last_level < 0:
            raise ValueError("negative last_level")
    interval = _int(_get(d, "interval_days"), "interval_days")
    if interval < 0:
        raise ValueError("negative interval")
    return DunningRun(
        _str(_get(d, "customer"), "customer"),
        _str(_get(d, "tax_id"), "tax_id"),
        _date(_get(d, "run_date"), "run_date"),
        interval,
        _money(_get(d, "min_amount"), "min_amount"),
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
    dunned: list[DunnedItem] = []
    for it in run.items:
        if it.blocked:
            continue
        open_amt = it.amount - it.paid
        if open_amt < run.min_amount:
            continue
        if it.last_dunned is not None:
            if (run.run_date - it.last_dunned).days < run.interval_days:
                continue
        overdue = (run.run_date - it.due_date).days
        reached = 0
        for lv in run.levels:
            if overdue >= lv.days:
                reached = lv.level
        if reached < 1:
            continue
        new_level = min(reached, it.last_level + 1)
        new_level = max(new_level, min(it.last_level, len(run.levels)))
        if new_level < 1:
            continue
        dunned.append(DunnedItem(it.document, it.due_date, overdue, open_amt, new_level))

    dunned.sort(key=lambda x: x.due_date)  # stable

    if dunned:
        level = max(x.level for x in dunned)
        charge = run.levels[level - 1].charge
        open_total = sum((x.open for x in dunned), Decimal(0))
    else:
        level = 0
        charge = Decimal(0)
        open_total = Decimal(0)
    total = open_total + charge

    out = {
        "customer": run.customer,
        "tax_id": _mask(run.tax_id),
        "level": level,
        "items": [
            {
                "document": x.document,
                "due_date": x.due_date.isoformat(),
                "days_overdue": x.days_overdue,
                "open": _money_out(x.open),
                "level": x.level,
            }
            for x in dunned
        ],
        "open_total": _money_out(open_total),
        "charge": _money_out(charge),
        "total": _money_out(total),
    }
    return json.dumps(out)
