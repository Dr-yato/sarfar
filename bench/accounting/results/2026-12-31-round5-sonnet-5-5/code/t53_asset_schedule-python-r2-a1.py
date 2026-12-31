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


def _unique(pairs):
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("a key is written twice")
    return d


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


def _read_decimal(v, places):
    if not re.fullmatch(r"-?(0|[1-9][0-9]*)(\.[0-9]{1,%d}0*)?" % places, _typed(v, str)):
        raise ValueError("not a decimal with allowed places")
    return Decimal(v)


def _read_eur(v):
    _fields(v, ("amount", "currency"))
    if v["currency"] != "EUR":
        raise ValueError("expected an amount in EUR")
    return _read_decimal(v["amount"], 2)


def _read_date(v):
    d = date.fromisoformat(_typed(v, str))
    if d.isoformat() != v:
        raise ValueError("not YYYY-MM-DD")
    return d


def _read_asset(v) -> Asset:
    _fields(v, ("asset_id", "cost", "residual", "bought_on", "life_months"), ("life_change", "sale"))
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
    doc = _fields(json.loads(text, object_pairs_hook=_unique, parse_float=Decimal),
                  ("for_year", "assets"))
    year = _typed(doc["for_year"], int)
    assets = [_read_asset(a) for a in _typed(doc["assets"], list)]
    return ScheduleRequest(year, assets)


def _rnd(x: Decimal) -> Decimal:
    return x.quantize(CENT, rounding=ROUND_HALF_UP)


def _elapsed(upto: int, start: int) -> int:
    return max(0, upto - start + 1)


def _first_month(a: Asset) -> int:
    return a.bought_on.year * 12 + a.bought_on.month - 1 + (1 if a.bought_on.day > 15 else 0)


def _book(a: Asset, upto: int) -> Decimal:
    """Book value after depreciating the months up to and including month index `upto`."""
    first = _first_month(a)
    base = a.cost - a.residual
    ch = a.life_change
    if ch is not None and ch.decided_on.year == a.bought_on.year:
        life = ch.life_months
        n = min(life, _elapsed(upto, first))
        return a.cost - _rnd(base * n / life)
    life = a.life_months
    if ch is None or upto < ch.decided_on.year * 12:
        n = min(life, _elapsed(upto, first))
        return a.cost - _rnd(base * n / life)
    cidx = ch.decided_on.year * 12
    e0 = _elapsed(cidx - 1, first)
    n0 = min(life, e0)
    bv0 = a.cost - _rnd(base * n0 / life)
    rem = ch.life_months - e0
    m = min(rem, max(0, _elapsed(upto, first) - e0))
    return bv0 - _rnd((bv0 - a.residual) * m / rem)


def _validate_change(a: Asset) -> None:
    ch = a.life_change
    if ch is None:
        return
    if ch.decided_on.year == a.bought_on.year:
        return
    e0 = _elapsed(ch.decided_on.year * 12 - 1, _first_month(a))
    if ch.life_months - e0 <= 0:
        raise ValueError("the new useful life has already run out")


def compute(request: ScheduleRequest) -> Schedule:
    """The schedule of the year. Raise ValueError when the request must be refused."""
    year = request.for_year
    with localcontext() as ctx:
        ctx.prec = 60
        for a in request.assets:
            _validate_change(a)
        rows = []
        zero = Decimal(0)
        for a in request.assets:
            if a.bought_on.year > year:
                continue
            if a.sale is not None and a.sale.sold_on.year < year:
                continue
            bought_now = a.bought_on.year == year
            opening = zero if bought_now else _book(a, year * 12 - 1)
            addition = a.cost if bought_now else zero
            if a.sale is not None and a.sale.sold_on.year == year:
                s = a.sale.sold_on
                disposal = _book(a, s.year * 12 + s.month - 2)
                closing = zero
                gain = a.sale.proceeds - disposal
            else:
                disposal = zero
                closing = _book(a, year * 12 + 11)
                gain = None
            dep = opening + addition - disposal - closing
            rows.append(Row(a.asset_id, opening, addition, dep, disposal, closing, gain))
        tot = lambda c: sum((getattr(r, c) for r in rows), Decimal(0))
        return Schedule(rows, tot("opening"), tot("addition"), tot("depreciation"),
                        tot("disposal"), tot("closing"))


def _eur(d: Decimal) -> dict:
    return {"amount": str(d.quantize(CENT) + 0), "currency": "EUR"}


def write_result(result: Schedule) -> str:
    """The result as one JSON document with the fields of `Schedule`."""
    rows = []
    for r in result.rows:
        rows.append({
            "asset_id": r.asset_id,
            "opening": _eur(r.opening),
            "addition": _eur(r.addition),
            "depreciation": _eur(r.depreciation),
            "disposal": _eur(r.disposal),
            "closing": _eur(r.closing),
            "gain_or_loss": None if r.gain_or_loss is None else _eur(r.gain_or_loss),
        })
    return json.dumps({
        "rows": rows,
        "opening": _eur(result.opening),
        "addition": _eur(result.addition),
        "depreciation": _eur(result.depreciation),
        "disposal": _eur(result.disposal),
        "closing": _eur(result.closing),
    })


def asset_schedule(text: str) -> str:
    """`text` is one JSON document with the fields of `ScheduleRequest`. Return one JSON document with the
    fields of `Schedule`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
