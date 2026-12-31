import json
import re
from decimal import ROUND_HALF_UP, localcontext
from dataclasses import dataclass
from datetime import date
from decimal import Decimal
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


def read_request(text: str) -> ScheduleRequest:
    """Read the JSON document. Raise ValueError for bad data."""
    try:
        doc = json.loads(text, object_pairs_hook=_unique)
    except RecursionError:
        raise ValueError("the document is nested too deeply")
    doc = _fields(doc, ("for_year", "assets"))
    year = _typed(doc["for_year"], int)
    items = _typed(doc["assets"], list)
    assets = [_read_asset(v) for v in items]
    return ScheduleRequest(for_year=year, assets=assets)


def compute(request: ScheduleRequest) -> Schedule:
    """The schedule of the year. Raise ValueError when the request must be refused."""
    with localcontext() as ctx:
        ctx.prec = 60
        for a in request.assets:
            _check_life_change(a)
        year = request.for_year
        rows = [_row(a, year) for a in request.assets if _owned_in(a, year)]

        def total(column):
            return sum((getattr(r, column) for r in rows), Decimal(0))

        return Schedule(rows=rows,
                        opening=total("opening"),
                        addition=total("addition"),
                        depreciation=total("depreciation"),
                        disposal=total("disposal"),
                        closing=total("closing"))


def write_result(result: Schedule) -> str:
    """The result as one JSON document with the fields of `Schedule`."""
    def money(d):
        return {"amount": str(d.quantize(CENT) + Decimal(0)), "currency": "EUR"}

    rows = []
    for r in result.rows:
        rows.append({
            "asset_id": r.asset_id,
            "opening": money(r.opening),
            "addition": money(r.addition),
            "depreciation": money(r.depreciation),
            "disposal": money(r.disposal),
            "closing": money(r.closing),
            "gain_or_loss": None if r.gain_or_loss is None else money(r.gain_or_loss),
        })
    return json.dumps({
        "rows": rows,
        "opening": money(result.opening),
        "addition": money(result.addition),
        "depreciation": money(result.depreciation),
        "disposal": money(result.disposal),
        "closing": money(result.closing),
    })


def asset_schedule(text: str) -> str:
    """`text` is one JSON document with the fields of `ScheduleRequest`. Return one JSON document with the
    fields of `Schedule`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)


# ---------------------------------------------------------------- helpers

CENT = Decimal("0.01")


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


def _unique(pairs):
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("a key is written twice")
    return d


def _money(v) -> Decimal:
    _fields(v, ("amount", "currency"))
    if _typed(v["currency"], str) != "EUR":
        raise ValueError("expected an amount in EUR")
    s = _typed(v["amount"], str)
    if not re.fullmatch(r"-?(0|[1-9][0-9]*)(\.[0-9]{1,2}0*)?", s):
        raise ValueError("not an amount in whole cents")
    return Decimal(s).quantize(CENT) + Decimal(0)


def _date(v) -> date:
    d = date.fromisoformat(_typed(v, str))
    if d.isoformat() != v:
        raise ValueError("not YYYY-MM-DD")
    return d


def _read_asset(v) -> Asset:
    _fields(v, ("asset_id", "cost", "residual", "bought_on", "life_months"), ("life_change", "sale"))
    life_change = None
    lc_raw = v.get("life_change")
    if lc_raw is not None:
        _fields(lc_raw, ("decided_on", "life_months"))
        life_change = LifeChange(decided_on=_date(lc_raw["decided_on"]),
                                 life_months=_typed(lc_raw["life_months"], int))
    sale = None
    sale_raw = v.get("sale")
    if sale_raw is not None:
        _fields(sale_raw, ("sold_on", "proceeds"))
        sale = Sale(sold_on=_date(sale_raw["sold_on"]), proceeds=_money(sale_raw["proceeds"]))
    return Asset(asset_id=_typed(v["asset_id"], str),
                 cost=_money(v["cost"]),
                 residual=_money(v["residual"]),
                 bought_on=_date(v["bought_on"]),
                 life_months=_typed(v["life_months"], int),
                 life_change=life_change,
                 sale=sale)


def _round_cent(x: Decimal) -> Decimal:
    return x.quantize(CENT, rounding=ROUND_HALF_UP)


def _index(d: date) -> int:
    return d.year * 12 + d.month - 1


def _first_month(a: Asset) -> int:
    i = _index(a.bought_on)
    if a.bought_on.day > 15:
        i += 1
    return i


def _old_life(a: Asset) -> int:
    """The life from the purchase: a change decided in the year of purchase replaces it."""
    lc = a.life_change
    if lc is not None and lc.decided_on.year == a.bought_on.year:
        return lc.life_months
    return a.life_months


def _months_done(a: Asset, through: int, life: int) -> int:
    return max(0, min(life, through - _first_month(a) + 1))


def _accumulated(a: Asset, m: int) -> Decimal:
    """Accumulated depreciation through month index m (inclusive), ignoring the sale."""
    base = a.cost - a.residual
    lc = a.life_change
    if lc is not None and lc.decided_on.year > a.bought_on.year and m >= lc.decided_on.year * 12:
        start = lc.decided_on.year * 12
        kp = _months_done(a, start - 1, a.life_months)
        ap = _round_cent(base * kp / a.life_months)
        b = a.cost - ap - a.residual
        r = lc.life_months - kp
        j = m - start + 1
        return ap + _round_cent(b * min(j, r) / r)
    life = _old_life(a)
    k = _months_done(a, m, life)
    return _round_cent(base * k / life)


def _acc_capped(a: Asset, m: int) -> Decimal:
    """Accumulated depreciation through month m, with no depreciation in the month of a sale or later."""
    if a.sale is not None:
        m = min(m, _index(a.sale.sold_on) - 1)
    return _accumulated(a, m)


def _check_life_change(a: Asset) -> None:
    lc = a.life_change
    if lc is None or lc.decided_on.year <= a.bought_on.year:
        return
    start = lc.decided_on.year * 12
    kp = _months_done(a, start - 1, a.life_months)
    if lc.life_months <= kp:
        raise ValueError("the new useful life has already run out before the change takes effect")


def _owned_in(a: Asset, year: int) -> bool:
    return a.bought_on.year <= year and (a.sale is None or a.sale.sold_on.year >= year)


def _row(a: Asset, year: int) -> Row:
    start = year * 12
    before = start - 1
    end = start + 11
    bought_now = a.bought_on.year == year
    sold_now = a.sale is not None and a.sale.sold_on.year == year

    if bought_now:
        opening = Decimal(0)
        addition = a.cost
        acc_before = Decimal(0)
    else:
        acc_before = _acc_capped(a, before)
        opening = a.cost - acc_before
        addition = Decimal(0)

    depreciation = _acc_capped(a, end) - acc_before

    disposal = Decimal(0)
    gain = None
    if sold_now:
        sale_m = _index(a.sale.sold_on)
        disposal = a.cost - _accumulated(a, sale_m - 1)
        gain = a.sale.proceeds - disposal

    closing = opening + addition - depreciation - disposal
    return Row(asset_id=a.asset_id, opening=opening, addition=addition,
               depreciation=depreciation, disposal=disposal, closing=closing,
               gain_or_loss=gain)
