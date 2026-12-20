from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, ROUND_DOWN


@dataclass
class Deposit:
    principal: Decimal
    annual_rate_pct: Decimal
    break_rate_pct: Decimal
    start_date: str
    maturity: str
    convention: str
    paid_back_on: str


@dataclass
class Payout:
    interest: Decimal
    exemption_used: Decimal
    tax: Decimal
    surcharge: Decimal
    paid_out: Decimal


CENT = Decimal("0.01")


def days_and_basis(conv: str, a: date, b: date) -> tuple[int, int]:
    if conv == "ACT/360":
        return (b - a).days, 360
    if conv == "ACT/365F":
        return (b - a).days, 365
    if conv == "30E/360":
        return (b.year - a.year) * 360 + (b.month - a.month) * 30 + min(b.day, 30) - min(a.day, 30), 360
    raise ValueError(f"unsupported convention {conv}")


def payout(dep: Deposit, exemption_left: Decimal) -> Payout:
    start = date.fromisoformat(dep.start_date)
    end = date.fromisoformat(dep.maturity)
    pct = dep.annual_rate_pct
    days_and_basis(dep.convention, start, end)   # rejects an unknown convention in every case
    if dep.paid_back_on:
        end = date.fromisoformat(dep.paid_back_on)
        pct = dep.break_rate_pct
    days, basis = days_and_basis(dep.convention, start, end)
    if dep.paid_back_on and (end - start).days < 30:
        interest = Decimal("0.00")
    else:
        interest = (dep.principal * pct * days / (basis * 100)).quantize(CENT, rounding=ROUND_HALF_UP)
    used = min(interest, exemption_left)
    taxable = interest - used
    tax = (taxable * Decimal("0.25")).quantize(CENT, rounding=ROUND_DOWN)
    surcharge = (tax * Decimal("0.055")).quantize(CENT, rounding=ROUND_DOWN)
    return Payout(interest, used, tax, surcharge, dep.principal + interest - tax - surcharge)
