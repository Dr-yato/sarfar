import json
import re
from calendar import monthrange
from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal, ROUND_HALF_UP
from typing import Optional

# How the JSON documents write values:
#   an amount of money (`Decimal` marked EUR below) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a value that may be absent (`Optional`) is null, or its field is left out

CENT = Decimal("0.01")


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


def _unique(pairs):
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("a key is written twice")
    return d


def _fields(v, required, optional=()):
    if type(v) is not dict:
        raise ValueError(f"expected an object, found {v!r}")
    for k in v:
        if k not in required and k not in optional:
            raise ValueError(f"unknown field {k}")
    for k in required:
        if k not in v:
            raise ValueError(f"missing field {k}")
    return v


def _typed(v, kind):
    if type(v) is not kind:
        raise ValueError(f"expected {kind.__name__}, found {v!r}")
    return v


def _read_decimal(v, places=18):
    if not re.fullmatch(r"-?(0|[1-9][0-9]*)(\.[0-9]{1,%d}0*)?" % places, _typed(v, str)):
        raise ValueError(f"not a decimal with at most {places} places: {v}")
    return Decimal(v)


def _read_eur(v):
    _fields(v, ("amount", "currency"))
    if v["currency"] != "EUR":
        raise ValueError("expected an amount in EUR")
    return _read_decimal(v["amount"], 2)


def _read_date(v):
    d = date.fromisoformat(_typed(v, str))
    if d.isoformat() != v:
        raise ValueError(f"not YYYY-MM-DD: {v}")
    return d


def _write_eur(d):
    return {"amount": str(d.quantize(CENT) + 0), "currency": "EUR"}


def read_request(text: str) -> ContractRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    doc = json.loads(text, object_pairs_hook=_unique, parse_float=Decimal)
    _fields(doc, ("contract_number", "start", "end", "price", "changes"), ("cancellation",))
    number = _typed(doc["contract_number"], str)
    start = _read_date(doc["start"])
    end = _read_date(doc["end"])
    price = _read_eur(doc["price"])
    changes = []
    for c in _typed(doc["changes"], list):
        _fields(c, ("effective", "added", "new_end"))
        changes.append(Change(_read_date(c["effective"]), _read_eur(c["added"]), _read_date(c["new_end"])))
    canc = doc.get("cancellation")
    cancellation = None
    if canc is not None:
        _fields(canc, ("last_day", "refund_pct"))
        cancellation = Cancellation(_read_date(canc["last_day"]), _read_decimal(canc["refund_pct"]))
    return ContractRequest(number, start, end, price, changes, cancellation)


def _round(x: Decimal) -> Decimal:
    return x.quantize(CENT, rounding=ROUND_HALF_UP)


def compute(request: ContractRequest) -> RevenueSchedule:
    """Work out the schedule. Raise ValueError when the request must be refused."""
    r = request
    # segments: (first day, last day, price, earned before the segment)
    segs = []
    s_start, s_end, s_price, s_base = r.start, r.end, r.price, Decimal(0)
    for c in r.changes:
        days_before = (c.effective - s_start).days
        n = (s_end - s_start).days + 1
        earned_part = _round(s_price * days_before / n)
        rest = s_price - earned_part
        new_price = rest + c.added
        if new_price < 0:
            raise ValueError("a change takes away more than what is not yet earned")
        segs.append((s_start, s_end, s_price, s_base))
        s_base = s_base + earned_part
        s_start, s_end, s_price = c.effective, c.new_end, new_price
    segs.append((s_start, s_end, s_price, s_base))

    def cum(d: date) -> Decimal:
        seg = segs[0]
        for sg in segs:
            if sg[0] <= d:
                seg = sg
        st, en, pr, base = seg
        n = (en - st).days + 1
        days = (d - st).days + 1
        if days > n:
            days = n
        return base + _round(pr * days / n)

    final_day = r.cancellation.last_day if r.cancellation else segs[-1][1]
    total_billed = r.price + sum((c.added for c in r.changes), Decimal(0))

    refund = Decimal(0)
    fee = Decimal(0)
    if r.cancellation:
        not_earned = total_billed - cum(final_day)
        refund = _round(not_earned * r.cancellation.refund_pct / 100)
        fee = not_earned - refund

    months = []
    prev_cum = Decimal(0)
    y, m = r.start.year, r.start.month
    while True:
        m_end = date(y, m, monthrange(y, m)[1])
        clip = min(m_end, final_day)
        c_now = cum(clip)
        revenue = c_now - prev_cum
        prev_cum = c_now
        billed = r.price + sum((c.added for c in r.changes if c.effective <= m_end), Decimal(0))
        is_last = m_end >= final_day
        mfee = fee if is_last else Decimal(0)
        deferred = billed - c_now
        if is_last:
            deferred -= fee + refund
        months.append(MonthLine(m_end, revenue, mfee, deferred))
        if is_last:
            break
        m += 1
        if m > 12:
            m = 1
            y += 1

    total_revenue = sum((x.revenue for x in months), Decimal(0))
    total_fees = sum((x.cancellation_fee for x in months), Decimal(0))
    return RevenueSchedule(months, total_revenue, total_fees, refund)


def write_result(result: RevenueSchedule) -> str:
    """Write the result as one JSON document with the fields of `RevenueSchedule`."""
    return json.dumps({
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
    })


def recognise_revenue(text: str) -> str:
    """`text` is one JSON document with the fields of `ContractRequest`. Return one JSON document with the
    fields of `RevenueSchedule`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
