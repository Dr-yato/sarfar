import json
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal
from typing import Optional
from decimal import localcontext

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


# ---------------------------------------------------------------- helpers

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


def read_decimal(v, places: int = 18) -> Decimal:
    typed(v, str)
    if not re.fullmatch(r"-?(0|[1-9][0-9]*)(\.[0-9]{1,%d}0*)?" % places, v):
        raise ValueError(f"not a decimal with at most {places} places")
    return Decimal(v)


def read_eur(v) -> Decimal:
    fields(v, ("amount", "currency"))
    if type(v["currency"]) is not str or v["currency"] != "EUR":
        raise ValueError("expected an amount in EUR")
    return read_decimal(v["amount"], 2)


def read_date(v) -> date:
    d = date.fromisoformat(typed(v, str))
    if d.isoformat() != v:
        raise ValueError("not YYYY-MM-DD")
    return d


def read_asset(v) -> Asset:
    fields(v, ("asset_id", "cost", "residual", "bought_on", "life_months"),
           ("life_change", "sale"))
    life_change = None
    if v.get("life_change") is not None:
        lc = fields(v["life_change"], ("decided_on", "life_months"))
        life_change = LifeChange(decided_on=read_date(lc["decided_on"]),
                                 life_months=typed(lc["life_months"], int))
    sale = None
    if v.get("sale") is not None:
        s = fields(v["sale"], ("sold_on", "proceeds"))
        sale = Sale(sold_on=read_date(s["sold_on"]), proceeds=read_eur(s["proceeds"]))
    return Asset(asset_id=typed(v["asset_id"], str),
                 cost=read_eur(v["cost"]),
                 residual=read_eur(v["residual"]),
                 bought_on=read_date(v["bought_on"]),
                 life_months=typed(v["life_months"], int),
                 life_change=life_change,
                 sale=sale)


def _clamp(x: int, lo: int, hi: int) -> int:
    return max(lo, min(x, hi))


def _month(d: date) -> int:
    return d.year * 12 + d.month - 1


def _half_up(num: int, den: int) -> int:
    """Nearest integer of num/den, halves up; num >= 0, den > 0."""
    return (2 * num + den) // (2 * den)


def to_cents(x: Decimal) -> int:
    with localcontext() as ctx:
        ctx.prec = len(x.as_tuple().digits) + 10
        return int(x.scaleb(2))


def from_cents(c: int) -> Decimal:
    return Decimal(f"{c}E-2")


@dataclass
class _Model:
    first: int                  # month index of the first month of depreciation
    base: int                   # cents: cost less residual
    life: int                   # months of the (first) life
    sale_at: Optional[int]      # month index of the sale
    change_at: Optional[int]    # month index 1 January of the year the change takes effect
    base2: int                  # cents spread after the change
    life2: int                  # months left of the new life at the change


def _model(a: Asset) -> _Model:
    cost = to_cents(a.cost)
    residual = to_cents(a.residual)
    purchase = _month(a.bought_on)
    first = purchase if a.bought_on.day <= 15 else purchase + 1
    m = _Model(first=first,
               base=cost - residual,
               life=a.life_months,
               sale_at=None if a.sale is None else _month(a.sale.sold_on),
               change_at=None,
               base2=0,
               life2=0)
    lc = a.life_change
    if lc is not None:
        decided = lc.decided_on.year
        if first + lc.life_months <= decided * 12:
            raise ValueError("the new useful life has run out before the change takes effect")
        if decided == a.bought_on.year:
            m.life = lc.life_months
        else:
            s = decided * 12
            k1 = _clamp(s - first, 0, m.life)
            bv = cost - _half_up(m.base * k1, m.life)
            m.change_at = s
            m.base2 = bv - residual
            m.life2 = first + lc.life_months - s
    return m


def _accum(m: _Model, t: int) -> int:
    """Accumulated depreciation in cents for all months before month index t."""
    if m.sale_at is not None and t > m.sale_at:
        t = m.sale_at
    if m.change_at is not None and t > m.change_at:
        k1 = _clamp(m.change_at - m.first, 0, m.life)
        k2 = _clamp(t - m.change_at, 0, m.life2)
        return _half_up(m.base * k1, m.life) + _half_up(m.base2 * k2, m.life2)
    k = _clamp(t - m.first, 0, m.life)
    return _half_up(m.base * k, m.life)


# ---------------------------------------------------------------- required functions

def read_request(text: str) -> ScheduleRequest:
    """Read the JSON document. Raise ValueError for bad data."""
    doc = fields(json.loads(text, object_pairs_hook=unique, parse_float=Decimal),
                 ("for_year", "assets"))
    year = typed(doc["for_year"], int)
    assets = [read_asset(v) for v in typed(doc["assets"], list)]
    return ScheduleRequest(for_year=year, assets=assets)


def compute(request: ScheduleRequest) -> Schedule:
    """The schedule of the year. Raise ValueError when the request must be refused."""
    year = request.for_year
    start = year * 12
    end = start + 12
    first_day = date(year, 1, 1)
    last_day = date(year, 12, 31)
    rows: list[Row] = []
    totals = [0, 0, 0, 0, 0]
    for a in request.assets:
        m = _model(a)
        if a.bought_on > last_day:
            continue
        if a.sale is not None and a.sale.sold_on < first_day:
            continue
        cost = to_cents(a.cost)
        bought_in = a.bought_on.year == year
        sold_in = a.sale is not None and a.sale.sold_on.year == year
        opening = 0 if bought_in else cost - _accum(m, start)
        addition = cost if bought_in else 0
        depreciation = _accum(m, end) - _accum(m, start)
        disposal = (cost - _accum(m, m.sale_at)) if sold_in else 0
        closing = opening + addition - depreciation - disposal
        gain = (to_cents(a.sale.proceeds) - disposal) if sold_in else None
        rows.append(Row(asset_id=a.asset_id,
                        opening=from_cents(opening),
                        addition=from_cents(addition),
                        depreciation=from_cents(depreciation),
                        disposal=from_cents(disposal),
                        closing=from_cents(closing),
                        gain_or_loss=None if gain is None else from_cents(gain)))
        for i, v in enumerate((opening, addition, depreciation, disposal, closing)):
            totals[i] += v
    return Schedule(rows=rows,
                    opening=from_cents(totals[0]),
                    addition=from_cents(totals[1]),
                    depreciation=from_cents(totals[2]),
                    disposal=from_cents(totals[3]),
                    closing=from_cents(totals[4]))


def write_result(result: Schedule) -> str:
    """The result as one JSON document with the fields of `Schedule`."""

    def eur(d: Decimal) -> dict:
        c = to_cents(d)
        sign = "-" if c < 0 else ""
        c = abs(c)
        return {"amount": f"{sign}{c // 100}.{c % 100:02d}", "currency": "EUR"}

    def row(r: Row) -> dict:
        return {
            "asset_id": r.asset_id,
            "opening": eur(r.opening),
            "addition": eur(r.addition),
            "depreciation": eur(r.depreciation),
            "disposal": eur(r.disposal),
            "closing": eur(r.closing),
            "gain_or_loss": None if r.gain_or_loss is None else eur(r.gain_or_loss),
        }

    return json.dumps({
        "rows": [row(r) for r in result.rows],
        "opening": eur(result.opening),
        "addition": eur(result.addition),
        "depreciation": eur(result.depreciation),
        "disposal": eur(result.disposal),
        "closing": eur(result.closing),
    })


def asset_schedule(text: str) -> str:
    """`text` is one JSON document with the fields of `ScheduleRequest`. Return one JSON document with the
    fields of `Schedule`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
