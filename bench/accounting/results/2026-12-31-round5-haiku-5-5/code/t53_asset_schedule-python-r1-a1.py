import json
import re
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


# ---------- helpers for reading documents ----------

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


def read_decimal(v, places=18):
    if not re.fullmatch(r"-?(0|[1-9][0-9]*)(\.[0-9]{1,%d}0*)?" % places, typed(v, str)):
        raise ValueError(f"not a decimal with at most {places} places")
    return Decimal(v)


def read_eur(v) -> Decimal:
    fields(v, ("amount", "currency"))
    if v["currency"] != "EUR":
        raise ValueError("expected an amount in EUR")
    return read_decimal(v["amount"], 2)


def read_date(v) -> date:
    d = date.fromisoformat(typed(v, str))
    if d.isoformat() != v:
        raise ValueError("not YYYY-MM-DD")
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


# ---------- helpers for the computation (integers of cents) ----------

def _cents(d: Decimal) -> int:
    sign, digits, exp = d.as_tuple()
    coef = int("".join(str(x) for x in digits))
    shift = exp + 2
    if shift >= 0:
        value = coef * 10 ** shift
    else:
        value, rest = divmod(coef, 10 ** (-shift))
        if rest:
            raise ValueError("an amount finer than a cent")
    return -value if sign else value


def _eur(c: int) -> Decimal:
    sign = "-" if c < 0 else ""
    a = abs(c)
    return Decimal(f"{sign}{a // 100}.{a % 100:02d}")


def _month_index(d: date) -> int:
    return d.year * 12 + d.month - 1


def _first_month(bought_on: date) -> int:
    m = _month_index(bought_on)
    return m if bought_on.day <= 15 else m + 1


def _acc(segs, m: int) -> int:
    """Accumulated depreciation in cents through the end of month index m."""
    for start, months, offset, base in reversed(segs):
        if m >= start:
            k = min(m - start + 1, months)
            return offset + (2 * base * k + months) // (2 * months)
    return 0


def _acc_eff(segs, m: int, cap) -> int:
    if cap is not None and m > cap:
        m = cap
    return _acc(segs, m)


def _segments(a: Asset, year: int) -> list:
    """Segments (start month, months, offset in cents, base in cents) of the depreciation."""
    first = _first_month(a.bought_on)
    base = _cents(a.cost) - _cents(a.residual)
    segs = [(first, a.life_months, 0, base)]
    ch = a.life_change
    if ch is None or ch.decided_on.year > year:
        return segs
    if ch.decided_on.year == a.bought_on.year:
        return [(first, ch.life_months, 0, base)]
    change_month = ch.decided_on.year * 12
    before = _acc(segs, change_month - 1)
    left = first + ch.life_months - change_month
    return [(first, a.life_months, 0, base), (change_month, left, before, base - before)]


def _row(a: Asset, year: int):
    segs = _segments(a, year)
    cap = None
    sold_here = False
    if a.sale is not None:
        sale_month = _month_index(a.sale.sold_on)
        cap = sale_month - 1
        sold_here = a.sale.sold_on.year == year
    cost = _cents(a.cost)
    bought_here = a.bought_on.year == year
    acc_start = _acc_eff(segs, year * 12 - 1, cap)
    acc_end = _acc_eff(segs, year * 12 + 11, cap)
    opening = 0 if bought_here else cost - acc_start
    addition = cost if bought_here else 0
    depreciation = acc_end - acc_start
    disposal = 0
    gain = None
    if sold_here:
        disposal = cost - acc_end
        gain = _cents(a.sale.proceeds) - disposal
    closing = opening + addition - depreciation - disposal
    row = Row(
        asset_id=a.asset_id,
        opening=_eur(opening),
        addition=_eur(addition),
        depreciation=_eur(depreciation),
        disposal=_eur(disposal),
        closing=_eur(closing),
        gain_or_loss=None if gain is None else _eur(gain),
    )
    return row, [opening, addition, depreciation, disposal, closing]


def read_request(text: str) -> ScheduleRequest:
    """Read the JSON document. Raise ValueError for bad data."""
    doc = fields(json.loads(text, object_pairs_hook=unique, parse_float=Decimal), ("for_year", "assets"))
    year = typed(doc["for_year"], int)
    assets = [read_asset(v) for v in typed(doc["assets"], list)]
    return ScheduleRequest(for_year=year, assets=assets)


def compute(request: ScheduleRequest) -> Schedule:
    """The schedule of the year. Raise ValueError when the request must be refused."""
    year = request.for_year
    for a in request.assets:
        ch = a.life_change
        if ch is not None:
            last = _first_month(a.bought_on) + ch.life_months - 1
            if last < ch.decided_on.year * 12:
                raise ValueError("the new useful life has run out before the change takes effect")
    rows = []
    totals = [0, 0, 0, 0, 0]
    for a in request.assets:
        if a.bought_on.year > year:
            continue
        if a.sale is not None and a.sale.sold_on.year < year:
            continue
        row, cols = _row(a, year)
        rows.append(row)
        for i, c in enumerate(cols):
            totals[i] += c
    return Schedule(
        rows=rows,
        opening=_eur(totals[0]),
        addition=_eur(totals[1]),
        depreciation=_eur(totals[2]),
        disposal=_eur(totals[3]),
        closing=_eur(totals[4]),
    )


def write_result(result: Schedule) -> str:
    """The result as one JSON document with the fields of `Schedule`."""
    def amount(d: Decimal) -> dict:
        return {"amount": format(d, "f"), "currency": "EUR"}

    rows = [{
        "asset_id": r.asset_id,
        "opening": amount(r.opening),
        "addition": amount(r.addition),
        "depreciation": amount(r.depreciation),
        "disposal": amount(r.disposal),
        "closing": amount(r.closing),
        "gain_or_loss": None if r.gain_or_loss is None else amount(r.gain_or_loss),
    } for r in result.rows]
    return json.dumps({
        "rows": rows,
        "opening": amount(result.opening),
        "addition": amount(result.addition),
        "depreciation": amount(result.depreciation),
        "disposal": amount(result.disposal),
        "closing": amount(result.closing),
    })


def asset_schedule(text: str) -> str:
    """`text` is one JSON document with the fields of `ScheduleRequest`. Return one JSON document with the
    fields of `Schedule`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
