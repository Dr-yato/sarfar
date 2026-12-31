from calendar import monthrange
from dataclasses import dataclass
from datetime import date
from decimal import Decimal
from typing import Optional
import json
import re
from decimal import ROUND_HALF_UP, localcontext

CENT = Decimal("0.01")

# How the JSON documents write values:
#   an amount of money (`Decimal` marked EUR below) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a value that may be absent (`Optional`) is null, or its field is left out


@dataclass
class Change:
    effective: date          # the first day of the new terms
    added: Decimal           # EUR, added to the price; negative when the scope is reduced
    new_end: date            # the last day of the contract from now on

    def __post_init__(self):
        if not self.effective <= self.new_end:
            raise ValueError("a change must not start after the new end")


@dataclass
class Cancellation:
    last_day: date           # the last day of service
    refund_pct: Decimal      # percent of the price not earned that the customer gets back

    def __post_init__(self):
        if not 0 <= self.refund_pct <= 100:
            raise ValueError("the refund must be from 0 to 100 percent")


@dataclass
class ContractRequest:       # the document that comes in
    contract_number: str
    start: date
    end: date
    price: Decimal           # EUR
    changes: list[Change]
    cancellation: Optional[Cancellation]   # None for a contract that runs to its end


@dataclass
class MonthLine:
    month_end: date          # the last day of the calendar month
    revenue: Decimal         # EUR, earned by service in this month
    cancellation_fee: Decimal   # EUR
    deferred: Decimal        # EUR, billed and neither recognised nor given back, at the end of the month


@dataclass
class RevenueSchedule:       # the document to return
    months: list[MonthLine]
    total_revenue: Decimal   # EUR, without cancellation fees
    total_fees: Decimal      # EUR
    refund: Decimal          # EUR


class CheckFailed(Exception):
    """The result breaks a rule: the program is wrong, not the request."""


def changes_rise(start: date, changes: list[Change]) -> bool:
    """The first change starts after the contract, and each later one after the one before."""
    starts = [start] + [c.effective for c in changes]
    return all(a < b for a, b in zip(starts, starts[1:]))


def changes_before_end(end: date, changes: list[Change]) -> bool:
    """No change starts after the end that applies until then."""
    ends = [end] + [c.new_end for c in changes]
    return all(c.effective <= current for c, current in zip(changes, ends))


def cancelled_in_term(start: date, end: date, changes: list[Change], cancellation: Optional[Cancellation]) -> bool:
    """The last day of service lies between the start of the terms now in force and their end."""
    if cancellation is None:
        return True
    if changes:
        start, end = changes[-1].effective, changes[-1].new_end
    return start <= cancellation.last_day <= end


def month_after_month(start: date, months: list[MonthLine]) -> bool:
    """Every calendar month once and in order, from the month of `start`."""
    for i, m in enumerate(months):
        years, month = divmod(start.month - 1 + i, 12)
        if m.month_end != date(start.year + years, month + 1, monthrange(start.year + years, month + 1)[1]):
            return False
    return True


def check_request(request: ContractRequest) -> None:
    r = request
    if not r.start <= r.end:
        raise ValueError("the contract must not end before it starts")
    if not r.price > 0:
        raise ValueError("the price must be above zero")
    if not changes_rise(r.start, r.changes):
        raise ValueError("the changes must follow the start and each other in time")
    if not changes_before_end(r.end, r.changes):
        raise ValueError("a change starts after the contract has ended")
    if not cancelled_in_term(r.start, r.end, r.changes, r.cancellation):
        raise ValueError("the last day of service is outside the terms in force")


def check_result(request: ContractRequest, result: RevenueSchedule) -> None:
    months = result.months
    if not len(months) >= 1:
        raise CheckFailed("the schedule must have a month")
    if not month_after_month(request.start, months):
        raise CheckFailed("the months must follow each other from the month of the start")
    if not all(m.revenue >= 0 and m.cancellation_fee >= 0 and m.deferred >= 0 for m in months):
        raise CheckFailed("no amount of a month may be negative")
    if not result.refund >= 0:
        raise CheckFailed("the refund must not be negative")
    if not result.total_revenue == sum(m.revenue for m in months):
        raise CheckFailed("the total revenue must be the sum of the months")
    if not result.total_fees == sum(m.cancellation_fee for m in months):
        raise CheckFailed("the total fees must be the sum of the months")
    if not (request.cancellation is not None or result.total_fees == 0 and result.refund == 0):
        raise CheckFailed("without a cancellation there is no fee and no refund")
    if not result.total_revenue + result.total_fees + result.refund == request.price + sum(c.added for c in request.changes):
        raise CheckFailed("revenue, fees and refund must add up to the price with all changes")
    if not months[-1].deferred == 0:
        raise CheckFailed("nothing may stay deferred after the last month")


# ---------- helpers for reading and writing documents ----------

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


def _read_decimal(v, places=18):
    text = _typed(v, str)
    if not re.fullmatch(r"-?(0|[1-9][0-9]*)(\.[0-9]{1,%d}0*)?" % places, text):
        raise ValueError("not a decimal number with the allowed places")
    return Decimal(text)


def _read_eur(v):
    _fields(v, ("amount", "currency"))
    if _typed(v["currency"], str) != "EUR":
        raise ValueError("expected an amount in EUR")
    return _read_decimal(v["amount"], 2)


def _read_date(v):
    text = _typed(v, str)
    d = date.fromisoformat(text)
    if d.isoformat() != text:
        raise ValueError("not a date written YYYY-MM-DD")
    return d


def _read_change(v):
    _fields(v, ("effective", "added", "new_end"))
    return Change(_read_date(v["effective"]), _read_eur(v["added"]), _read_date(v["new_end"]))


def _read_cancellation(v):
    _fields(v, ("last_day", "refund_pct"))
    return Cancellation(_read_date(v["last_day"]), _read_decimal(v["refund_pct"]))


def _cents(d: Decimal) -> int:
    # amounts carry at most two places, so this is exact
    return int(d * 100)


def _money(c: int) -> Decimal:
    return Decimal(c).scaleb(-2).quantize(CENT)


def _rhu(n: int, d: int) -> int:
    """n / d rounded half up to an integer, for n >= 0 and d > 0, in exact integer arithmetic."""
    return (2 * n + d) // (2 * d)


def _refund_cents(unearned: int, pct: Decimal) -> int:
    with localcontext() as ctx:
        ctx.prec = 100
        return int((Decimal(unearned) * pct / 100).quantize(Decimal(1), rounding=ROUND_HALF_UP))


def _write_eur(d: Decimal) -> dict:
    return {"amount": format(d.quantize(CENT), "f"), "currency": "EUR"}


# ---------- required functions ----------

def read_request(text: str) -> ContractRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    doc = _fields(
        json.loads(text, object_pairs_hook=_unique, parse_float=Decimal),
        ("contract_number", "start", "end", "price", "changes"),
        ("cancellation",),
    )
    changes = [_read_change(v) for v in _typed(doc["changes"], list)]
    cancellation = None if doc.get("cancellation") is None else _read_cancellation(doc["cancellation"])
    return ContractRequest(
        contract_number=_typed(doc["contract_number"], str),
        start=_read_date(doc["start"]),
        end=_read_date(doc["end"]),
        price=_read_eur(doc["price"]),
        changes=changes,
        cancellation=cancellation,
    )


def compute(request: ContractRequest) -> RevenueSchedule:
    """Work out the schedule. Raise ValueError when the request must be refused."""
    r = request
    price = _cents(r.price)
    if price <= 0:
        raise ValueError("the price must be above zero")
    adds = [_cents(c.added) for c in r.changes]

    # Terms segments: (first day, last day, price to earn, cumulative earned before the first day)
    segments = []
    s, t, R, B = r.start, r.end, price, 0
    for ch, a in zip(r.changes, adds):
        length = (t - s).days + 1
        earned = _rhu(R * (ch.effective - s).days, length)
        new_r = R - earned + a
        if new_r < 0:
            raise ValueError("a change takes away more than what is not yet earned")
        segments.append((s, t, R, B))
        B += earned
        s, t, R = ch.effective, ch.new_end, new_r
    segments.append((s, t, R, B))

    total = price + sum(adds)

    if r.cancellation is not None:
        service_end = r.cancellation.last_day
        if not s <= service_end <= t:
            raise ValueError("the last day of service is outside the terms in force")
    else:
        service_end = t

    def cum(d: date) -> int:
        """Cents earned through day d, rounded once within the terms in force on d."""
        for seg_start, seg_end, seg_price, seg_base in reversed(segments):
            if seg_start <= d:
                length = (seg_end - seg_start).days + 1
                return seg_base + _rhu(seg_price * ((d - seg_start).days + 1), length)
        return 0

    if r.cancellation is not None:
        earned_total = cum(service_end)
        unearned = total - earned_total
        refund = _refund_cents(unearned, r.cancellation.refund_pct)
        fee = unearned - refund
    else:
        refund = 0
        fee = 0

    lines = []
    prev = 0
    y, mo = r.start.year, r.start.month
    end_y, end_m = service_end.year, service_end.month
    while (y, mo) <= (end_y, end_m):
        me = date(y, mo, monthrange(y, mo)[1])
        last = (y, mo) == (end_y, end_m)
        up = min(me, service_end)
        c = cum(up)
        revenue = c - prev
        prev = c
        fee_m = fee if last else 0
        refund_m = refund if last else 0
        billed = price + sum((a for ch, a in zip(r.changes, adds) if ch.effective <= me), 0)
        deferred = billed - c - fee_m - refund_m
        lines.append(MonthLine(me, _money(revenue), _money(fee_m), _money(deferred)))
        mo += 1
        if mo > 12:
            mo = 1
            y += 1

    total_revenue = sum((m.revenue for m in lines), Decimal(0))
    return RevenueSchedule(lines, total_revenue, _money(fee), _money(refund))


def write_result(result: RevenueSchedule) -> str:
    """Write the result as one JSON document with the fields of `RevenueSchedule`."""
    doc = {
        "months": [
            {
                "month_end": m.month_end.isoformat(),
                "revenue": _write_eur(m.revenue),
                "cancellation_fee": _write_eur(m.cancellation_fee),
                "deferred": _write_eur(m.deferred),
            }
            for m in result.months
        ],
        "total_revenue": _write_eur(result.total_revenue),
        "total_fees": _write_eur(result.total_fees),
        "refund": _write_eur(result.refund),
    }
    return json.dumps(doc)


def recognise_revenue(text: str) -> str:
    """`text` is one JSON document with the fields of `ContractRequest`. Return one JSON document with the
    fields of `RevenueSchedule`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
