from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class PayoffRequest:
    balance: Decimal
    annual_rate_pct: Decimal
    last_instalment: str
    repayment_day: str
    term_end: str
    free_amount_left: Decimal


@dataclass
class PayoffQuote:
    interest: Decimal
    compensation: Decimal
    total: Decimal


CENT = Decimal("0.01")


def days_30e(a: date, b: date) -> int:
    return (b.year - a.year) * 360 + (b.month - a.month) * 30 + min(b.day, 30) - min(a.day, 30)


def interest_on(base: Decimal, pct: Decimal, days: int) -> Decimal:
    return (base * pct * days / 36000).quantize(CENT, rounding=ROUND_HALF_UP)


def payoff_quote(req: PayoffRequest) -> PayoffQuote:
    last = date.fromisoformat(req.last_instalment)
    pay = date.fromisoformat(req.repayment_day)
    end = date.fromisoformat(req.term_end)
    if pay < last or pay >= end:
        raise ValueError("not an early repayment")
    interest = interest_on(req.balance, req.annual_rate_pct, days_30e(last, pay))
    base = max(req.balance - req.free_amount_left, Decimal("0"))
    one_year_on = pay.replace(year=pay.year + 1)
    pct = Decimal("1") if end > one_year_on else Decimal("0.5")
    by_law = (base * pct / 100).quantize(CENT, rounding=ROUND_HALF_UP)
    lost_interest = interest_on(base, req.annual_rate_pct, days_30e(pay, end))
    comp = min(by_law, lost_interest)
    return PayoffQuote(interest, comp, req.balance + interest + comp)
