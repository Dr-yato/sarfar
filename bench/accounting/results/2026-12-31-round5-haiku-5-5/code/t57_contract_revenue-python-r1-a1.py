import json
import re
from calendar import monthrange
from dataclasses import dataclass
from datetime import date
from datetime import timedelta
from decimal import Decimal
from decimal import ROUND_HALF_UP
from typing import Optional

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


# ---- reading helpers (from the reference) ----

def unique(pairs):               # refuses a key written twice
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


def typed(v, kind):              # `type` and not `isinstance`: True is an int for `isinstance`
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


CENT = Decimal("0.01")


def read_change(v) -> Change:
    fields(v, ("effective", "added", "new_end"))
    return Change(read_date(v["effective"]), read_eur(v["added"]), read_date(v["new_end"]))


def read_cancellation(v) -> Optional[Cancellation]:
    if v is None:
        return None
    fields(v, ("last_day", "refund_pct"))
    return Cancellation(read_date(v["last_day"]), read_decimal(v["refund_pct"]))


# ---- computation helpers ----

@dataclass
class _Terms:
    start: date      # first day of these terms
    end: date        # last day of these terms as agreed when they began
    price: Decimal   # what these terms earn over their own days
    before: Decimal  # the total earned before these terms began


def _earned_in(terms: _Terms, d: date) -> Decimal:
    """Earned by these terms up to day d, rounded commercially to the cent (local to the terms)."""
    if d < terms.start:
        return Decimal(0)
    days = (min(d, terms.end) - terms.start).days + 1
    total = (terms.end - terms.start).days + 1
    return (terms.price * days / total).quantize(CENT, rounding=ROUND_HALF_UP)


def _segments(request: ContractRequest) -> list[_Terms]:
    segs = [_Terms(request.start, request.end, request.price, Decimal(0))]
    billed = request.price
    for c in request.changes:
        prev = segs[-1]
        new_before = prev.before + _earned_in(prev, c.effective - timedelta(days=1))
        billed = billed + c.added
        price = billed - new_before
        if price < 0:
            raise ValueError("a change takes away more than what is not yet earned")
        segs.append(_Terms(c.effective, c.new_end, price, new_before))
    return segs


def _earned_to(segs: list[_Terms], d: date) -> Decimal:
    if d < segs[0].start:
        return Decimal(0)
    current = segs[0]
    for s in segs:
        if s.start <= d:
            current = s
    return current.before + _earned_in(current, d)


def _billed_to(request: ContractRequest, d: date) -> Decimal:
    return request.price + sum((c.added for c in request.changes if c.effective <= d), Decimal(0))


def _eur(d: Decimal) -> dict:
    return {"amount": str((d + Decimal(0)).quantize(CENT, rounding=ROUND_HALF_UP)), "currency": "EUR"}


def read_request(text: str) -> ContractRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    doc = fields(
        json.loads(text, object_pairs_hook=unique, parse_float=Decimal),
        ("contract_number", "start", "end", "price", "changes"),
        ("cancellation",),
    )
    number = typed(doc["contract_number"], str)
    start = read_date(doc["start"])
    end = read_date(doc["end"])
    price = read_eur(doc["price"])
    changes = [read_change(v) for v in typed(doc["changes"], list)]
    cancellation = read_cancellation(doc.get("cancellation"))
    return ContractRequest(number, start, end, price, changes, cancellation)


def compute(request: ContractRequest) -> RevenueSchedule:
    """Work out the schedule. Raise ValueError when the request must be refused."""
    segs = _segments(request)
    if request.cancellation is None:
        end_day = segs[-1].end
        fee_total = Decimal(0)
        refund_total = Decimal(0)
    else:
        end_day = request.cancellation.last_day
        earned_at_end = _earned_to(segs, end_day)
        unearned = _billed_to(request, end_day) - earned_at_end
        refund_total = (unearned * request.cancellation.refund_pct / 100).quantize(CENT, rounding=ROUND_HALF_UP)
        fee_total = unearned - refund_total

    lines: list[MonthLine] = []
    y, m = request.start.year, request.start.month
    stop = (end_day.year, end_day.month)
    earned_prev = Decimal(0)
    while (y, m) <= stop:
        month_end = date(y, m, monthrange(y, m)[1])
        is_last = (y, m) == stop
        earned = _earned_to(segs, min(month_end, end_day))
        revenue = earned - earned_prev
        fee = fee_total if is_last else Decimal(0)
        settled = (fee_total + refund_total) if is_last else Decimal(0)
        deferred = _billed_to(request, month_end) - earned - settled
        lines.append(MonthLine(month_end, revenue, fee, deferred))
        earned_prev = earned
        y, m = (y + 1, 1) if m == 12 else (y, m + 1)

    total_revenue = sum((l.revenue for l in lines), Decimal(0))
    total_fees = sum((l.cancellation_fee for l in lines), Decimal(0))
    return RevenueSchedule(lines, total_revenue, total_fees, refund_total)


def write_result(result: RevenueSchedule) -> str:
    """Write the result as one JSON document with the fields of `RevenueSchedule`."""
    doc = {
        "months": [
            {
                "month_end": m.month_end.isoformat(),
                "revenue": _eur(m.revenue),
                "cancellation_fee": _eur(m.cancellation_fee),
                "deferred": _eur(m.deferred),
            }
            for m in result.months
        ],
        "total_revenue": _eur(result.total_revenue),
        "total_fees": _eur(result.total_fees),
        "refund": _eur(result.refund),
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
