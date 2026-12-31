"""A made-up task solved from cards/python-5.md alone (the task: across.py)."""
import json, re
from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")


class CheckFailed(Exception):
    pass


@dataclass
class Member:
    name: str
    kind: str
    fees: Decimal

    def __post_init__(self):
        if not (self.kind == "adult" or self.kind == "child"):
            raise ValueError("kind is adult or child")
        if not self.fees >= 0:
            raise ValueError("fees >= 0")


@dataclass
class Loan:
    title: str
    due: date


@dataclass
class Wish:
    title: str
    price: Decimal
    days: int | None

    def __post_init__(self):
        if not self.price > 0:
            raise ValueError("price > 0")


@dataclass
class Answer:
    lent: list[Loan]
    waiting: list[str]
    deposit: Decimal
    next_due: date | None


def check_request(deposit_rate: Decimal) -> None:
    if not 0 <= deposit_rate <= 1:
        raise ValueError("deposit_rate is from 0 to 1")


def check_result(result: Answer, member: Member, today: date, open_loans: list[Loan], wishes: list[Wish]) -> None:
    if not len(result.lent) + len(result.waiting) == len(wishes):
        raise CheckFailed("every wish is lent or waiting")
    if not (len(result.lent) + len(open_loans) <= limit_of(member.kind) or not result.lent):
        raise CheckFailed("no more loans than the limit")
    if not all(l.due > today for l in result.lent):
        raise CheckFailed("due after today")


def unique(pairs):
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("a key is written twice")
    return d


def fields(v, required, optional=()):
    if type(v) is not dict:
        raise ValueError(f"expected an object, found {v!r}")
    for k in v:
        if k not in required and k not in optional:
            raise ValueError(f"unknown field {k}")
    for k in required:
        if k not in v:
            raise ValueError(f"missing field {k}")
    return v


def typed(v, kind):
    if type(v) is not kind:
        raise ValueError(f"expected {kind.__name__}, found {v!r}")
    return v


def read_decimal(v, places=18):
    if not re.fullmatch(r"-?(0|[1-9][0-9]*)(\.[0-9]{1,%d}0*)?" % places, typed(v, str)):
        raise ValueError(f"not a decimal with at most {places} places: {v}")
    return Decimal(v)


def read_eur(v):
    fields(v, ("amount", "currency"))
    if v["currency"] != "EUR":
        raise ValueError("expected an amount in EUR")
    return read_decimal(v["amount"], 2)


def read_date(v):
    d = date.fromisoformat(typed(v, str))
    if d.isoformat() != v:
        raise ValueError(f"not YYYY-MM-DD: {v}")
    return d


def read_member(v):
    fields(v, ("name", "kind", "fees"))
    return Member(typed(v["name"], str), typed(v["kind"], str), read_eur(v["fees"]))


def read_loan(v):
    fields(v, ("title", "due"))
    return Loan(typed(v["title"], str), read_date(v["due"]))


def read_wish(v):
    fields(v, ("title", "price"), ("days",))
    days = v.get("days")
    return Wish(typed(v["title"], str), read_eur(v["price"]), None if days is None else typed(days, int))


def limit_of(kind: str) -> int:
    return 2 if kind == "child" else 4


def decide(member, today, open_loans, wishes, deposit_rate) -> Answer:
    if member.fees > 10:
        raise ValueError(f"{member.name} owes {member.fees}")
    if any(l.due < today for l in open_loans):
        raise ValueError("a loan is overdue")
    room = limit_of(member.kind) - len(open_loans)
    lent, waiting, price = [], [], Decimal(0)
    for w in wishes:
        if len(lent) < room and all(l.title != w.title for l in open_loans):
            lent.append(Loan(w.title, today + timedelta(days=28 if w.days is None else w.days)))
            price += w.price
        else:
            waiting.append(w.title)
    deposit = (price * deposit_rate).quantize(CENT, rounding=ROUND_HALF_UP)
    return Answer(lent, waiting, deposit, min((l.due for l in open_loans + lent), default=None))


def lend(text: str) -> str:
    doc = fields(json.loads(text, object_pairs_hook=unique, parse_float=Decimal),
                 ("member", "today", "open_loans", "wishes", "deposit_rate"))
    member, today = read_member(doc["member"]), read_date(doc["today"])
    open_loans = [read_loan(v) for v in typed(doc["open_loans"], list)]
    wishes = [read_wish(v) for v in typed(doc["wishes"], list)]
    deposit_rate = read_decimal(doc["deposit_rate"])
    check_request(deposit_rate)
    r = decide(member, today, open_loans, wishes, deposit_rate)
    check_result(r, member, today, open_loans, wishes)
    return json.dumps({"lent": [{"title": l.title, "due": l.due.isoformat()} for l in r.lent], "waiting": r.waiting,
                       "deposit": {"amount": str(r.deposit.quantize(CENT)), "currency": "EUR"},
                       "next_due": None if r.next_due is None else r.next_due.isoformat()})
