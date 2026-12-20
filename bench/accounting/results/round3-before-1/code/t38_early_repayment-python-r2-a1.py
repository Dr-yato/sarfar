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


def _parse(s: str) -> date:
    try:
        return date.fromisoformat(s)
    except (TypeError, ValueError):
        raise ValueError(f"invalid date: {s!r}")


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
        raise ValueError("repayment day is before the last instalment")
    if rep >= end:
        raise ValueError("repayment day is not before the end of the term")
    if req.balance < 0:
        raise ValueError("negative balance")
    if req.annual_rate_pct < 0:
        raise ValueError("negative rate")

    with localcontext() as ctx:
        ctx.prec = 60
        rate = req.annual_rate_pct / Decimal(100)
        balance = req.balance

        interest_days = _days_30e360(last, rep)
        interest = _round(balance * rate * interest_days / Decimal(360))

        free = req.free_amount_left
        if free < 0:
            free = Decimal(0)
        base = balance - free
        if base < 0:
            base = Decimal(0)

        pct = Decimal("0.01") if end > _add_year(rep) else Decimal("0.005")
        raw = base * pct
        remaining_days = _days_30e360(rep, end)
        cap = base * rate * remaining_days / Decimal(360)
        compensation = _round(min(raw, cap))

        total = balance + interest + compensation

    return PayoffQuote(interest=interest, compensation=compensation, total=total)
