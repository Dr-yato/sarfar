from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP
import calendar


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


def _parse(s: str) -> date:
    if not isinstance(s, str):
        raise ValueError("date must be a string")
    try:
        return date.fromisoformat(s)
    except ValueError as e:
        raise ValueError(f"invalid date: {s!r}") from e


def _days_30e360(a: date, b: date) -> int:
    d1 = min(a.day, 30)
    d2 = min(b.day, 30)
    return 360 * (b.year - a.year) + 30 * (b.month - a.month) + (d2 - d1)


def _plus_one_year(d: date) -> date:
    y = d.year + 1
    last = calendar.monthrange(y, d.month)[1]
    return date(y, d.month, min(d.day, last))


def _round(x: Decimal) -> Decimal:
    return x.quantize(_CENT, rounding=ROUND_HALF_UP)


def payoff_quote(req: PayoffRequest) -> PayoffQuote:
    """Raise ValueError for an error."""
    last = _parse(req.last_instalment)
    rep = _parse(req.repayment_day)
    end = _parse(req.term_end)

    if rep < last:
        raise ValueError("repayment day is before the last instalment")
    if rep >= end:
        raise ValueError("repayment day is not before the end of the term")

    balance = Decimal(req.balance)
    rate = Decimal(req.annual_rate_pct)
    free = Decimal(req.free_amount_left)
    if balance < 0 or rate < 0 or free < 0:
        raise ValueError("negative amounts are not allowed")

    rate_frac = rate / Decimal(100)

    interest_days = _days_30e360(last, rep)
    interest = _round(balance * rate_frac * interest_days / Decimal(360))

    base = max(balance - free, Decimal(0))
    pct = Decimal("0.01") if end > _plus_one_year(rep) else Decimal("0.005")
    comp_raw = base * pct
    remaining_days = _days_30e360(rep, end)
    cap = base * rate_frac * remaining_days / Decimal(360)
    compensation = _round(min(comp_raw, cap))

    total = balance + interest + compensation
    return PayoffQuote(interest=interest, compensation=compensation, total=total)
