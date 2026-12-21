import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, InvalidOperation, ROUND_HALF_UP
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
    o = _obj(v, what)
    if o.get("currency") != "EUR":
        raise ValueError(what + " must be in EUR")
    s = _str(_get(o, "amount"), what + ".amount")
    try:
        d = Decimal(s)
    except InvalidOperation:
        raise ValueError(what + " is not a number")
    if not d.is_finite():
        raise ValueError(what + " is not finite")
    return d


def _fmt(d: Decimal) -> str:
    return str(d.quantize(_CENT, rounding=ROUND_HALF_UP))


def _money_out(d: Decimal) -> dict:
    return {"amount": _fmt(d), "currency": "EUR"}


def _parse(text: str) -> DunningRun:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_pairs)
    except json.JSONDecodeError as e:
        raise ValueError("invalid JSON: " + str(e))
    doc = _obj(doc, "document")
    levels_raw = _get(doc, "levels")
    items_raw = _get(doc, "items")
    if not isinstance(levels_raw, list) or not isinstance(items_raw, list):
        raise ValueError("levels and items must be lists")
    levels = []
    for i, l in enumerate(levels_raw):
        l = _obj(l, "level")
        levels.append(DunningLevel(
            level=_int(_get(l, "level"), "level.level"),
            days=_int(_get(l, "days"), "level.days"),
            charge=_money(_get(l, "charge"), "level.charge"),
        ))
    items = []
    for it in items_raw:
        it = _obj(it, "item")
        ld = it.get("last_dunned")
        items.append(OpenItem(
            document=_str(_get(it, "document"), "document"),
            due_date=_date(_get(it, "due_date"), "due_date"),
            amount=_money(_get(it, "amount"), "amount"),
            paid=_money(_get(it, "paid"), "paid"),
            last_level=_int(_get(it, "last_level"), "last_level"),
            last_dunned=None if ld is None else _date(ld, "last_dunned"),
            blocked=_bool(_get(it, "blocked"), "blocked"),
        ))
    return DunningRun(
        customer=_str(_get(doc, "customer"), "customer"),
        tax_id=_str(_get(doc, "tax_id"), "tax_id"),
        run_date=_date(_get(doc, "run_date"), "run_date"),
        interval_days=_int(_get(doc, "interval_days"), "interval_days"),
        min_amount=_money(_get(doc, "min_amount"), "min_amount"),
        levels=levels,
        items=items,
    )


def _compute(run: DunningRun) -> DunningNotice:
    if len(run.tax_id) < 4:
        raise ValueError("tax_id too short")
    masked = "****" + run.tax_id[-4:]

    levels = sorted(run.levels, key=lambda l: l.level)
    seen = set()
    for l in levels:
        if l.level in seen or l.level < 1:
            raise ValueError("invalid levels")
        seen.add(l.level)
    by_level = {l.level: l for l in levels}

    dunned = []
    for it in run.items:
        if it.blocked:
            continue
        if it.last_level < 0:
            raise ValueError("last_level must not be negative")
        open_amt = it.amount - it.paid
        if open_amt < run.min_amount:
            continue
        overdue = (run.run_date - it.due_date).days
        reached = 0
        for l in levels:
            if l.days <= overdue and l.level > reached:
                reached = l.level
        if reached < 1:
            continue
        if it.last_level > 0:
            if it.last_dunned is None:
                raise ValueError("last_dunned missing for a dunned item")
            if (run.run_date - it.last_dunned).days < run.interval_days:
                continue
        new_level = min(reached, it.last_level + 1)
        dunned.append(DunnedItem(it.document, it.due_date, overdue, open_amt, new_level))

    dunned.sort(key=lambda d: d.due_date)  # stable

    if not dunned:
        z = Decimal("0.00")
        return DunningNotice(run.customer, masked, 0, [], z, z, z)

    top = max(d.level for d in dunned)
    charge = by_level[top].charge
    open_total = sum((d.open for d in dunned), Decimal(0))
    return DunningNotice(run.customer, masked, top, dunned, open_total, charge, open_total + charge)


def dunning_run(text: str) -> str:
    """`text` is one JSON document with the fields of `DunningRun`. Return one JSON document with the
    fields of `DunningNotice`. `tax_id` is a secret: never write it out in full."""
    run = _parse(text)
    n = _compute(run)
    out = {
        "customer": n.customer,
        "tax_id": n.tax_id,
        "level": n.level,
        "items": [
            {
                "document": d.document,
                "due_date": d.due_date.isoformat(),
                "days_overdue": d.days_overdue,
                "open": _money_out(d.open),
                "level": d.level,
            }
            for d in n.items
        ],
        "open_total": _money_out(n.open_total),
        "charge": _money_out(n.charge),
        "total": _money_out(n.total),
    }
    return json.dumps(out)
