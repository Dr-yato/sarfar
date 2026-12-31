from dataclasses import dataclass
from datetime import date
from decimal import Decimal
from typing import Optional

import json
import re
from decimal import ROUND_HALF_UP, localcontext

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


# ---------------------------------------------------------------------------
# Reading helpers
# ---------------------------------------------------------------------------

CENT = Decimal("0.01")
ZERO = Decimal("0.00")


def unique(pairs):              # refuses a key written twice
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("a key is written twice")
    return d


def fields(v, required, optional=()):      # an object with these keys and no others
    if type(v) is not dict:
        raise ValueError(f"expected an object, found {v!r}")
    for k in v:
        if k not in required and k not in optional:
            raise ValueError(f"unknown field {k}")
    for k in required:
        if k not in v:
            raise ValueError(f"missing field {k}")
    return v


def typed(v, kind):             # `type` and not `isinstance`
    if type(v) is not kind:
        raise ValueError(f"expected {kind.__name__}, found {v!r}")
    return v


def read_decimal(v, places=18):  # a string such as "19.99"; a JSON number is refused
    if not re.fullmatch(r"-?(0|[1-9][0-9]*)(\.[0-9]{1,%d}0*)?" % places, typed(v, str)):
        raise ValueError(f"not a decimal with at most {places} places: {v}")
    return Decimal(v)


def read_eur(v):                 # {"amount": "19.99", "currency": "EUR"}
    fields(v, ("amount", "currency"))
    if v["currency"] != "EUR":
        raise ValueError("expected an amount in EUR")
    return read_decimal(v["amount"], 2)


def read_date(v):                # exactly YYYY-MM-DD
    d = date.fromisoformat(typed(v, str))
    if d.isoformat() != v:
        raise ValueError(f"not YYYY-MM-DD: {v}")
    return d


def read_life_change(v) -> LifeChange:
    fields(v, ("decided_on", "life_months"))
    return LifeChange(decided_on=read_date(v["decided_on"]),
                      life_months=typed(v["life_months"], int))


def read_sale(v) -> Sale:
    fields(v, ("sold_on", "proceeds"))
    return Sale(sold_on=read_date(v["sold_on"]), proceeds=read_eur(v["proceeds"]))


def read_asset(v) -> Asset:
    fields(v, ("asset_id", "cost", "residual", "bought_on", "life_months"), ("life_change", "sale"))
    change = v.get("life_change")
    sale = v.get("sale")
    return Asset(
        asset_id=typed(v["asset_id"], str),
        cost=read_eur(v["cost"]),
        residual=read_eur(v["residual"]),
        bought_on=read_date(v["bought_on"]),
        life_months=typed(v["life_months"], int),
        life_change=None if change is None else read_life_change(change),
        sale=None if sale is None else read_sale(sale),
    )


# ---------------------------------------------------------------------------
# Depreciation model
# ---------------------------------------------------------------------------

def _month_index(d: date) -> int:
    return d.year * 12 + d.month - 1


def _straight(base: Decimal, months: int, n: int) -> Decimal:
    """Accumulated straight-line depreciation after n months of a life of `months`, rounded once."""
    if n <= 0:
        return ZERO
    n = min(n, months)
    return (base * n / months).quantize(CENT, rounding=ROUND_HALF_UP)


@dataclass
class _Plan:
    first: int                  # month index of the first depreciation month
    life: int                   # the life used until the restart (or throughout)
    base: Decimal               # cost less residual used until the restart
    restart: Optional[int]      # month index of 1 January of the change year, or None
    prior: Decimal              # accumulated before the restart
    base2: Decimal              # base for the new life after the restart
    remaining: int              # months of the new life left from the restart


def _plan(a: Asset) -> _Plan:
    pm = _month_index(a.bought_on)
    first = pm + (0 if a.bought_on.day <= 15 else 1)
    base = a.cost - a.residual
    lc = a.life_change
    if lc is None:
        return _Plan(first, a.life_months, base, None, ZERO, ZERO, 0)
    if lc.decided_on.year == a.bought_on.year:
        return _Plan(first, lc.life_months, base, None, ZERO, ZERO, 0)
    restart = lc.decided_on.year * 12
    last_new = first + lc.life_months - 1
    if last_new < restart:
        raise ValueError("the new useful life has already run out before the change takes effect")
    prior = _straight(base, a.life_months, restart - first)
    return _Plan(first, a.life_months, base, restart, prior, base - prior,
                 last_new - restart + 1)


def _acc(p: _Plan, e: int) -> Decimal:
    """Accumulated depreciation at the end of the absolute month index e."""
    if e < p.first:
        return ZERO
    if p.restart is None or e < p.restart:
        return _straight(p.base, p.life, e - p.first + 1)
    return p.prior + _straight(p.base2, p.remaining, e - p.restart + 1)


def _row(a: Asset, plan: _Plan, year: int) -> Row:
    start = year * 12
    end = start + 11
    sm = None if a.sale is None else _month_index(a.sale.sold_on)

    def acc(e: int) -> Decimal:
        if sm is not None:
            e = min(e, sm - 1)     # no depreciation in the month of the sale or after
        return _acc(plan, e)

    if _month_index(a.bought_on) >= start:
        opening = ZERO
        addition = a.cost
    else:
        opening = a.cost - acc(start - 1)
        addition = ZERO
    depreciation = acc(end) - acc(start - 1)
    if sm is not None and start <= sm <= end:
        disposal = a.cost - acc(sm - 1)
        gain = a.sale.proceeds - disposal
    else:
        disposal = ZERO
        gain = None
    closing = opening + addition - depreciation - disposal
    return Row(asset_id=a.asset_id, opening=opening, addition=addition,
               depreciation=depreciation, disposal=disposal, closing=closing,
               gain_or_loss=gain)


def _eur(d: Decimal) -> dict:
    return {"amount": str(d.quantize(CENT) + Decimal("0")), "currency": "EUR"}


# ---------------------------------------------------------------------------
# Required functions
# ---------------------------------------------------------------------------

def read_request(text: str) -> ScheduleRequest:
    """Read the JSON document. Raise ValueError for bad data."""
    doc = fields(json.loads(text, object_pairs_hook=unique, parse_float=Decimal),
                 ("for_year", "assets"))
    year = typed(doc["for_year"], int)
    assets = [read_asset(v) for v in typed(doc["assets"], list)]
    return ScheduleRequest(for_year=year, assets=assets)


def compute(request: ScheduleRequest) -> Schedule:
    """The schedule of the year. Raise ValueError when the request must be refused."""
    with localcontext() as ctx:
        ctx.prec = 60
        year = request.for_year
        first_day = date(year, 1, 1)
        last_day = date(year, 12, 31)
        plans = [_plan(a) for a in request.assets]   # refusals apply to every asset
        rows = []
        for a, plan in zip(request.assets, plans):
            if a.bought_on > last_day:
                continue
            if a.sale is not None and a.sale.sold_on < first_day:
                continue
            rows.append(_row(a, plan, year))
        return Schedule(
            rows=rows,
            opening=sum((r.opening for r in rows), ZERO),
            addition=sum((r.addition for r in rows), ZERO),
            depreciation=sum((r.depreciation for r in rows), ZERO),
            disposal=sum((r.disposal for r in rows), ZERO),
            closing=sum((r.closing for r in rows), ZERO),
        )


def write_result(result: Schedule) -> str:
    """The result as one JSON document with the fields of `Schedule`."""
    with localcontext() as ctx:
        ctx.prec = 60
        doc = {
            "rows": [
                {
                    "asset_id": r.asset_id,
                    "opening": _eur(r.opening),
                    "addition": _eur(r.addition),
                    "depreciation": _eur(r.depreciation),
                    "disposal": _eur(r.disposal),
                    "closing": _eur(r.closing),
                    "gain_or_loss": None if r.gain_or_loss is None else _eur(r.gain_or_loss),
                }
                for r in result.rows
            ],
            "opening": _eur(result.opening),
            "addition": _eur(result.addition),
            "depreciation": _eur(result.depreciation),
            "disposal": _eur(result.disposal),
            "closing": _eur(result.closing),
        }
        return json.dumps(doc)


def asset_schedule(text: str) -> str:
    """`text` is one JSON document with the fields of `ScheduleRequest`. Return one JSON document with the
    fields of `Schedule`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
