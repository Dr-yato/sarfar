import json
import re
from calendar import monthrange
from dataclasses import dataclass
from datetime import date
from decimal import Decimal
from typing import Optional
from datetime import timedelta
from decimal import ROUND_HALF_UP, localcontext

# How the JSON documents write values:
#   an amount of money (`Decimal` marked EUR below) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a value that may be absent (`Optional`) is null, or its field is left out

CENT = Decimal("0.01")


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


@dataclass
class _Segment:
    start: date      # first day of these terms
    last: date       # last day of these terms
    base: Decimal    # EUR, earned evenly over the days from start to last
    prior: Decimal   # EUR, earned before start; posted, never restated


def _earned(segs: list[_Segment], day: date) -> Decimal:
    """Cumulative revenue earned through `day`, rounded commercially per segment."""
    current = None
    for s in segs:
        if s.start <= day:
            current = s
    if current is None:
        return Decimal(0)
    done = (min(day, current.last) - current.start).days + 1
    span = (current.last - current.start).days + 1
    part = (current.base * done / span).quantize(CENT, rounding=ROUND_HALF_UP)
    return current.prior + part


def _billed_by(price: Decimal, changes: list[Change], day: date) -> Decimal:
    """Price plus every change billed on or before `day`."""
    return price + sum((c.added for c in changes if c.effective <= day), Decimal(0))


def _compute(request: ContractRequest) -> RevenueSchedule:
    price = request.price
    segs = [_Segment(start=request.start, last=request.end, base=price, prior=Decimal(0))]
    billed = price
    for c in request.changes:
        earned_before = _earned(segs, c.effective - timedelta(days=1))
        base = billed - earned_before + c.added
        if base < 0:
            raise ValueError("a change takes away more than what is not yet earned")
        billed += c.added
        segs.append(_Segment(start=c.effective, last=c.new_end, base=base, prior=earned_before))
    total_billed = billed

    if request.cancellation is None:
        service_end = segs[-1].last
        fee = Decimal(0)
        refund = Decimal(0)
    else:
        service_end = request.cancellation.last_day
        earned_total = _earned(segs, service_end)
        not_earned = total_billed - earned_total
        refund = (not_earned * request.cancellation.refund_pct / Decimal(100)).quantize(
            CENT, rounding=ROUND_HALF_UP)
        fee = not_earned - refund

    months: list[MonthLine] = []
    y, m = request.start.year, request.start.month
    while True:
        month_end = date(y, m, monthrange(y, m)[1])
        first = date(y, m, 1)
        prev_end = first - timedelta(days=1)
        eff_end = min(month_end, service_end)
        earned_now = _earned(segs, eff_end)
        revenue = earned_now - _earned(segs, prev_end)
        settles = request.cancellation is not None and month_end >= service_end
        line_fee = fee if settles else Decimal(0)
        settled = (fee + refund) if settles else Decimal(0)
        deferred = _billed_by(price, request.changes, month_end) - earned_now - settled
        months.append(MonthLine(month_end=month_end, revenue=revenue,
                                cancellation_fee=line_fee, deferred=deferred))
        if (y, m) == (service_end.year, service_end.month):
            break
        m += 1
        if m > 12:
            m = 1
            y += 1

    total_revenue = sum((x.revenue for x in months), Decimal(0))
    total_fees = sum((x.cancellation_fee for x in months), Decimal(0))
    return RevenueSchedule(months=months, total_revenue=total_revenue,
                           total_fees=total_fees, refund=refund)


def _read_change(v) -> Change:
    fields(v, ("effective", "added", "new_end"))
    return Change(effective=read_date(v["effective"]),
                  added=read_eur(v["added"]),
                  new_end=read_date(v["new_end"]))


def _read_cancellation(v) -> Cancellation:
    fields(v, ("last_day", "refund_pct"))
    return Cancellation(last_day=read_date(v["last_day"]),
                        refund_pct=read_decimal(v["refund_pct"]))


def _eur(d: Decimal) -> dict:
    return {"amount": str((d + 0).quantize(CENT, rounding=ROUND_HALF_UP)), "currency": "EUR"}


def read_request(text: str) -> ContractRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    doc = fields(json.loads(text, object_pairs_hook=unique, parse_float=Decimal),
                 ("contract_number", "start", "end", "price", "changes"), ("cancellation",))
    number = typed(doc["contract_number"], str)
    start = read_date(doc["start"])
    end = read_date(doc["end"])
    price = read_eur(doc["price"])
    changes = [_read_change(v) for v in typed(doc["changes"], list)]
    cv = doc.get("cancellation")
    cancellation = None if cv is None else _read_cancellation(cv)
    return ContractRequest(contract_number=number, start=start, end=end, price=price,
                           changes=changes, cancellation=cancellation)


def compute(request: ContractRequest) -> RevenueSchedule:
    """Work out the schedule. Raise ValueError when the request must be refused."""
    with localcontext() as ctx:
        ctx.prec = 60
        return _compute(request)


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
