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


_DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")


def _parse_date(text: str, name: str) -> date:
    if not isinstance(text, str) or not _DATE_RE.fullmatch(text):
        raise ValueError(f"{name} must be a date in YYYY-MM-DD format")
    try:
        return date.fromisoformat(text)
    except ValueError:
        raise ValueError(f"{name} is not a valid date") from None


def _to_decimal(value, name: str) -> Decimal:
    if isinstance(value, bool) or not isinstance(value, (Decimal, int)):
        raise ValueError(f"{name} must be a Decimal amount")
    d = Decimal(value)
    if not d.is_finite():
        raise ValueError(f"{name} must be a finite amount")
    return d


def _days_30e360(start: date, end: date) -> int:
    d1 = min(start.day, 30)
    d2 = min(end.day, 30)
    return (end.year - start.year) * 360 + (end.month - start.month) * 30 + (d2 - d1)


def _plus_one_year(d: date) -> date:
    try:
        return d.replace(year=d.year + 1)
    except ValueError:
        # 29 February in a non-leap year: use 28 February
        return d.replace(year=d.year + 1, day=28)


def _money(x: Decimal) -> Decimal:
    return x.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)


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
        raise ValueError("repayment day is not before the end of the term")

    with localcontext() as ctx:
        ctx.prec = 50

        # Interest from last instalment to repayment day, 30E/360, at contract rate.
        days_interest = _days_30e360(last, repay)
        interest = _money(balance * rate * days_interest / Decimal(36000))

        # Compensation only on the part of the balance above the free amount.
        excess = balance - free
        if excess < 0:
            excess = Decimal(0)

        if excess == 0:
            compensation = Decimal("0.00")
        else:
            # Statutory maximum: 1% if more than one year remains, else 0.5%.
            if end > _plus_one_year(repay):
                pct = Decimal("0.01")
            else:
                pct = Decimal("0.005")
            uncapped = excess * pct

            # Cap: interest still payable on the excess from repayment day to term end.
            days_remaining = _days_30e360(repay, end)
            cap = excess * rate * days_remaining / Decimal(36000)
            if cap < 0:
                cap = Decimal(0)

            compensation = _money(min(uncapped, cap))

        total = balance + interest + compensation

    return PayoffQuote(interest=interest, compensation=compensation, total=total)
