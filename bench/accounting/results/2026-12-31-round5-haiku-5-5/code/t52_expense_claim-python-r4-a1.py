from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal
import json
import re
from decimal import ROUND_HALF_UP, localcontext


# How the JSON documents write values:
#   an amount of money (`Decimal` below, always EUR) is an object {"amount": "12.50", "currency": "EUR"}
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3
#   a yes or no (`bool`) is true or false


class CheckFailed(Exception):
    """The result breaks a rule: the program is wrong, not the request."""


@dataclass
class Rates:
    full_rate: Decimal       # EUR
    partial_rate: Decimal    # EUR
    hotel_cap: Decimal       # EUR, for one night
    local_cap: Decimal       # EUR, for one day
    manager_limit: Decimal   # EUR
    director_limit: Decimal  # EUR

    def __post_init__(self):
        if not (self.partial_rate >= 0 and self.partial_rate <= self.full_rate):
            raise ValueError("the partial rate must be from zero to the full rate")
        if not (self.hotel_cap >= 0 and self.local_cap >= 0):
            raise ValueError("a cap must not be negative")
        if not (self.manager_limit >= 0 and self.manager_limit <= self.director_limit):
            raise ValueError("the manager limit must be from zero to the director limit")


@dataclass
class ProvidedMeals:         # the meals that were free of charge on one day
    day: date
    breakfast: bool
    lunch: bool
    dinner: bool


@dataclass
class Receipt:
    receipt_id: str
    day: date
    kind: str                # "ticket", "hotel", "local", or "meal"
    amount: Decimal          # EUR
    nights: int              # 0 unless it is a hotel

    def __post_init__(self):
        if not self.kind in ("ticket", "hotel", "local", "meal"):
            raise ValueError("unknown kind of receipt")
        if not self.amount > 0:
            raise ValueError("the amount of a receipt must be above zero")
        if not (self.kind != "hotel" or self.nights > 0):
            raise ValueError("a hotel receipt needs its nights")
        if not (self.kind == "hotel" or self.nights == 0):
            raise ValueError("only a hotel receipt has nights")


@dataclass
class ClaimRequest:          # the document that comes in
    first_day: date
    last_day: date
    submitted_on: date
    rates: Rates
    advance: Decimal         # EUR
    meals: list[ProvidedMeals]
    receipts: list[Receipt]


@dataclass
class DayAllowance:
    day: date
    allowance: Decimal       # EUR


@dataclass
class SettledReceipt:
    receipt_id: str
    claimed: Decimal         # EUR
    paid: Decimal            # EUR
    not_paid: Decimal        # EUR


@dataclass
class Settlement:            # the document to return
    days: list[DayAllowance] # every day of the trip, in order
    receipts: list[SettledReceipt]   # in the order of the claim
    total: Decimal           # EUR
    to_employee: Decimal     # EUR
    to_company: Decimal      # EUR
    approval: str            # "none", "manager", or "director"


def receipts_are_different(receipts: list[Receipt]) -> bool:
    return len({r.receipt_id for r in receipts}) == len(receipts)


def meals_fit_trip(meals: list[ProvidedMeals], first_day: date, last_day: date) -> bool:
    """Each day with provided meals is a day of the trip, and is there once."""
    return all(first_day <= m.day <= last_day for m in meals) and len({m.day for m in meals}) == len(meals)


def covers_trip(days: list[DayAllowance], first_day: date, last_day: date) -> bool:
    """One entry for each day from the first to the last, in order."""
    return [d.day for d in days] == [first_day + timedelta(days=i) for i in range((last_day - first_day).days + 1)]


def answers_claim(settled: list[SettledReceipt], receipts: list[Receipt]) -> bool:
    """One entry for each receipt, in the same order, with the amount claimed."""
    return [(s.receipt_id, s.claimed) for s in settled] == [(r.receipt_id, r.amount) for r in receipts]


def hotels_within_cap(settled: list[SettledReceipt], receipts: list[Receipt], cap: Decimal) -> bool:
    return all(s.paid <= cap * r.nights for s, r in zip(settled, receipts) if r.kind == "hotel")


def local_within_cap(settled: list[SettledReceipt], receipts: list[Receipt], cap: Decimal) -> bool:
    """What is paid on the local receipts of any one day."""
    paid = {}
    for s, r in zip(settled, receipts):
        if r.kind == "local":
            paid[r.day] = paid.get(r.day, Decimal(0)) + s.paid
    return all(p <= cap for p in paid.values())


def check_request(request: ClaimRequest) -> None:
    if not request.first_day <= request.last_day:
        raise ValueError("the trip ends before it starts")
    if not request.last_day <= request.submitted_on:
        raise ValueError("the claim was submitted before the trip ended")
    if not request.advance >= 0:
        raise ValueError("the advance must not be negative")
    if not receipts_are_different(request.receipts):
        raise ValueError("a receipt is there twice")
    if not all(r.day <= request.last_day and (r.day >= request.first_day or r.kind == "ticket") for r in request.receipts):
        raise ValueError("a receipt is dated outside the trip")
    if not meals_fit_trip(request.meals, request.first_day, request.last_day):
        raise ValueError("the provided meals do not fit the trip")


def check_result(request: ClaimRequest, result: Settlement) -> None:
    if not covers_trip(result.days, request.first_day, request.last_day):
        raise CheckFailed("the days are not the days of the trip")
    if not all(d.allowance >= 0 for d in result.days):
        raise CheckFailed("an allowance is negative")
    if not answers_claim(result.receipts, request.receipts):
        raise CheckFailed("the receipts are not those of the claim")
    if not all(r.paid >= 0 and r.not_paid >= 0 and r.paid + r.not_paid == r.claimed for r in result.receipts):
        raise CheckFailed("the parts of a receipt do not add up")
    if not hotels_within_cap(result.receipts, request.receipts, request.rates.hotel_cap):
        raise CheckFailed("a hotel is paid above the cap")
    if not local_within_cap(result.receipts, request.receipts, request.rates.local_cap):
        raise CheckFailed("the local receipts of a day are paid above the cap")
    if not result.total == sum(d.allowance for d in result.days) + sum(r.paid for r in result.receipts):
        raise CheckFailed("the total is not the sum of its parts")
    if not (result.to_employee >= 0 and result.to_company >= 0):
        raise CheckFailed("a settlement amount is negative")
    if not (result.to_employee == 0 or result.to_company == 0):
        raise CheckFailed("the settlement goes both ways")
    if not result.to_employee - result.to_company == result.total - request.advance:
        raise CheckFailed("the settlement is not the total less the advance")
    if not result.approval in ("none", "manager", "director"):
        raise CheckFailed("unknown approval")


# ---- helpers for reading and writing -------------------------------------

CENT = Decimal("0.01")
LATE_DAYS = 90
APPROVALS = ("none", "manager", "director")
REQUEST_FIELDS = ("first_day", "last_day", "submitted_on", "rates", "advance", "meals", "receipts")
RATE_FIELDS = ("full_rate", "partial_rate", "hotel_cap", "local_cap", "manager_limit", "director_limit")
MEAL_FIELDS = ("day", "breakfast", "lunch", "dinner")
RECEIPT_FIELDS = ("receipt_id", "day", "kind", "amount", "nights")
AMOUNT_FIELDS = ("amount", "currency")
_AMOUNT = re.compile(r"-?(0|[1-9][0-9]{0,17})(\.[0-9]{1,2}0*)?")


def _unique_pairs(pairs):
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("a key is written twice")
    return d


def _fields(v, required, optional=()):
    if type(v) is not dict:
        raise ValueError("expected an object")
    for k in v:
        if k not in required and k not in optional:
            raise ValueError("unknown field")
    for k in required:
        if k not in v:
            raise ValueError("missing field")
    return v


def _typed(v, kind):
    if type(v) is not kind:
        raise ValueError(f"expected {kind.__name__}")
    return v


def _read_amount(v):
    if type(v) is not str or not _AMOUNT.fullmatch(v):
        raise ValueError("an amount must be a string with at most two decimal places")
    return Decimal(v)


def _read_eur(v):
    _fields(v, AMOUNT_FIELDS)
    if v["currency"] != "EUR":
        raise ValueError("expected an amount in EUR")
    return _read_amount(v["amount"])


def _read_date(v):
    if type(v) is not str:
        raise ValueError("a date must be a string")
    d = date.fromisoformat(v)
    if d.isoformat() != v:
        raise ValueError("a date must be YYYY-MM-DD")
    return d


def _read_meal(v):
    _fields(v, MEAL_FIELDS)
    return ProvidedMeals(
        day=_read_date(v["day"]),
        breakfast=_typed(v["breakfast"], bool),
        lunch=_typed(v["lunch"], bool),
        dinner=_typed(v["dinner"], bool),
    )


def _read_receipt(v):
    _fields(v, RECEIPT_FIELDS)
    return Receipt(
        receipt_id=_typed(v["receipt_id"], str),
        day=_read_date(v["day"]),
        kind=_typed(v["kind"], str),
        amount=_read_eur(v["amount"]),
        nights=_typed(v["nights"], int),
    )


def _share(amount: Decimal, rate: str) -> Decimal:
    """A reduction of the full rate, rounded commercially to the cent."""
    return (amount * Decimal(rate)).quantize(CENT, rounding=ROUND_HALF_UP)


def _allowance(day: date, request: ClaimRequest, meals_by_day: dict) -> Decimal:
    rates = request.rates
    partial = day == request.first_day or day == request.last_day
    base = rates.partial_rate if partial else rates.full_rate
    reduction = Decimal(0)
    meal = meals_by_day.get(day)
    if meal is not None:
        if meal.breakfast:
            reduction += _share(rates.full_rate, "0.20")
        if meal.lunch:
            reduction += _share(rates.full_rate, "0.40")
        if meal.dinner:
            reduction += _share(rates.full_rate, "0.40")
    return max(base - reduction, Decimal(0))


def _is_late(r: Receipt, request: ClaimRequest) -> bool:
    return (request.submitted_on - r.day).days > LATE_DAYS


def _eur(d: Decimal) -> dict:
    value = d.quantize(CENT, rounding=ROUND_HALF_UP) + Decimal(0)
    return {"amount": str(value), "currency": "EUR"}


# ---- the required entry points -------------------------------------------

def read_request(text: str) -> ClaimRequest:
    """Read the JSON document. Raise ValueError for bad data."""
    doc = _fields(json.loads(text, object_pairs_hook=_unique_pairs, parse_float=Decimal), REQUEST_FIELDS)
    rates_doc = _fields(doc["rates"], RATE_FIELDS)
    rates = Rates(
        full_rate=_read_eur(rates_doc["full_rate"]),
        partial_rate=_read_eur(rates_doc["partial_rate"]),
        hotel_cap=_read_eur(rates_doc["hotel_cap"]),
        local_cap=_read_eur(rates_doc["local_cap"]),
        manager_limit=_read_eur(rates_doc["manager_limit"]),
        director_limit=_read_eur(rates_doc["director_limit"]),
    )
    meals = [_read_meal(v) for v in _typed(doc["meals"], list)]
    receipts = [_read_receipt(v) for v in _typed(doc["receipts"], list)]
    return ClaimRequest(
        first_day=_read_date(doc["first_day"]),
        last_day=_read_date(doc["last_day"]),
        submitted_on=_read_date(doc["submitted_on"]),
        rates=rates,
        advance=_read_eur(doc["advance"]),
        meals=meals,
        receipts=receipts,
    )


def compute(request: ClaimRequest) -> Settlement:
    """The settlement of a claim that `check_request` has accepted."""
    with localcontext() as ctx:
        ctx.prec = 60
        rates = request.rates

        meals_by_day = {m.day: m for m in request.meals}
        days = []
        day = request.first_day
        while day <= request.last_day:
            days.append(DayAllowance(day=day, allowance=_allowance(day, request, meals_by_day)))
            day += timedelta(days=1)

        settled = []
        local_used: dict = {}
        for r in request.receipts:
            paid = Decimal(0)
            if not _is_late(r, request):
                if r.kind == "ticket":
                    paid = r.amount
                elif r.kind == "hotel":
                    paid = min(r.amount, rates.hotel_cap * r.nights)
                elif r.kind == "local":
                    used = local_used.get(r.day, Decimal(0))
                    left = max(rates.local_cap - used, Decimal(0))
                    paid = min(r.amount, left)
                    local_used[r.day] = used + paid
                # "meal": never paid
            settled.append(SettledReceipt(
                receipt_id=r.receipt_id,
                claimed=r.amount,
                paid=paid,
                not_paid=r.amount - paid,
            ))

        claimed_total = sum((r.amount for r in request.receipts), Decimal(0))
        level = 0
        if claimed_total > rates.manager_limit:
            level = 1
        if claimed_total > rates.director_limit:
            level = 2
        for r in request.receipts:
            if r.kind == "hotel" and r.amount > rates.hotel_cap * r.nights:
                level = max(level, 1)
        approval = APPROVALS[level]

        allowance_total = sum((d.allowance for d in days), Decimal(0))
        paid_total = sum((s.paid for s in settled), Decimal(0))
        total = allowance_total + paid_total
        diff = total - request.advance
        to_employee = diff if diff > 0 else Decimal(0)
        to_company = -diff if diff < 0 else Decimal(0)

        return Settlement(
            days=days,
            receipts=settled,
            total=total,
            to_employee=to_employee,
            to_company=to_company,
            approval=approval,
        )


def write_result(result: Settlement) -> str:
    """The result as one JSON document with the fields of `Settlement`."""
    with localcontext() as ctx:
        ctx.prec = 60
        doc = {
            "days": [
                {"day": d.day.isoformat(), "allowance": _eur(d.allowance)}
                for d in result.days
            ],
            "receipts": [
                {
                    "receipt_id": s.receipt_id,
                    "claimed": _eur(s.claimed),
                    "paid": _eur(s.paid),
                    "not_paid": _eur(s.not_paid),
                }
                for s in result.receipts
            ],
            "total": _eur(result.total),
            "to_employee": _eur(result.to_employee),
            "to_company": _eur(result.to_company),
            "approval": result.approval,
        }
        return json.dumps(doc)


def settle_claim(text: str) -> str:
    """`text` is one JSON document with the fields of `ClaimRequest`. Return one JSON document with the
    fields of `Settlement`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
