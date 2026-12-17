import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, ROUND_DOWN, localcontext

_DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")
_CENT = Decimal("0.01")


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
    if not isinstance(s, str) or not _DATE_RE.match(s):
        raise ValueError(f"invalid date: {s!r}")
    try:
        return date.fromisoformat(s)
    except ValueError:
        raise ValueError(f"invalid date: {s!r}")


def _dec(v, name: str) -> Decimal:
    if not isinstance(v, Decimal) or not v.is_finite():
        raise ValueError(f"invalid {name}")
    return v


def _days_and_basis(conv: str, d1: date, d2: date):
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
    principal = _dec(dep.principal, "principal")
    rate = _dec(dep.annual_rate_pct, "annual rate")
    brate = _dec(dep.break_rate_pct, "break rate")
    exemption = _dec(exemption_left, "exemption")
    if principal <= 0:
        raise ValueError("principal must be positive")
    if rate < 0 or brate < 0:
        raise ValueError("rates must not be negative")
    if exemption < 0:
        raise ValueError("exemption must not be negative")
    if dep.convention not in ("ACT/360", "ACT/365F", "30E/360"):
        raise ValueError(f"unsupported convention: {dep.convention!r}")

    start = _parse(dep.start_date)
    maturity = _parse(dep.maturity)
    if maturity <= start:
        raise ValueError("maturity must be after start date")

    if dep.paid_back_on:
        end = _parse(dep.paid_back_on)
        if end < start:
            raise ValueError("paid back before start date")
        if end > maturity:
            raise ValueError("paid back after maturity")
    else:
        end = maturity

    broken = bool(dep.paid_back_on) and end < maturity
    use_rate = brate if broken else rate

    if broken and (end - start).days < 30:
        interest = Decimal("0.00")
    else:
        days, basis = _days_and_basis(dep.convention, start, end)
        with localcontext() as ctx:
            ctx.prec = 60
            raw = principal * use_rate * days / (Decimal(100) * basis)
            interest = raw.quantize(_CENT, rounding=ROUND_HALF_UP)

    used = min(interest, exemption)
    taxable = interest - used
    with localcontext() as ctx:
        ctx.prec = 60
        tax = (taxable * Decimal("0.25")).quantize(_CENT, rounding=ROUND_DOWN)
        surcharge = (tax * Decimal("0.055")).quantize(_CENT, rounding=ROUND_DOWN)
        paid = principal + interest - tax - surcharge

    return Payout(
        interest=interest,
        exemption_used=used.quantize(_CENT),
        tax=tax,
        surcharge=surcharge,
        paid_out=paid.quantize(_CENT, rounding=ROUND_HALF_UP),
    )
