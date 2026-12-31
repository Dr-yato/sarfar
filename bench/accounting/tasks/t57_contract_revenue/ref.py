import json
import re
from datetime import timedelta
from calendar import monthrange
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP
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


# ---------- reading: every value is taken strictly, anything else is a ValueError ----------

PLAIN = re.compile(r"-?(0|[1-9][0-9]*)(\.[0-9]+)?")
DAY = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")
CENT = Decimal("0.01")
ZERO = Decimal("0.00")


def once(pairs):
    seen = {}
    for key, value in pairs:
        if key in seen:
            raise ValueError(f"the key {key} is written twice")
        seen[key] = value
    return seen


def fields(value, *names):
    if not isinstance(value, dict) or set(value) != set(names):
        raise ValueError(f"expected an object with exactly the fields {', '.join(names)}")
    return [value[name] for name in names]


def text_of(value):
    if not isinstance(value, str):
        raise ValueError("expected a string")
    return value


def whole(value):
    if isinstance(value, bool) or not isinstance(value, int):
        raise ValueError("expected a whole number")
    return value


def number(value):
    if not isinstance(value, str) or not PLAIN.fullmatch(value):
        raise ValueError("expected a decimal number as a string")
    return Decimal(value)


def euros(value):
    amount, currency = fields(value, "amount", "currency")
    if currency != "EUR":
        raise ValueError("expected an amount in EUR")
    amount = number(amount)
    if amount != amount.quantize(CENT):
        raise ValueError("an amount finer than a cent")
    return amount.quantize(CENT)


def day(value):
    if not isinstance(value, str) or not DAY.fullmatch(value):
        raise ValueError("expected a date YYYY-MM-DD")
    return date.fromisoformat(value)


def items(value, read):
    if not isinstance(value, list):
        raise ValueError("expected a list")
    return [read(v) for v in value]


def cents(value):
    return value.quantize(CENT, rounding=ROUND_HALF_UP)


def eur(value):
    return {"amount": str(value.quantize(CENT)), "currency": "EUR"}


def read_change(value):
    effective, added, new_end = fields(value, "effective", "added", "new_end")
    return Change(day(effective), euros(added), day(new_end))


def read_cancellation(value):
    if value is None:
        return None
    last_day, refund_pct = fields(value, "last_day", "refund_pct")
    return Cancellation(day(last_day), number(refund_pct))


def last_of_month(d):
    return d.replace(day=monthrange(d.year, d.month)[1])


def read_request(text: str) -> ContractRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    doc = json.loads(text, object_pairs_hook=once)
    if isinstance(doc, dict):
        doc.setdefault("cancellation", None)
    contract_number, start, end, price, changes, cancellation = fields(
        doc, "contract_number", "start", "end", "price", "changes", "cancellation")
    return ContractRequest(text_of(contract_number), day(start), day(end), euros(price),
                           items(changes, read_change), read_cancellation(cancellation))


def compute(request: ContractRequest) -> RevenueSchedule:
    """Work out the schedule. Raise ValueError when the request must be refused."""
    # one stretch of days for each set of terms: first day, last day, the amount earned over it if it runs to its end
    stretches = [(request.start, request.end, request.price)]

    def earned_in(stretch, upto):
        first, last, amount = stretch
        if upto < first:
            return ZERO
        days = (min(upto, last) - first).days + 1
        return cents(amount * days / ((last - first).days + 1))

    earned_before = [ZERO]      # what earlier stretches earned until they were replaced
    for c in request.changes:
        done = earned_in(stretches[-1], c.effective - timedelta(days=1))
        rest = stretches[-1][2] - done + c.added
        if rest < 0:
            raise ValueError("a change takes away more than what is not yet earned")
        stretches.append((c.effective, c.new_end, rest))
        earned_before.append(earned_before[-1] + done)

    def earned(upto):
        k = max(i for i, s in enumerate(stretches) if s[0] <= upto)
        return earned_before[k] + earned_in(stretches[k], upto)

    stop = request.cancellation.last_day if request.cancellation else stretches[-1][1]
    months, before, month_end = [], ZERO, last_of_month(request.start)
    while True:
        now = earned(min(month_end, stop))
        billed = request.price + sum((c.added for c in request.changes if c.effective <= month_end), ZERO)
        months.append(MonthLine(month_end, now - before, ZERO, billed - now))
        before = now
        if month_end >= stop:
            break
        month_end = last_of_month(month_end + timedelta(days=1))
    refund = ZERO
    if request.cancellation:
        rest = months[-1].deferred
        refund = cents(rest * request.cancellation.refund_pct / 100)
        months[-1].cancellation_fee = rest - refund
        months[-1].deferred = ZERO
    return RevenueSchedule(months, sum((m.revenue for m in months), ZERO),
                           sum((m.cancellation_fee for m in months), ZERO), refund)


def write_result(result: RevenueSchedule) -> str:
    """Write the result as one JSON document with the fields of `RevenueSchedule`."""
    return json.dumps({
        "months": [{"month_end": m.month_end.isoformat(), "revenue": eur(m.revenue),
                    "cancellation_fee": eur(m.cancellation_fee), "deferred": eur(m.deferred)} for m in result.months],
        "total_revenue": eur(result.total_revenue), "total_fees": eur(result.total_fees), "refund": eur(result.refund)})


def recognise_revenue(text: str) -> str:
    """`text` is one JSON document with the fields of `ContractRequest`. Return one JSON document with the
    fields of `RevenueSchedule`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
