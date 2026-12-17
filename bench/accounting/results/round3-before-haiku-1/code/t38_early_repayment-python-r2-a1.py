import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext

from decimal import Decimal


@dataclass
class PayoffRequest:
    balance: Decimal            # EUR still owed after the last instalment
    annual_rate_pct: Decimal    # contract rate, e.g. 4.5 for 4.5% a year
    last_instalment: str        # "YYYY-MM-DD"
    repayment_day: str          # "YYYY-MM-DD"
    term_end: str               # "YYYY-MM-DD", agreed end of the term
    free_amount_left: Decimal   # EUR of this year's free special repayments not used yet


@dataclass
class PayoffQuote:
    interest: Decimal
    compensation: Decimal
    total: Decimal


_DATE_RE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")
_CENT = Decimal("0.01")


def _parse_date(text: str, field: str) -> date:
    if not isinstance(text, str) or not _DATE_RE.fullmatch(text):
        raise ValueError(f"{field} must be a date in YYYY-MM-DD form")
    try:
        return date.fromisoformat(text)
    except ValueError:
        raise ValueError(f"{field} is not a valid date: {text}") from None


def _to_decimal(value, field: str) -> Decimal:
    if isinstance(value, bool):
        raise TypeError(f"{field} must be a Decimal")
    if isinstance(value, int):
        value = Decimal(value)
    if not isinstance(value, Decimal):
        raise TypeError(f"{field} must be a Decimal")
    if not value.is_finite():
        raise ValueError(f"{field} must be a finite number")
    return value


def _days360(start: date, end: date) -> int:
    """Day count under 30E/360: every month has 30 days, a 31st counts as the 30th."""
    d1 = min(start.day, 30)
    d2 = min(end.day, 30)
    return (end.year - start.year) * 360 + (end.month - start.month) * 30 + (d2 - d1)


def _add_one_year(d: date) -> date:
    try:
        return d.replace(year=d.year + 1)
    except ValueError:
        # 29 February in a non-leap year
        return d.replace(year=d.year + 1, month=2, day=28)


def _round_cent(x: Decimal) -> Decimal:
    return x.quantize(_CENT, rounding=ROUND_HALF_UP)


def payoff_quote(req: PayoffRequest) -> PayoffQuote:
    """Raise ValueError for an error."""
    balance = _to_decimal(req.balance, "balance")
    rate = _to_decimal(req.annual_rate_pct, "annual_rate_pct")
    free = _to_decimal(req.free_amount_left, "free_amount_left")

    if balance < 0:
        raise ValueError("balance must not be negative")
    if rate < 0:
        raise ValueError("annual_rate_pct must not be negative")
    if free < 0:
        raise ValueError("free_amount_left must not be negative")

    last = _parse_date(req.last_instalment, "last_instalment")
    repay = _parse_date(req.repayment_day, "repayment_day")
    end = _parse_date(req.term_end, "term_end")

    if repay < last:
        raise ValueError("repayment day is before the last instalment")
    if repay >= end:
        raise ValueError("repayment day is not before the end of the term; not an early repayment")

    with localcontext() as ctx:
        ctx.prec = 50

        # Interest from the last instalment up to the repayment day (30E/360).
        elapsed_days = _days360(last, repay)
        interest = balance * rate / Decimal(100) * elapsed_days / Decimal(360)

        # Compensation applies only to the part of the balance above the free amount.
        excess = max(balance - free, Decimal(0))

        # 1% if more than one year is left before the end of the term, otherwise 0.5%.
        if end > _add_one_year(repay):
            comp_rate = Decimal("0.01")
        else:
            comp_rate = Decimal("0.005")
        statutory_amount = excess * comp_rate

        # Cap: interest the customer would still pay on that part until the end of the term.
        remaining_days = _days360(repay, end)
        cap = excess * rate / Decimal(100) * remaining_days / Decimal(360)

        compensation = min(statutory_amount, cap)

        interest_r = _round_cent(interest)
        compensation_r = _round_cent(compensation)

    total = _round_cent(balance + interest_r + compensation_r)

    return PayoffQuote(
        interest=interest_r,
        compensation=compensation_r,
        total=total,
    )
