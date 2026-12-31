import json
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext
from typing import Optional

# How the JSON documents write values:
#   an amount of money (`Decimal` below, always EUR) is an object {"amount": "12.50", "currency": "EUR"}
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3
#   a value that may be absent (`Optional`) is null; in a document that comes in it may also be left out


class CheckFailed(Exception):
    """The result breaks a rule: the program is wrong, not the request."""


@dataclass
class LifeChange:
    decided_on: date
    life_months: int         # the new useful life

    def __post_init__(self):
        if not self.life_months > 0:
            raise ValueError("the new useful life must be at least one month")


@dataclass
class Sale:
    sold_on: date
    proceeds: Decimal        # EUR

    def __post_init__(self):
        if not self.proceeds >= 0:
            raise ValueError("the proceeds must not be negative")


@dataclass
class Asset:
    asset_id: str
    cost: Decimal            # EUR
    residual: Decimal        # EUR
    bought_on: date
    life_months: int         # the useful life at the purchase
    life_change: Optional[LifeChange]
    sale: Optional[Sale]

    def __post_init__(self):
        if not self.cost > 0:
            raise ValueError("the cost must be above zero")
        if not (self.residual >= 0 and self.residual <= self.cost):
            raise ValueError("the residual value must be from zero to the cost")
        if not self.life_months > 0:
            raise ValueError("the useful life must be at least one month")
        if not dates_in_order(self.bought_on, self.life_change, self.sale):
            raise ValueError("the dates of the asset are not in order")


@dataclass
class ScheduleRequest:       # the document that comes in
    for_year: int            # the calendar year of the schedule
    assets: list[Asset]


@dataclass
class Row:
    asset_id: str
    opening: Decimal         # EUR
    addition: Decimal        # EUR
    depreciation: Decimal    # EUR
    disposal: Decimal        # EUR
    closing: Decimal         # EUR
    gain_or_loss: Optional[Decimal]  # EUR; None when the asset was not sold in the year


@dataclass
class Schedule:              # the document to return
    rows: list[Row]          # in the order of the request
    opening: Decimal         # EUR, the totals of the five columns
    addition: Decimal        # EUR
    depreciation: Decimal    # EUR
    disposal: Decimal        # EUR
    closing: Decimal         # EUR


def dates_in_order(bought_on: date, life_change: Optional[LifeChange], sale: Optional[Sale]) -> bool:
    """Bought first; the change of life not after the sale."""
    dates = [bought_on]
    if life_change is not None:
        dates.append(life_change.decided_on)
    if sale is not None:
        dates.append(sale.sold_on)
    return dates == sorted(dates)


def assets_are_different(assets: list[Asset]) -> bool:
    return len({a.asset_id for a in assets}) == len(assets)


def rows_follow_request(rows: list[Row], assets: list[Asset]) -> bool:
    """Every row is an asset of the request, none is there twice, and the order is that of the request."""
    ids = [r.asset_id for r in rows]
    return ids == [a.asset_id for a in assets if a.asset_id in ids]


def values_in_range(rows: list[Row], assets: list[Asset]) -> bool:
    """No asset is on the books above its cost, or below its residual value unless it is gone."""
    by_id = {a.asset_id: a for a in assets}
    return all(r.opening + r.addition <= by_id[r.asset_id].cost
               and (r.closing == 0 or r.closing >= by_id[r.asset_id].residual) for r in rows)


def totals_add_up(schedule: Schedule) -> bool:
    return all(getattr(schedule, column) == sum(getattr(r, column) for r in schedule.rows)
               for column in ("opening", "addition", "depreciation", "disposal", "closing"))


def check_request(request: ScheduleRequest) -> None:
    if not (request.for_year >= 1900 and request.for_year <= 2200):
        raise ValueError("the year must be from 1900 to 2200")
    if not assets_are_different(request.assets):
        raise ValueError("an asset is there twice")


def check_result(request: ScheduleRequest, result: Schedule) -> None:
    rows = result.rows
    if not rows_follow_request(rows, request.assets):
        raise CheckFailed("the rows are not assets of the request in their order")
    if not all(r.opening >= 0 and r.addition >= 0 and r.depreciation >= 0 and r.disposal >= 0 and r.closing >= 0 for r in rows):
        raise CheckFailed("a column is negative")
    if not all(r.opening + r.addition - r.depreciation - r.disposal == r.closing for r in rows):
        raise CheckFailed("a row does not add up")
    if not values_in_range(rows, request.assets):
        raise CheckFailed("a book value is above the cost or below the residual value")
    if not all(r.disposal == 0 or r.gain_or_loss is not None for r in rows):
        raise CheckFailed("a disposal has no gain or loss")
    if not all(r.closing == 0 or r.gain_or_loss is None for r in rows):
        raise CheckFailed("an asset that was sold is still on the books")
    if not totals_add_up(result):
        raise CheckFailed("the totals do not add up")


CENT = Decimal("0.01")


def unique(pairs):
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("a key is written twice")
    return d


def fields(v, required, optional=()):
    if type(v) is not dict:
        raise ValueError("expected an object")
    for k in v:
        if k not in required and k not in optional:
            raise ValueError(f"unknown field {k}")
    for k in required:
        if k not in v:
            raise ValueError(f"missing field {k}")
    return v


def typed(v, kind):
    if type(v) is not kind:
        raise ValueError(f"expected {kind.__name__}")
    return v


def read_decimal(v, places=2):
    if not re.fullmatch(r"-?(0|[1-9][0-9]*)(\.[0-9]{1,%d}0*)?" % places, typed(v, str)):
        raise ValueError("not a decimal with at most %d places" % places)
    return Decimal(v)


def read_eur(v):
    fields(v, ("amount", "currency"))
    if typed(v["currency"], str) != "EUR":
        raise ValueError("expected an amount in EUR")
    return read_decimal(v["amount"], 2)


def read_date(v):
    d = date.fromisoformat(typed(v, str))
    if d.isoformat() != v:
        raise ValueError("not YYYY-MM-DD")
    return d


def read_change(v):
    fields(v, ("decided_on", "life_months"))
    return LifeChange(read_date(v["decided_on"]), typed(v["life_months"], int))


def read_sale(v):
    fields(v, ("sold_on", "proceeds"))
    return Sale(read_date(v["sold_on"]), read_eur(v["proceeds"]))


def read_asset(v):
    fields(v, ("asset_id", "cost", "residual", "bought_on", "life_months"), ("life_change", "sale"))
    lc = v.get("life_change")
    sl = v.get("sale")
    return Asset(
        typed(v["asset_id"], str),
        read_eur(v["cost"]),
        read_eur(v["residual"]),
        read_date(v["bought_on"]),
        typed(v["life_months"], int),
        None if lc is None else read_change(lc),
        None if sl is None else read_sale(sl),
    )


def read_request(text: str) -> ScheduleRequest:
    """Read the JSON document. Raise ValueError for bad data."""
    doc = fields(json.loads(text, object_pairs_hook=unique, parse_float=Decimal), ("for_year", "assets"))
    year = typed(doc["for_year"], int)
    assets = [read_asset(a) for a in typed(doc["assets"], list)]
    return ScheduleRequest(year, assets)


def _first_month(a: Asset) -> int:
    d = a.bought_on
    idx = d.year * 12 + d.month - 1
    return idx if d.day <= 15 else idx + 1


def _round(x: Decimal) -> Decimal:
    return x.quantize(CENT, rounding=ROUND_HALF_UP)


def _book(a: Asset, year: int, end: int) -> Decimal:
    """Book value after the depreciation of all months up to month index `end`,
    with a change of life applied when decided in `year` or earlier."""
    first = _first_month(a)
    k_t = max(0, end - first + 1)
    d = a.cost - a.residual
    ch = a.life_change
    if ch is not None and ch.decided_on.year > year:
        ch = None
    if ch is None or ch.decided_on.year == a.bought_on.year:
        life = a.life_months if ch is None else ch.life_months
        acc = _round(d * min(k_t, life) / life)
        return a.cost - acc
    c = ch.decided_on.year
    k0 = max(0, (c - 1) * 12 + 11 - first + 1)
    old = a.life_months
    acc0 = _round(d * min(k0, old) / old)
    b = a.cost - acc0
    n = ch.life_months
    rem = n - k0
    extra = max(0, min(k_t, n) - k0)
    acc1 = _round((b - a.residual) * extra / rem)
    return b - acc1


def _validate(a: Asset) -> None:
    ch = a.life_change
    if ch is not None and ch.decided_on.year != a.bought_on.year:
        c = ch.decided_on.year
        k0 = max(0, (c - 1) * 12 + 11 - _first_month(a) + 1)
        if ch.life_months - k0 <= 0:
            raise ValueError("the new useful life has already run out")


def compute(request: ScheduleRequest) -> Schedule:
    """The schedule of the year. Raise ValueError when the request must be refused."""
    with localcontext() as ctx:
        ctx.prec = 60
        y = request.for_year
        for a in request.assets:
            _validate(a)
        rows = []
        zero = Decimal(0)
        for a in request.assets:
            if a.bought_on.year > y:
                continue
            if a.sale is not None and a.sale.sold_on < date(y, 1, 1):
                continue
            if a.bought_on.year < y:
                opening = _book(a, y - 1, y * 12 - 1)
                addition = zero
            else:
                opening = zero
                addition = a.cost
            if a.sale is not None and a.sale.sold_on.year == y:
                s = a.sale.sold_on
                end = s.year * 12 + s.month - 1 - 1
                disposal = _book(a, y, end)
                closing = zero
                gain = a.sale.proceeds - disposal
            else:
                disposal = zero
                closing = _book(a, y, y * 12 + 11)
                gain = None
            dep = opening + addition - disposal - closing
            rows.append(Row(a.asset_id, opening, addition, dep, disposal, closing, gain))
        tot = {c: sum((getattr(r, c) for r in rows), Decimal(0))
               for c in ("opening", "addition", "depreciation", "disposal", "closing")}
        return Schedule(rows, **tot)


def _eur(d: Decimal) -> dict:
    return {"amount": str(d.quantize(CENT) + 0), "currency": "EUR"}


def write_result(result: Schedule) -> str:
    """The result as one JSON document with the fields of `Schedule`."""
    cols = ("opening", "addition", "depreciation", "disposal", "closing")
    rows = []
    for r in result.rows:
        o = {"asset_id": r.asset_id}
        for c in cols:
            o[c] = _eur(getattr(r, c))
        o["gain_or_loss"] = None if r.gain_or_loss is None else _eur(r.gain_or_loss)
        rows.append(o)
    out = {"rows": rows}
    for c in cols:
        out[c] = _eur(getattr(result, c))
    return json.dumps(out)


def asset_schedule(text: str) -> str:
    """`text` is one JSON document with the fields of `ScheduleRequest`. Return one JSON document with the
    fields of `Schedule`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
