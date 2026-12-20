import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_DOWN, ROUND_HALF_UP, localcontext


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


_DATE_RE = re.compile(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}$")
_CENT = Decimal("0.01")
_ZERO = Decimal("0")
_HUNDRED = Decimal("100")
_CGT_RATE = Decimal("0.25")
_SURCHARGE_RATE = Decimal("0.055")
_MIN_EARLY_DAYS = 30


def _parse_date(text, label: str) -> date:
    if not isinstance(text, str) or not _DATE_RE.match(text):
        raise ValueError(f"{label}: invalid date {text!r}")
    try:
        return date.fromisoformat(text)
    except ValueError as exc:
        raise ValueError(f"{label}: invalid date {text!r}") from exc


def _basis(convention: str) -> int:
    if convention == "ACT/360":
        return 360
    if convention == "ACT/365F":
        return 365
    if convention == "30E/360":
        return 360
    raise ValueError(f"unsupported day-count convention: {convention!r}")


def _day_count(start: date, end: date, convention: str) -> int:
    if convention == "30E/360":
        d1, m1, y1 = start.day, start.month, start.year
        d2, m2, y2 = end.day, end.month, end.year
        if d1 == 31:
            d1 = 30
        if d2 == 31:
            d2 = 30
        return 360 * (y2 - y1) + 30 * (m2 - m1) + (d2 - d1)
    return (end - start).days


def _simple_interest(principal: Decimal, rate_pct: Decimal, days: int, basis: int) -> Decimal:
    with localcontext() as ctx:
        ctx.prec = 50
        raw = principal * rate_pct * Decimal(days) / (_HUNDRED * Decimal(basis))
        return raw.quantize(_CENT, rounding=ROUND_HALF_UP)


def payout(dep: Deposit, exemption_left: Decimal) -> Payout:
    """`exemption_left` is the EUR not used yet of this year's exemption order. Raise ValueError for an error."""
    basis = _basis(dep.convention)

    if dep.principal <= _ZERO:
        raise ValueError("principal must be positive")
    if dep.annual_rate_pct < _ZERO:
        raise ValueError("agreed rate must not be negative")
    if dep.break_rate_pct < _ZERO:
        raise ValueError("break rate must not be negative")
    if exemption_left < _ZERO:
        raise ValueError("exemption left must not be negative")

    start = _parse_date(dep.start_date, "start_date")
    maturity = _parse_date(dep.maturity, "maturity")
    if maturity <= start:
        raise ValueError("maturity must be after start date")

    if dep.paid_back_on == "":
        days = _day_count(start, maturity, dep.convention)
        interest = _simple_interest(dep.principal, dep.annual_rate_pct, days, basis)
    else:
        paid_back = _parse_date(dep.paid_back_on, "paid_back_on")
        if paid_back < start:
            raise ValueError("paid_back_on must not be before start date")
        if paid_back >= maturity:
            raise ValueError("paid_back_on must be before maturity for an early break")
        if (paid_back - start).days < _MIN_EARLY_DAYS:
            interest = Decimal("0.00")
        else:
            days = _day_count(start, paid_back, dep.convention)
            interest = _simple_interest(dep.principal, dep.break_rate_pct, days, basis)

    exemption_used = min(interest, exemption_left).quantize(_CENT, rounding=ROUND_DOWN)
    taxable = interest - exemption_used

    tax = (taxable * _CGT_RATE).quantize(_CENT, rounding=ROUND_DOWN)
    surcharge = (tax * _SURCHARGE_RATE).quantize(_CENT, rounding=ROUND_DOWN)

    paid_out = (dep.principal + interest - tax - surcharge).quantize(_CENT, rounding=ROUND_HALF_UP)

    return Payout(
        interest=interest,
        exemption_used=exemption_used,
        tax=tax,
        surcharge=surcharge,
        paid_out=paid_out,
    )
