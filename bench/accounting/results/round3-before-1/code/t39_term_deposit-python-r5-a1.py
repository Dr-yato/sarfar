from dataclasses import dataclass
from datetime import date, datetime
from decimal import Decimal, ROUND_HALF_UP, ROUND_DOWN, localcontext

CENT = Decimal("0.01")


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


def _parse(s: str) -> date:
    if not isinstance(s, str) or len(s) != 10:
        raise ValueError(f"invalid date: {s!r}")
    try:
        return datetime.strptime(s, "%Y-%m-%d").date()
    except ValueError:
        raise ValueError(f"invalid date: {s!r}")


def _day_count(conv: str, d1: date, d2: date):
    """Return (days, denominator)."""
    if conv == "ACT/360":
        return (d2 - d1).days, 360
    if conv == "ACT/365F":
        return (d2 - d1).days, 365
    if conv == "30E/360":
        a = min(d1.day, 30)
        b = min(d2.day, 30)
        days = 360 * (d2.year - d1.year) + 30 * (d2.month - d1.month) + (b - a)
        return days, 360
    raise ValueError(f"unsupported convention: {conv!r}")


def payout(dep: Deposit, exemption_left: Decimal) -> Payout:
    """`exemption_left` is the EUR not used yet of this year's exemption order. Raise ValueError for an error."""
    if dep.convention not in ("ACT/360", "ACT/365F", "30E/360"):
        raise ValueError(f"unsupported convention: {dep.convention!r}")
    for v in (dep.principal, dep.annual_rate_pct, dep.break_rate_pct, exemption_left):
        if not isinstance(v, Decimal) or not v.is_finite():
            raise ValueError("invalid amount")
    if dep.principal < 0:
        raise ValueError("negative principal")
    if dep.annual_rate_pct < 0 or dep.break_rate_pct < 0:
        raise ValueError("negative rate")
    if exemption_left < 0:
        raise ValueError("negative exemption")

    start = _parse(dep.start_date)
    maturity = _parse(dep.maturity)
    if maturity <= start:
        raise ValueError("maturity must be after start date")

    end = maturity
    rate = dep.annual_rate_pct
    zero_interest = False
    if dep.paid_back_on:
        pb = _parse(dep.paid_back_on)
        if pb < start:
            raise ValueError("paid back before start date")
        if pb < maturity:
            end = pb
            rate = dep.break_rate_pct
            if (pb - start).days < 30:
                zero_interest = True

    if zero_interest:
        interest = Decimal("0.00")
    else:
        days, denom = _day_count(dep.convention, start, end)
        with localcontext() as ctx:
            ctx.prec = 60
            raw = dep.principal * rate * days / (Decimal(100) * denom)
            interest = raw.quantize(CENT, rounding=ROUND_HALF_UP)

    used = min(exemption_left, interest)
    taxable = interest - used
    with localcontext() as ctx:
        ctx.prec = 60
        tax = (taxable * Decimal("0.25")).quantize(CENT, rounding=ROUND_DOWN)
        surcharge = (tax * Decimal("0.055")).quantize(CENT, rounding=ROUND_DOWN)
        paid = dep.principal + interest - tax - surcharge

    return Payout(
        interest=interest,
        exemption_used=used.quantize(CENT),
        tax=tax,
        surcharge=surcharge,
        paid_out=paid.quantize(CENT, rounding=ROUND_HALF_UP),
    )
