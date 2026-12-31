import json
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP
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
ZERO = Decimal("0.00")
NUMBER = re.compile(r"-?(0|[1-9][0-9]*)(\.[0-9]+)?")
DAY = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")


def once(pairs):
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("a field is written twice")
    return d


def fields(v, names, optional=()):
    """The values of an object in the order of `names`, then of `optional` (None when left out)."""
    if not isinstance(v, dict):
        raise ValueError("expected an object")
    if set(v) - set(names) - set(optional):
        raise ValueError("unknown field")
    if set(names) - set(v):
        raise ValueError("missing field")
    return [v[n] for n in names] + [v.get(n) for n in optional]


def text_of(v):
    if not isinstance(v, str):
        raise ValueError("expected a text")
    return v


def whole(v):
    if type(v) is not int:
        raise ValueError("expected a whole number")
    return v


def number(v):
    if not isinstance(v, str) or not NUMBER.fullmatch(v):
        raise ValueError("expected a decimal number as a string")
    return Decimal(v)


def eur(v):
    amount, currency = fields(v, ["amount", "currency"])
    if currency != "EUR":
        raise ValueError("not EUR")
    d = number(amount)
    if d != d.quantize(CENT):
        raise ValueError("finer than a cent")
    return d.quantize(CENT)


def day(v):
    if not isinstance(v, str) or not DAY.fullmatch(v):
        raise ValueError("expected a date")
    return date.fromisoformat(v)


def listing(v, read):
    if not isinstance(v, list):
        raise ValueError("expected a list")
    return [read(x) for x in v]


def commercial(d):
    return d.quantize(CENT, rounding=ROUND_HALF_UP)


def money_out(d):
    return {"amount": str(d.quantize(CENT)), "currency": "EUR"}


def read_request(text: str) -> ScheduleRequest:
    """Read the JSON document. Raise ValueError for bad data."""
    def change(v):
        decided, months = fields(v, ["decided_on", "life_months"])
        return LifeChange(day(decided), whole(months))

    def sale(v):
        on, proceeds = fields(v, ["sold_on", "proceeds"])
        return Sale(day(on), eur(proceeds))

    def asset(v):
        n, cost, residual, bought, months, changed, sold = fields(
            v, ["asset_id", "cost", "residual", "bought_on", "life_months"], ["life_change", "sale"])
        return Asset(text_of(n), eur(cost), eur(residual), day(bought), whole(months),
                     None if changed is None else change(changed), None if sold is None else sale(sold))

    year, assets = fields(json.loads(text, object_pairs_hook=once), ["for_year", "assets"])
    return ScheduleRequest(whole(year), listing(assets, asset))


def compute(request: ScheduleRequest) -> Schedule:
    """The schedule of the year. Raise ValueError when the request must be refused for a reason that no check
    above covers."""
    def index(year, month):          # months counted from the year 0
        return year * 12 + month - 1

    rows = []
    for a in request.assets:
        first = index(a.bought_on.year, a.bought_on.month) + (0 if a.bought_on.day <= 15 else 1)
        change = a.life_change
        before = 0                   # months gone by when the change takes effect
        if change is not None:
            before = max(0, index(change.decided_on.year, 1) - first)
            if change.life_months <= before:
                raise ValueError("the new useful life has already run out")

        def spread(amount, months, life):
            return commercial(amount * min(max(months, 0), life) / life)

        def accumulated(end, year):
            """Up to but not including the month `end`, by the plan known in `year`."""
            base = a.cost - a.residual
            if change is None or year < change.decided_on.year:
                return spread(base, end - first, a.life_months)
            so_far = spread(base, before, a.life_months)
            return so_far + spread(base - so_far, end - first - before, change.life_months - before)

        year = request.for_year
        if a.bought_on.year > year or (a.sale is not None and a.sale.sold_on.year < year):
            continue
        new = a.bought_on.year == year
        at_start = accumulated(index(year, 1), year)
        if new:
            at_start = ZERO
        sold = a.sale is not None and a.sale.sold_on.year == year
        end = index(year, a.sale.sold_on.month) if sold else index(year + 1, 1)
        at_end = accumulated(end, year)
        left = a.cost - at_end
        rows.append(Row(a.asset_id, ZERO if new else a.cost - at_start, a.cost if new else ZERO, at_end - at_start,
                        left if sold else ZERO, ZERO if sold else left, a.sale.proceeds - left if sold else None))
    return Schedule(rows, *(sum((getattr(r, c) for r in rows), ZERO)
                            for c in ("opening", "addition", "depreciation", "disposal", "closing")))


def write_result(result: Schedule) -> str:
    """The result as one JSON document with the fields of `Schedule`."""
    columns = ("opening", "addition", "depreciation", "disposal", "closing")
    return json.dumps({"rows": [{"asset_id": r.asset_id, **{c: money_out(getattr(r, c)) for c in columns},
                                 "gain_or_loss": None if r.gain_or_loss is None else money_out(r.gain_or_loss)} for r in result.rows],
                       **{c: money_out(getattr(result, c)) for c in columns}})


def asset_schedule(text: str) -> str:
    """`text` is one JSON document with the fields of `ScheduleRequest`. Return one JSON document with the
    fields of `Schedule`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
