from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP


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
    if not isinstance(s, str) or len(s) != 10:
        raise ValueError("invalid date")
    return date.fromisoformat(s)


def _days_30e360(a: date, b: date) -> int:
    d1 = min(a.day, 30)
    d2 = min(b.day, 30)
    return 360 * (b.year - a.year) + 30 * (b.month - a.month) + (d2 - d1)


def _add_year(d: date) -> date:
    try:
        return d.replace(year=d.year + 1)
    except ValueError:  # Feb 29
        return d.replace(year=d.year + 1, day=28)


def _round(x: Decimal) -> Decimal:
    return x.quantize(_CENT, rounding=ROUND_HALF_UP)


def payoff_quote(req: PayoffRequest) -> PayoffQuote:
    """Raise ValueError for an error."""
    last = _parse(req.last_instalment)
    rep = _parse(req.repayment_day)
    end = _parse(req.term_end)

    if rep < last:
        raise ValueError("repayment day before last instalment")
    if rep >= end:
        raise ValueError("repayment day not before end of term")
    if req.balance < 0 or req.free_amount_left < 0 or req.annual_rate_pct < 0:
        raise ValueError("negative amount or rate")

    rate = req.annual_rate_pct / Decimal(100)

    days = _days_30e360(last, rep)
    interest = _round(req.balance * rate * days / Decimal(360))

    base = max(req.balance - req.free_amount_left, Decimal(0))
    pct = Decimal("0.01") if end > _add_year(rep) else Decimal("0.005")
    comp_raw = base * pct
    remaining_days = _days_30e360(rep, end)
    cap = base * rate * remaining_days / Decimal(360)
    compensation = _round(min(comp_raw, cap))

    total = req.balance + interest + compensation
    return PayoffQuote(interest=interest, compensation=compensation, total=total)
