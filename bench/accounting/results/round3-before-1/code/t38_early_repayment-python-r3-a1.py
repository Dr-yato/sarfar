from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")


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


def _parse(s: str) -> date:
    try:
        return date.fromisoformat(s)
    except (TypeError, ValueError):
        raise ValueError(f"invalid date: {s!r}")


def _days_30e360(a: date, b: date) -> int:
    d1 = min(a.day, 30)
    d2 = min(b.day, 30)
    return 360 * (b.year - a.year) + 30 * (b.month - a.month) + (d2 - d1)


def _plus_one_year(d: date) -> date:
    try:
        return d.replace(year=d.year + 1)
    except ValueError:  # Feb 29
        return date(d.year + 1, 2, 28)


def _round(x: Decimal) -> Decimal:
    return x.quantize(CENT, rounding=ROUND_HALF_UP)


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
    free_left = Decimal(req.free_amount_left)
    if balance < 0:
        raise ValueError("balance must not be negative")
    if rate < 0:
        raise ValueError("rate must not be negative")
    if free_left < 0:
        raise ValueError("free amount must not be negative")

    rate_frac = rate / Decimal(100)

    days_used = _days_30e360(last, rep)
    interest = _round(balance * rate_frac * days_used / Decimal(360))

    base = max(balance - free_left, Decimal(0))
    pct = Decimal("0.01") if end > _plus_one_year(rep) else Decimal("0.005")
    comp_raw = base * pct

    days_left = _days_30e360(rep, end)
    cap_raw = base * rate_frac * days_left / Decimal(360)

    compensation = _round(min(comp_raw, cap_raw))
    total = balance + interest + compensation
    return PayoffQuote(interest=interest, compensation=compensation, total=total)
