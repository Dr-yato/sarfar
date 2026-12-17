import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP
from typing import Optional


from dataclasses import dataclass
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


_CENT = Decimal("0.01")
_DAYS_IN_YEAR = Decimal(360)
_PERCENT = Decimal(100)
_DATE_RE = re.compile(r"\d{4}-\d{2}-\d{2}")


def _parse_date(text: str, name: str) -> date:
    if not isinstance(text, str) or not _DATE_RE.fullmatch(text):
        raise ValueError(f"{name} must be a date in YYYY-MM-DD form")
    try:
        return date.fromisoformat(text)
    except ValueError:
        raise ValueError(f"{name} is not a valid date") from None


def _days_30e(start: date, end: date) -> int:
    """Day count under 30E/360: every month has 30 days, a 31st counts as the 30th."""
    d1 = min(start.day, 30)
    d2 = min(end.day, 30)
    return 360 * (end.year - start.year) + 30 * (end.month - start.month) + (d2 - d1)


def _add_one_year(d: date) -> date:
    try:
        return date(d.year + 1, d.month, d.day)
    except ValueError:
        # 29 February in a non-leap year
        return date(d.year + 1, 2, 28)


def payoff_quote(req: PayoffRequest) -> PayoffQuote:
    """Raise ValueError for an error."""
    last = _parse_date(req.last_instalment, "last_instalment")
    repay = _parse_date(req.repayment_day, "repayment_day")
    end = _parse_date(req.term_end, "term_end")

    if repay < last:
        raise ValueError("repayment day is before the last instalment")
    if repay >= end:
        raise ValueError(
            "repayment day is not before the end of the term; not an early repayment"
        )
    if req.balance < 0:
        raise ValueError("balance must not be negative")
    if req.annual_rate_pct < 0:
        raise ValueError("annual rate must not be negative")
    if req.free_amount_left < 0:
        raise ValueError("free amount left must not be negative")

    # Interest from the last instalment up to the repayment day, 30E/360.
    interest_days = _days_30e(last, repay)
    interest = (
        req.balance * req.annual_rate_pct * interest_days / (_DAYS_IN_YEAR * _PERCENT)
    ).quantize(_CENT, rounding=ROUND_HALF_UP)

    # Compensation applies only to the part of the balance above the free amount.
    excess = req.balance - req.free_amount_left
    if excess <= 0:
        compensation = Decimal("0.00")
    else:
        if end > _add_one_year(repay):
            comp_rate = Decimal("0.01")    # more than one year left
        else:
            comp_rate = Decimal("0.005")   # one year or less left
        charge = excess * comp_rate

        # Legal cap: interest the customer would still have paid on the excess
        # from the repayment day to the end of the term, at the contract rate.
        remaining_days = _days_30e(repay, end)
        cap = (
            excess * req.annual_rate_pct * remaining_days / (_DAYS_IN_YEAR * _PERCENT)
        )
        compensation = min(charge, cap).quantize(_CENT, rounding=ROUND_HALF_UP)

    total = (req.balance + interest + compensation).quantize(_CENT, rounding=ROUND_HALF_UP)

    return PayoffQuote(interest=interest, compensation=compensation, total=total)
