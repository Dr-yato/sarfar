from calendar import monthrange
from dataclasses import dataclass
from datetime import date
from decimal import Decimal
from typing import Optional
from datetime import timedelta
from decimal import ROUND_HALF_UP, localcontext
import json
import re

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


# ---------------------------------------------------------------------------
# Helpers for reading the document
# ---------------------------------------------------------------------------

CENT = Decimal("0.01")
_DECIMAL_TEXT = re.compile(r"-?(0|[1-9][0-9]*)(\.[0-9]+)?")


@dataclass
class _Segment:
    start: date
    end: date
    price: Decimal    # the price that is earned evenly over start..end
    posted: Decimal   # what was earned before this segment began, as posted


def _is_kind(v, kind):
    if type(v) is not kind:
        raise ValueError(f"expected {kind.__name__}")
    return v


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


def _decimal(v, places=None) -> Decimal:
    _is_kind(v, str)
    if not _DECIMAL_TEXT.fullmatch(v):
        raise ValueError("not a decimal number written as a string")
    if places is not None:
        frac = v.split(".", 1)[1] if "." in v else ""
        if len(frac.rstrip("0")) > places:
            raise ValueError(f"more than {places} decimal places")
    return Decimal(v)


def _eur(v) -> Decimal:
    _fields(v, ("amount", "currency"))
    if _is_kind(v["currency"], str) != "EUR":
        raise ValueError("only EUR is accepted")
    return _decimal(v["amount"], 2)


def _date(v) -> date:
    _is_kind(v, str)
    try:
        d = date.fromisoformat(v)
    except ValueError:
        raise ValueError("not a valid date")
    if d.isoformat() != v:
        raise ValueError("not YYYY-MM-DD")
    return d


def _change(v) -> Change:
    _fields(v, ("effective", "added", "new_end"))
    return Change(_date(v["effective"]), _eur(v["added"]), _date(v["new_end"]))


def _cancellation(v) -> Cancellation:
    _fields(v, ("last_day", "refund_pct"))
    return Cancellation(_date(v["last_day"]), _decimal(v["refund_pct"]))


# ---------------------------------------------------------------------------
# Required functions
# ---------------------------------------------------------------------------

def read_request(text: str) -> ContractRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    doc = _fields(
        json.loads(text, object_pairs_hook=_unique, parse_float=Decimal),
        ("contract_number", "start", "end", "price", "changes"),
        ("cancellation",),
    )
    number = _is_kind(doc["contract_number"], str)
    start = _date(doc["start"])
    end = _date(doc["end"])
    price = _eur(doc["price"])
    changes = [_change(c) for c in _is_kind(doc["changes"], list)]
    cv = doc.get("cancellation")
    cancellation = None if cv is None else _cancellation(cv)
    return ContractRequest(number, start, end, price, changes, cancellation)


def _earned_at(seg: _Segment, d: date) -> Decimal:
    """Cumulative earned amount at day d (within the segment), rounded commercially to the cent."""
    n = (d - seg.start).days + 1
    days = (seg.end - seg.start).days + 1
    return seg.posted + (seg.price * n / days).quantize(CENT, rounding=ROUND_HALF_UP)


def _segment_for(segs: list[_Segment], d: date) -> _Segment:
    for seg in reversed(segs):
        if seg.start <= d:
            return seg
    raise ValueError("date before the contract starts")


def _compute(r: ContractRequest) -> RevenueSchedule:
    # Build the segments: each change closes the running segment, posts what was earned
    # up to the day before it, and starts a new segment with the rest plus the amount added.
    segs = [_Segment(r.start, r.end, r.price, Decimal(0))]
    billed = r.price
    for c in r.changes:
        cur = segs[-1]
        posted = _earned_at(cur, c.effective - timedelta(days=1))
        rest = billed - posted                      # not yet earned on the first day of the change
        new_price = rest + c.added
        if new_price < 0:
            raise ValueError("a change takes away more than is not yet earned")
        billed += c.added
        segs.append(_Segment(c.effective, c.new_end, new_price, posted))

    last = r.cancellation.last_day if r.cancellation is not None else r.end
    earned_last = _earned_at(_segment_for(segs, last), last)
    not_earned = billed - earned_last
    if r.cancellation is not None:
        refund = (not_earned * r.cancellation.refund_pct / 100).quantize(CENT, rounding=ROUND_HALF_UP)
    else:
        refund = Decimal(0)
    fee_total = not_earned - refund

    lines: list[MonthLine] = []
    prev = Decimal(0)
    y, m = r.start.year, r.start.month
    while True:
        first = date(y, m, 1)
        if first > last:
            break
        me = date(y, m, monthrange(y, m)[1])
        d = min(me, last)
        e = _earned_at(_segment_for(segs, d), d)
        is_last = me >= last
        billed_m = r.price + sum((c.added for c in r.changes if c.effective <= me), Decimal(0))
        if is_last:
            fee = fee_total
            deferred = billed_m - e - fee - refund
        else:
            fee = Decimal(0)
            deferred = billed_m - e
        lines.append(MonthLine(me, e - prev, fee, deferred))
        prev = e
        if is_last:
            break
        m += 1
        if m > 12:
            m = 1
            y += 1

    total_revenue = sum((l.revenue for l in lines), Decimal(0))
    total_fees = sum((l.cancellation_fee for l in lines), Decimal(0))
    return RevenueSchedule(lines, total_revenue, total_fees, refund)


def compute(request: ContractRequest) -> RevenueSchedule:
    """Work out the schedule. Raise ValueError when the request must be refused."""
    with localcontext() as ctx:
        ctx.prec = 80
        return _compute(request)


def _eur_out(d: Decimal) -> dict:
    with localcontext() as ctx:
        ctx.prec = 80
        cents = d.quantize(CENT, rounding=ROUND_HALF_UP) + 0   # + 0 removes a negative zero
    return {"amount": str(cents), "currency": "EUR"}


def write_result(result: RevenueSchedule) -> str:
    """Write the result as one JSON document with the fields of `RevenueSchedule`."""
    doc = {
        "months": [
            {
                "month_end": m.month_end.isoformat(),
                "revenue": _eur_out(m.revenue),
                "cancellation_fee": _eur_out(m.cancellation_fee),
                "deferred": _eur_out(m.deferred),
            }
            for m in result.months
        ],
        "total_revenue": _eur_out(result.total_revenue),
        "total_fees": _eur_out(result.total_fees),
        "refund": _eur_out(result.refund),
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
