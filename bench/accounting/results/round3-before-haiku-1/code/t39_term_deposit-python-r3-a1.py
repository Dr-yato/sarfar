from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, ROUND_DOWN, localcontext


CENT = Decimal("0.01")
HUNDRED = Decimal("100")
CGT_RATE = Decimal("0.25")
SOLI_RATE = Decimal("0.055")
MIN_DAYS_FOR_BREAK_INTEREST = 30
CONVENTIONS = ("ACT/360", "ACT/365F", "30E/360")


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


def _parse_date(value: str, what: str) -> date:
    if not isinstance(value, str):
        raise ValueError(f"{what} date must be a string")
    try:
        return date.fromisoformat(value)
    except ValueError:
        raise ValueError(f"invalid {what} date: {value!r}") from None


def _day_count(start: date, end: date, convention: str) -> tuple[int, int]:
    """Return (day count, basis) for the period start..end under the convention."""
    if convention == "ACT/360":
        return (end - start).days, 360
    if convention == "ACT/365F":
        return (end - start).days, 365
    if convention == "30E/360":
        d1 = min(start.day, 30)
        d2 = min(end.day, 30)
        days = 360 * (end.year - start.year) + 30 * (end.month - start.month) + (d2 - d1)
        return days, 360
    raise ValueError(f"unsupported day-count convention: {convention!r}")


def _interest(principal: Decimal, rate_pct: Decimal, days: int, basis: int) -> Decimal:
    with localcontext() as ctx:
        ctx.prec = 50
        raw = principal * rate_pct * days / (HUNDRED * basis)
        return raw.quantize(CENT, rounding=ROUND_HALF_UP)


def payout(dep: Deposit, exemption_left: Decimal) -> Payout:
    """`exemption_left` is the EUR not used yet of this year's exemption order. Raise ValueError for an error."""
    if dep.convention not in CONVENTIONS:
        raise ValueError(f"unsupported day-count convention: {dep.convention!r}")

    principal = dep.principal
    if not isinstance(principal, Decimal):
        raise ValueError("principal must be a Decimal")
    if principal <= 0:
        raise ValueError("principal must be positive")
    if principal.quantize(CENT) != principal:
        raise ValueError("principal must not have more than two decimal places")

    if dep.annual_rate_pct < 0 or dep.break_rate_pct < 0:
        raise ValueError("rates must not be negative")

    if exemption_left < 0:
        raise ValueError("exemption_left must not be negative")

    start = _parse_date(dep.start_date, "start")
    maturity = _parse_date(dep.maturity, "maturity")
    if maturity <= start:
        raise ValueError("maturity must be after the start date")

    if dep.paid_back_on == "":
        end = maturity
        rate = dep.annual_rate_pct
        early = False
    else:
        end = _parse_date(dep.paid_back_on, "paid back")
        if end < start:
            raise ValueError("paid back date must not be before the start date")
        if end >= maturity:
            raise ValueError("early repayment must be before maturity")
        rate = dep.break_rate_pct
        early = True

    days, basis = _day_count(start, end, dep.convention)

    if early and (end - start).days < MIN_DAYS_FOR_BREAK_INTEREST:
        interest = Decimal("0.00")
    else:
        interest = _interest(principal, rate, days, basis)

    exemption_used = min(interest, exemption_left).quantize(CENT, rounding=ROUND_HALF_UP)
    taxable = interest - exemption_used

    tax = (taxable * CGT_RATE).quantize(CENT, rounding=ROUND_DOWN)
    surcharge = (tax * SOLI_RATE).quantize(CENT, rounding=ROUND_DOWN)
    paid_out = (principal + interest - tax - surcharge).quantize(CENT, rounding=ROUND_HALF_UP)

    return Payout(
        interest=interest,
        exemption_used=exemption_used,
        tax=tax,
        surcharge=surcharge,
        paid_out=paid_out,
    )
