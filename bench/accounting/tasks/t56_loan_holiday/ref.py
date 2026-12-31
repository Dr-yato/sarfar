import json
import re
from calendar import monthrange
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP

# How the JSON documents write values:
#   an amount of money (`Decimal` marked EUR below) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3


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


def read_extra(value):
    number_, amount = fields(value, "number", "amount")
    return ExtraRepayment(whole(number_), euros(amount))


def months_after(first, n):
    """The same day `n` months later, or the last day of a shorter month."""
    index = first.year * 12 + first.month - 1 + n
    year, month = index // 12, index % 12 + 1
    return date(year, month, min(first.day, monthrange(year, month)[1]))


def read_request(text: str) -> LoanRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    doc = json.loads(text, object_pairs_hook=once)
    loan, rate, months, instalment, first_due, holidays, extras = fields(
        doc, "loan", "annual_rate", "months", "instalment", "first_due", "holidays", "extra_repayments")
    return LoanRequest(euros(loan), number(rate), whole(months), euros(instalment), day(first_due),
                       items(holidays, whole), items(extras, read_extra))


def compute(request: LoanRequest) -> Schedule:
    """Work out the schedule. Raise ValueError when the request must be refused."""
    extras = {e.number: e.amount for e in request.extra_repayments}
    by_year = {}
    for n, amount in extras.items():
        year = months_after(request.first_due, n - 1).year
        by_year[year] = by_year.get(year, ZERO) + amount
    if any(total * 10 > request.loan for total in by_year.values()):
        raise ValueError("extra repayments of more than 10% of the loan in one year")
    balance, aside, lines = request.loan, ZERO, []
    for n in range(1, request.months + 1):
        interest = cents(balance * request.annual_rate / 1200)
        owed = aside + interest
        interest_paid = principal = ZERO
        if n not in request.holidays:
            if n == request.months or request.instalment >= owed + balance:
                interest_paid, principal = owed, balance
            else:
                interest_paid = min(request.instalment, owed)
                principal = request.instalment - interest_paid
        aside = owed - interest_paid
        balance -= principal
        extra = extras.pop(n, ZERO)
        if extra > 0 and extra >= balance:
            raise ValueError("an extra repayment as large as the rest of the loan")
        balance -= extra
        lines.append(ScheduleLine(n, months_after(request.first_due, n - 1), interest, interest_paid + principal,
                                  interest_paid, principal, extra, aside, balance))
        if balance == 0:
            break
    if extras:
        raise ValueError("an extra repayment after the loan is settled")
    return Schedule(lines, sum((l.interest for l in lines), ZERO), sum((l.payment + l.extra for l in lines), ZERO))


def write_result(result: Schedule) -> str:
    """Write the result as one JSON document with the fields of `Schedule`."""
    return json.dumps({
        "lines": [{"number": l.number, "due_date": l.due_date.isoformat(), "interest": eur(l.interest),
                   "payment": eur(l.payment), "interest_paid": eur(l.interest_paid), "principal": eur(l.principal),
                   "extra": eur(l.extra), "interest_set_aside": eur(l.interest_set_aside), "balance": eur(l.balance)}
                  for l in result.lines],
        "total_interest": eur(result.total_interest), "total_paid": eur(result.total_paid)})


def loan_schedule(text: str) -> str:
    """`text` is one JSON document with the fields of `LoanRequest`. Return one JSON document with the
    fields of `Schedule`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
