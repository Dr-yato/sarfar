import json
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP
from typing import Optional

CENT = Decimal("0.01")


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


# ---------------------------------------------------------------- reading

def _unique(pairs):
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("a key is written twice")
    return d


def _bad_constant(name):
    raise ValueError("non-finite number")


def _fields(v, required, optional=()):
    if type(v) is not dict:
        raise ValueError("expected an object")
    for k in v:
        if k not in required and k not in optional:
            raise ValueError(f"unknown field {k}")
    for k in required:
        if k not in v:
            raise ValueError(f"missing field {k}")
    return v


def _typed(v, kind):
    if type(v) is not kind:
        raise ValueError(f"expected {kind.__name__}")
    return v


def _read_decimal(v, places=2):
    if not re.fullmatch(r"-?(0|[1-9][0-9]*)(\.[0-9]{1,%d}0*)?" % places, _typed(v, str)):
        raise ValueError("not a decimal amount")
    return Decimal(v)


def _read_eur(v):
    _fields(v, ("amount", "currency"))
    if _typed(v["currency"], str) != "EUR":
        raise ValueError("expected an amount in EUR")
    return _read_decimal(v["amount"], 2)


def _read_date(v):
    d = date.fromisoformat(_typed(v, str))
    if d.isoformat() != v:
        raise ValueError("not YYYY-MM-DD")
    return d


def _read_asset(v):
    _fields(v, ("asset_id", "cost", "residual", "bought_on", "life_months"),
            ("life_change", "sale"))
    lc = v.get("life_change")
    sl = v.get("sale")
    change = None
    if lc is not None:
        _fields(lc, ("decided_on", "life_months"))
        change = LifeChange(_read_date(lc["decided_on"]), _typed(lc["life_months"], int))
    sale = None
    if sl is not None:
        _fields(sl, ("sold_on", "proceeds"))
        sale = Sale(_read_date(sl["sold_on"]), _read_eur(sl["proceeds"]))
    return Asset(_typed(v["asset_id"], str), _read_eur(v["cost"]), _read_eur(v["residual"]),
                 _read_date(v["bought_on"]), _typed(v["life_months"], int), change, sale)


def read_request(text: str) -> ScheduleRequest:
    """Read the JSON document. Raise ValueError for bad data."""
    doc = json.loads(text, object_pairs_hook=_unique, parse_float=Decimal,
                     parse_constant=_bad_constant)
    _fields(doc, ("for_year", "assets"))
    year = _typed(doc["for_year"], int)
    assets = [_read_asset(a) for a in _typed(doc["assets"], list)]
    return ScheduleRequest(year, assets)


# ------------------------------------------------------------ computation

def _accum(base: Decimal, n: int, life: int) -> Decimal:
    n = max(0, min(n, life))
    return (base * n / life).quantize(CENT, rounding=ROUND_HALF_UP)


def _make_book(a: Asset):
    """Return a function: month index (year*12+month-1) of an end month -> book value."""
    b = a.bought_on
    start = b.year * 12 + b.month - 1 + (0 if b.day <= 15 else 1)
    base = a.cost - a.residual
    life = a.life_months
    ch = a.life_change
    if ch is None:
        return lambda e: a.cost - _accum(base, e - start + 1, life)
    c_year = ch.decided_on.year
    if c_year == b.year:
        life = ch.life_months
        return lambda e: a.cost - _accum(base, e - start + 1, life)
    jan_c = c_year * 12
    elapsed = max(0, (jan_c - 1) - start + 1)
    remaining = ch.life_months - elapsed
    if remaining <= 0:
        raise ValueError("the new useful life has already run out")
    old_life = life
    book_before = a.cost - _accum(base, elapsed, old_life)
    new_base = book_before - a.residual

    def book(e):
        if e < jan_c:
            return a.cost - _accum(base, e - start + 1, old_life)
        return book_before - _accum(new_base, e - jan_c + 1, remaining)

    return book


def compute(request: ScheduleRequest) -> Schedule:
    """The schedule of the year. Raise ValueError when the request must be refused."""
    y = request.for_year
    rows: list[Row] = []
    zero = Decimal("0.00")
    for a in request.assets:
        book = _make_book(a)  # validates the change for every asset
        b = a.bought_on
        if b.year > y:
            continue
        if a.sale is not None and a.sale.sold_on.year < y:
            continue
        if b.year == y:
            opening = zero
            addition = a.cost
            start_val = a.cost
        else:
            opening = book(y * 12 - 1)
            addition = zero
            start_val = opening
        sold_now = a.sale is not None and a.sale.sold_on.year == y
        if sold_now:
            s = a.sale.sold_on
            disposal = book(s.year * 12 + s.month - 2)
            closing = zero
            dep = start_val - disposal
            gain = a.sale.proceeds - disposal
        else:
            closing = book(y * 12 + 11)
            disposal = zero
            dep = start_val - closing
            gain = None
        rows.append(Row(a.asset_id, opening, addition, dep, disposal, closing, gain))

    def tot(col):
        return sum((getattr(r, col) for r in rows), Decimal(0))

    return Schedule(rows, tot("opening"), tot("addition"), tot("depreciation"),
                    tot("disposal"), tot("closing"))


# ---------------------------------------------------------------- writing

def _w(d: Decimal):
    return {"amount": str((d.quantize(CENT) + 0)), "currency": "EUR"}


def write_result(result: Schedule) -> str:
    """The result as one JSON document with the fields of `Schedule`."""
    rows = []
    for r in result.rows:
        rows.append({
            "asset_id": r.asset_id,
            "opening": _w(r.opening),
            "addition": _w(r.addition),
            "depreciation": _w(r.depreciation),
            "disposal": _w(r.disposal),
            "closing": _w(r.closing),
            "gain_or_loss": None if r.gain_or_loss is None else _w(r.gain_or_loss),
        })
    return json.dumps({
        "rows": rows,
        "opening": _w(result.opening),
        "addition": _w(result.addition),
        "depreciation": _w(result.depreciation),
        "disposal": _w(result.disposal),
        "closing": _w(result.closing),
    })


def asset_schedule(text: str) -> str:
    """`text` is one JSON document with the fields of `ScheduleRequest`. Return one JSON document with the
    fields of `Schedule`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
