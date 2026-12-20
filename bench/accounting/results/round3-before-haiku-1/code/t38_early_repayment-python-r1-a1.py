import calendar
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext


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


_CENT = Decimal("0.01")
_DATE_RE = re.compile(r"\d{4}-\d{2}-\d{2}")


def _parse_date(value: str, name: str) -> date:
    if not isinstance(value, str) or _DATE_RE.fullmatch(value) is None:
        raise ValueError(f"{name} must be a date in YYYY-MM-DD form")
    try:
        return date.fromisoformat(value)
    except ValueError as exc:
        raise ValueError(f"{name} is not a valid date: {value}") from exc


def _days_30e360(start: date, end: date) -> int:
    """Day count under 30E/360: every month has 30 days, a 31st counts as the 30th."""
    d1 = min(start.day, 30)
    d2 = min(end.day, 30)
    return (end.year - start.year) * 360 + (end.month - start.month) * 30 + (d2 - d1)


def _add_one_year(d: date) -> date:
    """Same calendar date one year later, clamped to the month's last day if needed."""
    year = d.year + 1
    last_day = calendar.monthrange(year, d.month)[1]
    return date(year, d.month, min(d.day, last_day))


def _round_cent(amount: Decimal) -> Decimal:
    return amount.quantize(_CENT, rounding=ROUND_HALF_UP)


def payoff_quote(req: PayoffRequest) -> PayoffQuote:
    """Raise ValueError for an error."""
    last = _parse_date(req.last_instalment, "last_instalment")
    repay = _parse_date(req.repayment_day, "repayment_day")
    end = _parse_date(req.term_end, "term_end")

    balance = Decimal(req.balance)
    rate_pct = Decimal(req.annual_rate_pct)
    free = Decimal(req.free_amount_left)

    if balance < 0:
        raise ValueError("balance must not be negative")
    if rate_pct < 0:
        raise ValueError("annual_rate_pct must not be negative")
    if free < 0:
        raise ValueError("free_amount_left must not be negative")
    if repay < last:
        raise ValueError("repayment day is before the last instalment")
    if repay >= end:
        raise ValueError("repayment day is not before the end of the term")

    with localcontext() as ctx:
        ctx.prec = 50

        rate = rate_pct / Decimal(100)

        # Interest from the last instalment to the repayment day.
        interest_days = _days_30e360(last, repay)
        interest = _round_cent(balance * rate * interest_days / Decimal(360))

        # Compensation applies only to the part of the balance above the free amount.
        excess = max(balance - free, Decimal(0))

        if end > _add_one_year(repay):
            pct = Decimal("0.01")
        else:
            pct = Decimal("0.005")

        statutory = excess * pct

        # Cap: interest the customer would still have paid on the excess to term end.
        remaining_days = _days_30e360(repay, end)
        cap = excess * rate * remaining_days / Decimal(360)

        compensation = _round_cent(min(statutory, cap))

        total = _round_cent(balance + interest + compensation)

    return PayoffQuote(interest=interest, compensation=compensation, total=total)
