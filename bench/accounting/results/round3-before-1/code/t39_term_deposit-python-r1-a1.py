import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, ROUND_DOWN

_CENT = Decimal("0.01")
_DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")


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


def _days(conv: str, d1: date, d2: date) -> tuple[int, int]:
    """Return (day count, year basis)."""
    if conv == "ACT/360":
        return (d2 - d1).days, 360
    if conv == "ACT/365F":
        return (d2 - d1).days, 365
    if conv == "30E/360":
        a = min(d1.day, 30)
        b = min(d2.day, 30)
        n = 360 * (d2.year - d1.year) + 30 * (d2.month - d1.month) + (b - a)
        return n, 360
    raise ValueError(f"unsupported convention: {conv!r}")


def payout(dep: Deposit, exemption_left: Decimal) -> Payout:
    """`exemption_left` is the EUR not used yet of this year's exemption order. Raise ValueError for an error."""
    if dep.convention not in ("ACT/360", "ACT/365F", "30E/360"):
        raise ValueError(f"unsupported convention: {dep.convention!r}")
    if not isinstance(dep.principal, Decimal) or not dep.principal.is_finite() or dep.principal < 0:
        raise ValueError("invalid principal")
    for r in (dep.annual_rate_pct, dep.break_rate_pct):
        if not isinstance(r, Decimal) or not r.is_finite() or r < 0:
            raise ValueError("invalid rate")
    if not isinstance(exemption_left, Decimal) or not exemption_left.is_finite() or exemption_left < 0:
        raise ValueError("invalid exemption")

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
        broken = end < maturity
    else:
        end = maturity
        broken = False

    if broken:
        rate = dep.break_rate_pct
        if (end - start).days < 30:
            interest = Decimal("0.00")
        else:
            n, basis = _days(dep.convention, start, end)
            interest = (dep.principal * rate / Decimal(100) * n / basis)
    else:
        rate = dep.annual_rate_pct
        n, basis = _days(dep.convention, start, end)
        interest = (dep.principal * rate / Decimal(100) * n / basis)

    if interest != 0:
        from decimal import localcontext
        with localcontext() as ctx:
            ctx.prec = 60
            n_, basis_ = (0, 1)
    # recompute exactly with high precision
    from decimal import localcontext
    with localcontext() as ctx:
        ctx.prec = 60
        if broken and (end - start).days < 30:
            raw = Decimal(0)
        else:
            n, basis = _days(dep.convention, start, end)
            raw = dep.principal * rate / Decimal(100) * Decimal(n) / Decimal(basis)
        interest = raw.quantize(_CENT, rounding=ROUND_HALF_UP)

        used = min(interest, exemption_left)
        taxable = interest - used
        tax = (taxable * Decimal("0.25")).quantize(_CENT, rounding=ROUND_DOWN)
        surcharge = (tax * Decimal("0.055")).quantize(_CENT, rounding=ROUND_DOWN)
        paid = dep.principal + interest - tax - surcharge

    return Payout(
        interest=interest,
        exemption_used=used.quantize(_CENT),
        tax=tax,
        surcharge=surcharge,
        paid_out=paid,
    )
