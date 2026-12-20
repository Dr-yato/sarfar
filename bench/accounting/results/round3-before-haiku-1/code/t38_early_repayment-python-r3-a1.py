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
_DATE_PATTERN = r"[0-9]{4}-[0-9]{2}-[0-9]{2}"


def _parse_date(value: str, name: str) -> date:
    if not isinstance(value, str) or re.fullmatch(_DATE_PATTERN, value) is None:
        raise ValueError(f"{name} must be a date in YYYY-MM-DD format")
    try:
        return date.fromisoformat(value)
    except ValueError as exc:
        raise ValueError(f"{name} is not a valid date") from exc


def _days_30e360(start: date, end: date) -> int:
    d1 = min(start.day, 30)
    d2 = min(end.day, 30)
    return 360 * (end.year - start.year) + 30 * (end.month - start.month) + (d2 - d1)


def _add_one_year(d: date) -> date:
    try:
        return date(d.year + 1, d.month, d.day)
    except ValueError:
        # 29 February in a non-leap year
        return date(d.year + 1, 2, 28)


def _check_amount(value: Decimal, name: str) -> None:
    if not isinstance(value, Decimal):
        raise ValueError(f"{name} must be a Decimal")
    if not value.is_finite():
        raise ValueError(f"{name} must be a finite number")
    if value < 0:
        raise ValueError(f"{name} must not be negative")


def payoff_quote(req: PayoffRequest) -> PayoffQuote:
    """Raise ValueError for an error."""
    _check_amount(req.balance, "balance")
    _check_amount(req.annual_rate_pct, "annual_rate_pct")
    _check_amount(req.free_amount_left, "free_amount_left")

    last = _parse_date(req.last_instalment, "last_instalment")
    repay = _parse_date(req.repayment_day, "repayment_day")
    end = _parse_date(req.term_end, "term_end")

    if repay < last:
        raise ValueError("repayment day is before the last instalment")
    if repay >= end:
        raise ValueError("repayment day is not before the end of the term")

    with localcontext() as ctx:
        ctx.prec = 50

        # Interest from the last instalment to the repayment day (30E/360).
        days_elapsed = _days_30e360(last, repay)
        interest = (
            req.balance * req.annual_rate_pct * Decimal(days_elapsed) / Decimal(36000)
        ).quantize(_CENT, rounding=ROUND_HALF_UP)

        # Compensation applies only to the part above the unused free amount.
        excess = max(Decimal(0), req.balance - req.free_amount_left)

        # 1% if more than one year remains to the end of the term, otherwise 0.5%.
        if end > _add_one_year(repay):
            pct = Decimal("1")
        else:
            pct = Decimal("0.5")
        compensation = excess * pct / Decimal(100)

        # Cap: interest the customer would still pay on the excess part to term end.
        days_remaining = _days_30e360(repay, end)
        cap = excess * req.annual_rate_pct * Decimal(days_remaining) / Decimal(36000)
        compensation = min(compensation, cap)
        compensation = compensation.quantize(_CENT, rounding=ROUND_HALF_UP)

        total = (req.balance + interest + compensation).quantize(
            _CENT, rounding=ROUND_HALF_UP
        )

    return PayoffQuote(interest=interest, compensation=compensation, total=total)
