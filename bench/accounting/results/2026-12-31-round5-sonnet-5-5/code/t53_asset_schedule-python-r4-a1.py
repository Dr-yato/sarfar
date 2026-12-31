import json
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, localcontext
from typing import Optional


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
        raise ValueError("not a decimal with at most %d places" % places)
    return Decimal(v)


def _read_eur(v):
    _fields(v, ("amount", "currency"))
    if _typed(v["currency"], str) != "EUR":
        raise ValueError("expected an amount in EUR")
    return _read_decimal(v["amount"], 2)


def _read_date(v):
    try:
        d = date.fromisoformat(_typed(v, str))
    except ValueError:
        raise ValueError("bad date")
    if d.isoformat() != v:
        raise ValueError("not YYYY-MM-DD")
    return d


def _read_change(v):
    _fields(v, ("decided_on", "life_months"))
    return LifeChange(_read_date(v["decided_on"]), _typed(v["life_months"], int))


def _read_sale(v):
    _fields(v, ("sold_on", "proceeds"))
    return Sale(_read_date(v["sold_on"]), _read_eur(v["proceeds"]))


def _read_asset(v):
    _fields(v, ("asset_id", "cost", "residual", "bought_on", "life_months"),
            ("life_change", "sale"))
    lc = v.get("life_change")
    sl = v.get("sale")
    return Asset(
        _typed(v["asset_id"], str),
        _read_eur(v["cost"]),
        _read_eur(v["residual"]),
        _read_date(v["bought_on"]),
        _typed(v["life_months"], int),
        None if lc is None else _read_change(lc),
        None if sl is None else _read_sale(sl),
    )


def read_request(text: str) -> ScheduleRequest:
    """Read the JSON document. Raise ValueError for bad data."""
    doc = json.loads(text, object_pairs_hook=_unique, parse_float=Decimal)
    _fields(doc, ("for_year", "assets"))
    year = _typed(doc["for_year"], int)
    assets = [_read_asset(a) for a in _typed(doc["assets"], list)]
    return ScheduleRequest(year, assets)


# ---------------------------------------------------------------- compute

def _cents(d: Decimal) -> int:
    with localcontext() as ctx:
        ctx.prec = 100
        return int(d * 100)


def _spread(amount: int, n: int, total: int) -> int:
    """amount * n / total, rounded half up (amount >= 0)."""
    q, r = divmod(amount * n, total)
    if 2 * r >= total:
        q += 1
    return q


def _idx(d: date) -> int:
    return d.year * 12 + d.month - 1


def _money(c: int) -> Decimal:
    return Decimal(c).scaleb(-2)


def compute(request: ScheduleRequest) -> Schedule:
    """The schedule of the year. Raise ValueError when the request must be refused."""
    year = request.for_year
    start = year * 12 - 1
    end = year * 12 + 11
    rows: list[Row] = []

    for a in request.assets:
        cost = _cents(a.cost)
        res = _cents(a.residual)
        dep = cost - res
        first = _idx(a.bought_on) + (1 if a.bought_on.day > 15 else 0)
        life = a.life_months
        lc = a.life_change
        sale_cap = _idx(a.sale.sold_on) - 1 if a.sale is not None else None

        change_year = None
        rem = 0
        rlife = 0
        base = 0
        if lc is not None:
            yc = lc.decided_on.year
            if yc == a.bought_on.year:
                life = lc.life_months
            else:
                change_year = yc
                before = yc * 12 - 1
                elapsed = max(0, yc * 12 - first)
                rlife = lc.life_months - elapsed
                if rlife <= 0:
                    raise ValueError("the new useful life has already run out")
                n_old = min(max(before - first + 1, 0), a.life_months)
                base = _spread(dep, n_old, a.life_months)
                rem = cost - base - res

        def acc(m: int) -> int:
            if sale_cap is not None:
                m = min(m, sale_cap)
            if change_year is not None and m >= change_year * 12:
                n = min(max(m - (change_year * 12 - 1), 0), rlife)
                return base + _spread(rem, n, rlife)
            n = min(max(m - first + 1, 0), life)
            return _spread(dep, n, life)

        sold = a.sale.sold_on if a.sale is not None else None
        if a.bought_on > date(year, 12, 31):
            continue
        if sold is not None and sold < date(year, 1, 1):
            continue

        bought_in_year = a.bought_on.year == year
        acc_start = acc(start)
        acc_end = acc(end)
        opening = 0 if bought_in_year else cost - acc_start
        addition = cost if bought_in_year else 0
        depreciation = acc_end - acc_start
        if sold is not None and sold.year == year:
            disposal = cost - acc_end
            closing = 0
            gain = _cents(a.sale.proceeds) - disposal
            gain_d = _money(gain)
        else:
            disposal = 0
            closing = cost - acc_end
            gain_d = None
        rows.append(Row(a.asset_id, _money(opening), _money(addition), _money(depreciation),
                        _money(disposal), _money(closing), gain_d))

    def tot(col):
        return sum((getattr(r, col) for r in rows), Decimal(0)).quantize(Decimal("0.01"))

    return Schedule(rows, tot("opening"), tot("addition"), tot("depreciation"),
                    tot("disposal"), tot("closing"))


# ---------------------------------------------------------------- writing

def _eur(d: Decimal) -> dict:
    return {"amount": str((d + 0).quantize(Decimal("0.01"))), "currency": "EUR"}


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
