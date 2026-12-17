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


_CENT = Decimal("0.01")
_TAX_RATE = Decimal("0.25")
_SURCHARGE_RATE = Decimal("0.055")
_CONVENTIONS = ("ACT/360", "ACT/365F", "30E/360")
_MIN_BREAK_DAYS = 30
_DATE_RE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")


def _parse_date(text: str, field: str) -> date:
    if not isinstance(text, str) or not _DATE_RE.fullmatch(text):
        raise ValueError(f"{field} must be YYYY-MM-DD: {text!r}")
    try:
        return date.fromisoformat(text)
    except ValueError:
        raise ValueError(f"{field} is not a valid date: {text!r}") from None


def _accrued_interest(
    principal: Decimal,
    rate_pct: Decimal,
    start: date,
    end: date,
    convention: str,
) -> Decimal:
    """Simple interest from start up to end under the given convention, rounded to the cent."""
    if convention == "30E/360":
        d1 = min(start.day, 30)
        d2 = min(end.day, 30)
        days = (end.year - start.year) * 360 + (end.month - start.month) * 30 + (d2 - d1)
        basis = 360
    else:
        days = (end - start).days
        basis = 360 if convention == "ACT/360" else 365

    with localcontext() as ctx:
        ctx.prec = 50
        raw = principal * rate_pct * days / (Decimal(100) * basis)
        return raw.quantize(_CENT, rounding=ROUND_HALF_UP)


def payout(dep: Deposit, exemption_left: Decimal) -> Payout:
    """`exemption_left` is the EUR not used yet of this year's exemption order. Raise ValueError for an error."""
    if dep.principal <= 0:
        raise ValueError("principal must be positive")
    if dep.annual_rate_pct < 0 or dep.break_rate_pct < 0:
        raise ValueError("rates must not be negative")
    if exemption_left < 0:
        raise ValueError("exemption_left must not be negative")
    if dep.convention not in _CONVENTIONS:
        raise ValueError(f"unsupported day-count convention: {dep.convention!r}")

    start = _parse_date(dep.start_date, "start_date")
    maturity = _parse_date(dep.maturity, "maturity")
    if maturity <= start:
        raise ValueError("maturity must be after start_date")

    if dep.paid_back_on == "":
        interest = _accrued_interest(
            dep.principal, dep.annual_rate_pct, start, maturity, dep.convention
        )
    else:
        paid_back = _parse_date(dep.paid_back_on, "paid_back_on")
        if paid_back < start or paid_back > maturity:
            raise ValueError("paid_back_on must be between start_date and maturity")

        if paid_back == maturity:
            # Repaid on the maturity date: same as holding to maturity.
            interest = _accrued_interest(
                dep.principal, dep.annual_rate_pct, start, maturity, dep.convention
            )
        elif (paid_back - start).days < _MIN_BREAK_DAYS:
            # Repaid less than 30 calendar days after placement: no interest.
            interest = Decimal("0.00")
        else:
            interest = _accrued_interest(
                dep.principal, dep.break_rate_pct, start, paid_back, dep.convention
            )

    exemption_used = min(interest, exemption_left).quantize(_CENT, rounding=ROUND_DOWN)
    taxable = interest - exemption_used

    tax = (taxable * _TAX_RATE).quantize(_CENT, rounding=ROUND_DOWN)
    surcharge = (tax * _SURCHARGE_RATE).quantize(_CENT, rounding=ROUND_DOWN)

    paid_out = (dep.principal + interest - tax - surcharge).quantize(
        _CENT, rounding=ROUND_HALF_UP
    )

    return Payout(
        interest=interest,
        exemption_used=exemption_used,
        tax=tax,
        surcharge=surcharge,
        paid_out=paid_out,
    )
