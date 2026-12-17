from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_DOWN, ROUND_HALF_UP, localcontext
import re


@dataclass
class Deposit:
    principal: Decimal          # EUR
    annual_rate_pct: Decimal    # agreed rate, e.g. 3.0 for 3% a year
    break_rate_pct: Decimal     # rate paid when the deposit is broken
    start_date: str             # "YYYY-MM-DD"
    maturity: str               # "YYYY-MM-DD"
    convention: str             # day-count convention, e.g. "ACT/360"
    paid_back_on: str           # "YYYY-MM-DD" when broken early, "" when held to maturity


@dataclass
class Payout:
    interest: Decimal
    exemption_used: Decimal
    tax: Decimal
    surcharge: Decimal
    paid_out: Decimal


_CENT = Decimal("0.01")
_CGT_RATE = Decimal("0.25")
_SOLI_RATE = Decimal("0.055")
_BASIS = {"ACT/360": 360, "ACT/365F": 365, "30E/360": 360}
_DATE_RE = re.compile(r"\d{4}-\d{2}-\d{2}")


def _parse_date(value: object, field: str) -> date:
    if not isinstance(value, str) or not _DATE_RE.fullmatch(value):
        raise ValueError(f"{field}: invalid date {value!r}")
    try:
        return date.fromisoformat(value)
    except ValueError as exc:
        raise ValueError(f"{field}: invalid date {value!r}") from exc


def _days_30e360(d1: date, d2: date) -> int:
    y1, m1, day1 = d1.year, d1.month, d1.day
    y2, m2, day2 = d2.year, d2.month, d2.day
    if day1 == 31:
        day1 = 30
    if day2 == 31:
        day2 = 30
    return 360 * (y2 - y1) + 30 * (m2 - m1) + (day2 - day1)


def _day_count(convention: str, start: date, end: date) -> int:
    if convention == "30E/360":
        return _days_30e360(start, end)
    return (end - start).days


def _check_decimal(value: object, field: str) -> Decimal:
    if not isinstance(value, Decimal) or not value.is_finite():
        raise ValueError(f"{field} must be a finite Decimal")
    return value


def payout(dep: Deposit, exemption_left: Decimal) -> Payout:
    """`exemption_left` is the EUR not used yet of this year's exemption order. Raise ValueError for an error."""
    if dep.convention not in _BASIS:
        raise ValueError(f"unsupported day-count convention: {dep.convention!r}")

    principal = _check_decimal(dep.principal, "principal")
    agreed_rate = _check_decimal(dep.annual_rate_pct, "annual_rate_pct")
    break_rate = _check_decimal(dep.break_rate_pct, "break_rate_pct")
    exemption = _check_decimal(exemption_left, "exemption_left")

    if principal <= 0:
        raise ValueError("principal must be positive")
    if agreed_rate < 0 or break_rate < 0:
        raise ValueError("rates must not be negative")
    if exemption < 0:
        raise ValueError("exemption_left must not be negative")

    start = _parse_date(dep.start_date, "start_date")
    maturity = _parse_date(dep.maturity, "maturity")
    if start >= maturity:
        raise ValueError("start_date must be before maturity")

    if not isinstance(dep.paid_back_on, str):
        raise ValueError("paid_back_on must be a string")

    with localcontext() as ctx:
        ctx.prec = 60

        if dep.paid_back_on == "":
            broken = False
            end = maturity
            rate = agreed_rate
        else:
            broken = True
            end = _parse_date(dep.paid_back_on, "paid_back_on")
            if end < start or end >= maturity:
                raise ValueError("paid_back_on must be on or after start_date and before maturity")
            rate = break_rate

        if broken and (end - start).days < 30:
            interest = Decimal("0.00")
        else:
            days = _day_count(dep.convention, start, end)
            basis = _BASIS[dep.convention]
            raw = principal * rate * days / (Decimal(100) * basis)
            interest = raw.quantize(_CENT, rounding=ROUND_HALF_UP)

        exemption_used = min(interest, exemption).quantize(_CENT, rounding=ROUND_HALF_UP)
        taxable = interest - exemption_used

        tax = (taxable * _CGT_RATE).quantize(_CENT, rounding=ROUND_DOWN)
        surcharge = (tax * _SOLI_RATE).quantize(_CENT, rounding=ROUND_DOWN)
        paid_out = (principal + interest - tax - surcharge).quantize(_CENT, rounding=ROUND_HALF_UP)

    return Payout(
        interest=interest,
        exemption_used=exemption_used,
        tax=tax,
        surcharge=surcharge,
        paid_out=paid_out,
    )
