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


_CENT = Decimal("0.01")
_CONVENTIONS = ("ACT/360", "ACT/365F", "30E/360")


def _parse(s: str) -> date:
    if not isinstance(s, str) or len(s) != 10 or s[4] != "-" or s[7] != "-":
        raise ValueError(f"invalid date: {s!r}")
    try:
        return date.fromisoformat(s)
    except ValueError:
        raise ValueError(f"invalid date: {s!r}")


def _days_and_basis(conv: str, d1: date, d2: date):
    if conv == "ACT/360":
        return (d2 - d1).days, 360
    if conv == "ACT/365F":
        return (d2 - d1).days, 365
    a = min(d1.day, 30)
    b = min(d2.day, 30)
    days = 360 * (d2.year - d1.year) + 30 * (d2.month - d1.month) + (b - a)
    return days, 360


def payout(dep: Deposit, exemption_left: Decimal) -> Payout:
    """`exemption_left` is the EUR not used yet of this year's exemption order. Raise ValueError for an error."""
    if dep.convention not in _CONVENTIONS:
        raise ValueError(f"unsupported convention: {dep.convention!r}")
    for v in (dep.principal, dep.annual_rate_pct, dep.break_rate_pct, exemption_left):
        if not isinstance(v, Decimal) or not v.is_finite():
            raise ValueError("invalid amount")
    if dep.principal < 0:
        raise ValueError("negative principal")
    if exemption_left < 0:
        raise ValueError("negative exemption")

    start = _parse(dep.start_date)
    maturity = _parse(dep.maturity)
    if maturity <= start:
        raise ValueError("maturity must be after start date")

    early = False
    end = maturity
    if dep.paid_back_on:
        pb = _parse(dep.paid_back_on)
        if pb < start:
            raise ValueError("paid back before start date")
        if pb > maturity:
            raise ValueError("paid back after maturity")
        if pb < maturity:
            early = True
            end = pb

    rate = dep.break_rate_pct if early else dep.annual_rate_pct
    if rate < 0:
        raise ValueError("negative rate")

    if early and (end - start).days < 30:
        interest = Decimal("0.00")
    else:
        days, basis = _days_and_basis(dep.convention, start, end)
        with localcontext() as ctx:
            ctx.prec = 60
            raw = dep.principal * rate * days / Decimal(100) / Decimal(basis)
            interest = raw.quantize(_CENT, rounding=ROUND_HALF_UP)

    used = min(interest, exemption_left)
    taxable = interest - used
    with localcontext() as ctx:
        ctx.prec = 60
        tax = (taxable * Decimal("0.25")).quantize(_CENT, rounding=ROUND_DOWN)
        surcharge = (tax * Decimal("0.055")).quantize(_CENT, rounding=ROUND_DOWN)
    paid = dep.principal + interest - tax - surcharge
    return Payout(
        interest=interest,
        exemption_used=used,
        tax=tax,
        surcharge=surcharge,
        paid_out=paid,
    )
