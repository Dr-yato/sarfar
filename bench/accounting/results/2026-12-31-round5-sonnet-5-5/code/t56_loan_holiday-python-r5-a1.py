import json
import re
from calendar import monthrange
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, InvalidOperation

# How the JSON documents write values:
#   an amount of money (`Decimal` marked EUR below) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3

CENT = Decimal("0.01")


@dataclass
class ExtraRepayment:
    number: int              # paid on the due date of this instalment
    amount: Decimal          # EUR

    def __post_init__(self):
        if not self.number >= 1:
            raise ValueError("an extra repayment belongs to an instalment from 1")
        if not self.amount > 0:
            raise ValueError("an extra repayment must be above zero")


@dataclass
class LoanRequest:           # the document that comes in
    loan: Decimal            # EUR
    annual_rate: Decimal     # percent: 3.6 means 3.6% a year
    months: int              # the agreed number of instalments
    instalment: Decimal      # EUR
    first_due: date
    holidays: list[int]      # numbers of instalments that are not paid
    extra_repayments: list[ExtraRepayment]


@dataclass
class ScheduleLine:
    number: int              # 1, 2, 3, ...
    due_date: date
    interest: Decimal        # EUR, the interest of this month
    payment: Decimal         # EUR, the instalment paid; 0.00 in a holiday month
    interest_paid: Decimal   # EUR, the part of `payment` that is interest
    principal: Decimal       # EUR, the part of `payment` that repays the loan
    extra: Decimal           # EUR, the extra repayment on this day, else 0.00
    interest_set_aside: Decimal   # EUR, interest charged and not yet paid, after this day
    balance: Decimal         # EUR, what is left of the loan, after this day


@dataclass
class Schedule:              # the document to return
    lines: list[ScheduleLine]
    total_interest: Decimal  # EUR
    total_paid: Decimal      # EUR, instalments and extra repayments


class CheckFailed(Exception):
    """The result breaks a rule: the program is wrong, not the request."""


def distinct(numbers: list[int]) -> bool:
    return len(set(numbers)) == len(numbers)


def in_sequence(lines: list[ScheduleLine]) -> bool:
    """The lines are numbered 1, 2, 3, ... and each is due later than the one before."""
    return (all(l.number == i for i, l in enumerate(lines, 1))
            and all(a.due_date < b.due_date for a, b in zip(lines, lines[1:])))


def balances_follow(loan: Decimal, lines: list[ScheduleLine]) -> bool:
    """Each balance is the one before, less the principal and the extra repayment of the line."""
    left = loan
    for l in lines:
        left = left - l.principal - l.extra
        if l.balance != left:
            return False
    return True


def nothing_paid_in(holidays: list[int], lines: list[ScheduleLine]) -> bool:
    return all(l.payment == 0 for l in lines if l.number in holidays)


def check_request(request: LoanRequest) -> None:
    r = request
    if not r.loan > 0:
        raise ValueError("the loan must be above zero")
    if not 0 <= r.annual_rate <= 25:
        raise ValueError("the annual rate must be from 0 to 25 percent")
    if not 2 <= r.months <= 480:
        raise ValueError("a loan has from 2 to 480 instalments")
    if not r.instalment > 0:
        raise ValueError("the instalment must be above zero")
    if not len(r.holidays) <= 3:
        raise ValueError("at most three holiday months")
    if not all(1 <= n < r.months for n in r.holidays):
        raise ValueError("a holiday month must be an instalment before the last")
    if not distinct(r.holidays):
        raise ValueError("a holiday month is given twice")
    if not all(e.number <= r.months for e in r.extra_repayments):
        raise ValueError("an extra repayment after the last instalment")
    if not distinct([e.number for e in r.extra_repayments]):
        raise ValueError("two extra repayments with the same instalment")


def check_result(request: LoanRequest, result: Schedule) -> None:
    lines = result.lines
    if not 1 <= len(lines) <= request.months:
        raise CheckFailed("the schedule must have from 1 to `months` lines")
    if not in_sequence(lines):
        raise CheckFailed("the lines must be numbered from 1 and each due later than the one before")
    if not lines[0].due_date == request.first_due:
        raise CheckFailed("the first line must be due on the first due date")
    if not all(l.interest >= 0 and l.interest_paid >= 0 and l.principal >= 0 and l.interest_set_aside >= 0 for l in lines):
        raise CheckFailed("no amount of a line may be negative")
    if not all(l.payment == l.interest_paid + l.principal for l in lines):
        raise CheckFailed("a payment must be its interest and its principal")
    if not nothing_paid_in(request.holidays, lines):
        raise CheckFailed("nothing may be paid in a holiday month")
    if not balances_follow(request.loan, lines):
        raise CheckFailed("each balance must be the one before less principal and extra repayment")
    if not lines[-1].balance == 0:
        raise CheckFailed("the last balance must be zero")
    if not lines[-1].interest_set_aside == 0:
        raise CheckFailed("no interest may be left at the end")
    if not result.total_interest == sum(l.interest for l in lines):
        raise CheckFailed("the total interest must be the sum of the interest charged")
    if not result.total_interest == sum(l.interest_paid for l in lines):
        raise CheckFailed("the total interest must be the sum of the interest paid")
    if not result.total_paid == sum(l.payment + l.extra for l in lines):
        raise CheckFailed("the total paid must be the sum of payments and extra repayments")
    if not sum(l.extra for l in lines) == sum(e.amount for e in request.extra_repayments):
        raise CheckFailed("every extra repayment must be in the schedule")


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


def _read_extra(v):
    _fields(v, ("number", "amount"))
    return ExtraRepayment(_typed(v["number"], int), _read_eur(v["amount"]))


def _no_constant(name):
    raise ValueError("invalid number")


def read_request(text: str) -> LoanRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    doc = _fields(json.loads(text, object_pairs_hook=_unique, parse_float=Decimal,
                             parse_constant=_no_constant),
                  ("loan", "annual_rate", "months", "instalment", "first_due",
                   "holidays", "extra_repayments"))
    holidays = [_typed(h, int) for h in _typed(doc["holidays"], list)]
    extras = [_read_extra(e) for e in _typed(doc["extra_repayments"], list)]
    return LoanRequest(
        loan=_read_eur(doc["loan"]),
        annual_rate=_read_decimal(doc["annual_rate"]),
        months=_typed(doc["months"], int),
        instalment=_read_eur(doc["instalment"]),
        first_due=_read_date(doc["first_due"]),
        holidays=holidays,
        extra_repayments=extras,
    )


def _add_months(d: date, n: int) -> date:
    y, m = divmod(d.year * 12 + d.month - 1 + n, 12)
    if y < 1 or y > 9999:
        raise ValueError("date out of range")
    return date(y, m + 1, min(d.day, monthrange(y, m + 1)[1]))


def _compute(request: LoanRequest) -> Schedule:
    r = request
    dates = [_add_months(r.first_due, n) for n in range(r.months)]
    extras = {e.number: e.amount for e in r.extra_repayments}

    per_year: dict[int, Decimal] = {}
    for e in r.extra_repayments:
        y = dates[e.number - 1].year
        per_year[y] = per_year.get(y, Decimal(0)) + e.amount
    for total in per_year.values():
        if total > r.loan / 10:
            raise ValueError("extra repayments of a year exceed 10% of the loan")

    zero = Decimal("0.00")
    balance = r.loan
    aside = zero
    lines: list[ScheduleLine] = []
    total_interest = zero
    total_paid = zero
    holidays = set(r.holidays)
    ended = False

    for n in range(1, r.months + 1):
        interest = (balance * r.annual_rate / 1200).quantize(CENT, rounding=ROUND_HALF_UP)
        extra = extras.get(n, zero)
        if n in holidays:
            aside += interest
            if extra and extra >= balance:
                raise ValueError("extra repayment settles the loan early")
            balance -= extra
            payment = zero
            interest_paid = zero
            principal = zero
        else:
            due = aside + interest
            if n == r.months or r.instalment >= balance + due:
                if extra:
                    raise ValueError("extra repayment on the day the loan is settled")
                payment = balance + due
                interest_paid = due
                principal = balance
                balance = zero
                aside = zero
                ended = True
            else:
                payment = r.instalment
                interest_paid = min(payment, due)
                principal = payment - interest_paid
                aside = due - interest_paid
                left = balance - principal
                if extra and extra >= left:
                    raise ValueError("extra repayment settles the loan early")
                balance = left - extra
        total_interest += interest
        total_paid += payment + extra
        lines.append(ScheduleLine(
            number=n, due_date=dates[n - 1], interest=interest, payment=payment,
            interest_paid=interest_paid, principal=principal, extra=extra,
            interest_set_aside=aside, balance=balance))
        if ended:
            break

    if any(num > len(lines) for num in extras):
        raise ValueError("an extra repayment after the loan is settled")
    return Schedule(lines=lines, total_interest=total_interest, total_paid=total_paid)


def compute(request: LoanRequest) -> Schedule:
    """Work out the schedule. Raise ValueError when the request must be refused."""
    try:
        return _compute(request)
    except (InvalidOperation, OverflowError) as e:
        raise ValueError(f"cannot compute: {e}")


def _eur(d: Decimal) -> dict:
    return {"amount": str(d.quantize(CENT) + 0), "currency": "EUR"}


def write_result(result: Schedule) -> str:
    """Write the result as one JSON document with the fields of `Schedule`."""
    lines = []
    for l in result.lines:
        lines.append({
            "number": l.number,
            "due_date": l.due_date.isoformat(),
            "interest": _eur(l.interest),
            "payment": _eur(l.payment),
            "interest_paid": _eur(l.interest_paid),
            "principal": _eur(l.principal),
            "extra": _eur(l.extra),
            "interest_set_aside": _eur(l.interest_set_aside),
            "balance": _eur(l.balance),
        })
    return json.dumps({
        "lines": lines,
        "total_interest": _eur(result.total_interest),
        "total_paid": _eur(result.total_paid),
    })


def loan_schedule(text: str) -> str:
    """`text` is one JSON document with the fields of `LoanRequest`. Return one JSON document with the
    fields of `Schedule`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
