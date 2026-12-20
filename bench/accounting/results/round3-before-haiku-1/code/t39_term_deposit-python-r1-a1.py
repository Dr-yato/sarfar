from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, ROUND_DOWN, localcontext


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


CENT = Decimal("0.01")
HUNDRED = Decimal("100")
CGT_RATE = Decimal("0.25")
SOLI_RATE = Decimal("0.055")
MIN_BREAK_DAYS = 30
SUPPORTED_CONVENTIONS = ("ACT/360", "ACT/365F", "30E/360")


def _parse_date(value: str, field: str) -> date:
    if not isinstance(value, str) or len(value) != 10 or value[4] != "-" or value[7] != "-":
        raise ValueError(f"{field} must be a date in YYYY-MM-DD form")
    try:
        return date.fromisoformat(value)
    except ValueError as exc:
        raise ValueError(f"{field} is not a valid date: {value!r}") from exc


def _check_decimal(value, field: str) -> None:
    if not isinstance(value, Decimal):
        raise ValueError(f"{field} must be a Decimal")
    if not value.is_finite():
        raise ValueError(f"{field} must be finite")


def _day_count(start: date, end: date, convention: str) -> tuple[int, int]:
    """Return (day count, year basis) for the convention."""
    if convention == "ACT/360":
        return (end - start).days, 360
    if convention == "ACT/365F":
        return (end - start).days, 365
    # 30E/360 (Eurobond basis): every day-of-month 31 is treated as 30.
    d1 = min(start.day, 30)
    d2 = min(end.day, 30)
    days = 360 * (end.year - start.year) + 30 * (end.month - start.month) + (d2 - d1)
    return days, 360


def payout(dep: Deposit, exemption_left: Decimal) -> Payout:
    """`exemption_left` is the EUR not used yet of this year's exemption order. Raise ValueError for an error."""
    _check_decimal(dep.principal, "principal")
    _check_decimal(dep.annual_rate_pct, "annual_rate_pct")
    _check_decimal(dep.break_rate_pct, "break_rate_pct")
    _check_decimal(exemption_left, "exemption_left")

    if dep.principal <= 0:
        raise ValueError("principal must be positive")
    if dep.annual_rate_pct < 0 or dep.break_rate_pct < 0:
        raise ValueError("rates must not be negative")
    if exemption_left < 0:
        raise ValueError("exemption_left must not be negative")
    if dep.convention not in SUPPORTED_CONVENTIONS:
        raise ValueError(f"unsupported day-count convention: {dep.convention!r}")

    start = _parse_date(dep.start_date, "start_date")
    maturity = _parse_date(dep.maturity, "maturity")
    if maturity <= start:
        raise ValueError("maturity must be after the start date")

    with localcontext() as ctx:
        ctx.prec = 60

        if dep.paid_back_on == "":
            end = maturity
            rate_pct = dep.annual_rate_pct
            calendar_days = (end - start).days
            interest_is_zero = False
        else:
            end = _parse_date(dep.paid_back_on, "paid_back_on")
            if end < start:
                raise ValueError("paid_back_on must not be before the start date")
            if end >= maturity:
                raise ValueError("paid_back_on must be before maturity")
            rate_pct = dep.break_rate_pct
            calendar_days = (end - start).days
            interest_is_zero = calendar_days < MIN_BREAK_DAYS

        if interest_is_zero:
            interest = Decimal("0").quantize(CENT, rounding=ROUND_HALF_UP)
        else:
            days, basis = _day_count(start, end, dep.convention)
            raw = dep.principal * (rate_pct / HUNDRED) * Decimal(days) / Decimal(basis)
            interest = raw.quantize(CENT, rounding=ROUND_HALF_UP)

        exemption_used = min(interest, exemption_left)
        taxable = interest - exemption_used

        tax = (taxable * CGT_RATE).quantize(CENT, rounding=ROUND_DOWN)
        surcharge = (tax * SOLI_RATE).quantize(CENT, rounding=ROUND_DOWN)
        paid_out = dep.principal + interest - tax - surcharge

    return Payout(
        interest=interest,
        exemption_used=exemption_used,
        tax=tax,
        surcharge=surcharge,
        paid_out=paid_out,
    )
