from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal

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


def read_request(text: str) -> ClaimRequest:
    """Read the JSON document. Raise ValueError for bad data."""
    ...


def compute(request: ClaimRequest) -> Settlement:
    """The settlement of a claim that `check_request` has accepted."""
    ...


def write_result(result: Settlement) -> str:
    """The result as one JSON document with the fields of `Settlement`."""
    ...


def settle_claim(text: str) -> str:
    """`text` is one JSON document with the fields of `ClaimRequest`. Return one JSON document with the
    fields of `Settlement`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
