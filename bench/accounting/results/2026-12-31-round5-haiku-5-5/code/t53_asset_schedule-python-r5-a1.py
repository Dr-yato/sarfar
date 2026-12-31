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


# ---------- reading helpers ----------

def unique(pairs):               # refuses a key written twice
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("a key is written twice")
    return d


def fields(v, required, optional=()):      # an object with these keys and no others
    if type(v) is not dict:
        raise ValueError("expected an object")
    for k in v:
        if k not in required and k not in optional:
            raise ValueError(f"unknown field {k}")
    for k in required:
        if k not in v:
            raise ValueError(f"missing field {k}")
    return v


def typed(v, kind):              # `type` and not `isinstance`: True is an int for `isinstance`
    if type(v) is not kind:
        raise ValueError(f"expected {kind.__name__}")
    return v


_AMOUNT = re.compile(r"(-?)(0|[1-9][0-9]{0,15})(?:\.([0-9]+))?")


def read_amount_cents(v) -> int:
    s = typed(v, str)
    m = _AMOUNT.fullmatch(s)
    if m is None:
        raise ValueError("not an amount")
    frac = (m.group(3) or "").rstrip("0")
    if len(frac) > 2:
        raise ValueError("an amount finer than a cent")
    cents = int(m.group(2)) * 100 + int(frac.ljust(2, "0"))
    return -cents if m.group(1) else cents


def read_eur(v) -> Decimal:
    fields(v, ("amount", "currency"))
    if v["currency"] != "EUR":
        raise ValueError("expected an amount in EUR")
    return _money(read_amount_cents(v["amount"]))


def read_date(v) -> date:        # exactly YYYY-MM-DD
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
    lc = v.get("life_change")
    sale = v.get("sale")
    return Asset(
        asset_id=typed(v["asset_id"], str),
        cost=read_eur(v["cost"]),
        residual=read_eur(v["residual"]),
        bought_on=read_date(v["bought_on"]),
        life_months=typed(v["life_months"], int),
        life_change=None if lc is None else read_life_change(lc),
        sale=None if sale is None else read_sale(sale),
    )


# ---------- computing helpers (integer cents) ----------

def _months(d: date) -> int:
    return d.year * 12 + d.month - 1


def _cents(d: Decimal) -> int:
    return int(d * 100)


def _money(c: int) -> Decimal:
    return (Decimal(c) / 100).quantize(CENT)


def _seg(base: int, start: int, life: int, k: int) -> int:
    """Accumulated depreciation through month k, straight line from `start`, rounded half up."""
    if k < start:
        return 0
    n = min(k - start + 1, life)
    return (2 * base * n + life) // (2 * life)


class _Profile:
    def __init__(self, a: Asset):
        self.cost = _cents(a.cost)
        self.base = self.cost - _cents(a.residual)
        self.bought = _months(a.bought_on)
        self.start = self.bought if a.bought_on.day <= 15 else self.bought + 1
        self.life = a.life_months
        self.switch = None
        lc = a.life_change
        if lc is not None:
            jan = lc.decided_on.year * 12
            if self.start + lc.life_months <= jan:
                raise ValueError("the new useful life has run out before the change takes effect")
            if lc.decided_on.year == a.bought_on.year:
                self.life = lc.life_months
            else:
                acc1 = _seg(self.base, self.start, self.life, jan - 1)
                left = self.start + lc.life_months - jan
                self.switch = (jan, acc1, self.base - acc1, left)

    def acc(self, k: int) -> int:
        """Accumulated depreciation through the end of month index k."""
        if self.switch is None:
            return _seg(self.base, self.start, self.life, k)
        jan, acc1, base2, left = self.switch
        if k < jan:
            return _seg(self.base, self.start, self.life, k)
        return acc1 + _seg(base2, jan, left, k)


def read_request(text: str) -> ScheduleRequest:
    """Read the JSON document. Raise ValueError for bad data."""
    doc = fields(json.loads(text, object_pairs_hook=unique), ("for_year", "assets"))
    for_year = typed(doc["for_year"], int)
    assets = [read_asset(v) for v in typed(doc["assets"], list)]
    return ScheduleRequest(for_year=for_year, assets=assets)


def compute(request: ScheduleRequest) -> Schedule:
    """The schedule of the year. Raise ValueError when the request must be refused."""
    profiles = [_Profile(a) for a in request.assets]
    first = request.for_year * 12
    last = first + 11
    rows = []
    t = [0, 0, 0, 0, 0]
    for a, p in zip(request.assets, profiles):
        sale_idx = _months(a.sale.sold_on) if a.sale is not None else None
        if p.bought > last or (sale_idx is not None and sale_idx < first):
            continue
        before = p.acc(first - 1)
        if p.bought >= first:
            opening = 0
            addition = p.cost
        else:
            opening = p.cost - before
            addition = 0
        if sale_idx is not None and sale_idx <= last:
            through = p.acc(sale_idx - 1)
            disposal = p.cost - through
            closing = 0
            gain = _cents(a.sale.proceeds) - disposal
        else:
            through = p.acc(last)
            disposal = 0
            closing = p.cost - through
            gain = None
        depreciation = through - before
        t[0] += opening
        t[1] += addition
        t[2] += depreciation
        t[3] += disposal
        t[4] += closing
        rows.append(Row(
            asset_id=a.asset_id,
            opening=_money(opening),
            addition=_money(addition),
            depreciation=_money(depreciation),
            disposal=_money(disposal),
            closing=_money(closing),
            gain_or_loss=None if gain is None else _money(gain),
        ))
    return Schedule(
        rows=rows,
        opening=_money(t[0]),
        addition=_money(t[1]),
        depreciation=_money(t[2]),
        disposal=_money(t[3]),
        closing=_money(t[4]),
    )


def write_result(result: Schedule) -> str:
    """The result as one JSON document with the fields of `Schedule`."""
    def amount(d: Decimal) -> dict:
        return {"amount": format(d.quantize(CENT), "f"), "currency": "EUR"}

    def row(r: Row) -> dict:
        return {
            "asset_id": r.asset_id,
            "opening": amount(r.opening),
            "addition": amount(r.addition),
            "depreciation": amount(r.depreciation),
            "disposal": amount(r.disposal),
            "closing": amount(r.closing),
            "gain_or_loss": None if r.gain_or_loss is None else amount(r.gain_or_loss),
        }

    return json.dumps({
        "rows": [row(r) for r in result.rows],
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
