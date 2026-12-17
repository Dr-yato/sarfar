from dataclasses import dataclass
from decimal import Decimal
from datetime import date, timedelta
from fractions import Fraction


@dataclass
class DayBalance:
    date: str         # "YYYY-MM-DD", a day of the quarter on which something was booked
    balance: Decimal  # EUR, the closing balance of that day; negative when the account is overdrawn


@dataclass
class Terms:
    limit: Decimal            # EUR, the agreed overdraft limit, 0 or more (5000.00: the account may go down to -5,000.00)
    rate_within_pct: Decimal  # percent per year on the overdraft up to the limit
    rate_over_pct: Decimal    # percent per year on the part above the limit
    fee_per_day: Decimal      # EUR, for each day the account closes over the limit
    fee_cap_month: Decimal    # EUR, the most that these fees can come to in one calendar month


@dataclass
class Charges:
    days_overdrawn: int       # days that closed with a balance below zero
    days_over_limit: int      # days that closed over the limit
    interest_within: Decimal  # EUR
    interest_over: Decimal    # EUR
    fees: Decimal             # EUR
    total: Decimal            # EUR


def _interest(amount_days: Decimal, rate_pct: Decimal) -> Decimal:
    frac = Fraction(amount_days) * Fraction(rate_pct) / Fraction(36000)
    cents = frac * 100
    n = (cents + Fraction(1, 2)).__floor__()
    return Decimal(n).scaleb(-2)


def overdraft_charges(opening_balance: Decimal, quarter_start: str, quarter_end: str,
                      balances: list[DayBalance], terms: Terms) -> Charges:
    start = date.fromisoformat(quarter_start)
    end = date.fromisoformat(quarter_end)
    by_date = {}
    current = opening_balance
    for e in sorted(balances, key=lambda x: x.date):
        d = date.fromisoformat(e.date)
        if d < start:
            current = e.balance
        elif d <= end:
            by_date[d] = e.balance

    sum_within = Decimal(0)
    sum_over = Decimal(0)
    days_od = 0
    days_over = 0
    month_over: dict[tuple[int, int], int] = {}

    d = start
    one = timedelta(days=1)
    while d <= end:
        if d in by_date:
            current = by_date[d]
        if current < 0:
            od = -current
            days_od += 1
            within = min(od, terms.limit)
            over = od - within
            sum_within += within
            if od > terms.limit:
                days_over += 1
                sum_over += over
                key = (d.year, d.month)
                month_over[key] = month_over.get(key, 0) + 1
        d += one

    interest_within = _interest(sum_within, terms.rate_within_pct)
    interest_over = _interest(sum_over, terms.rate_over_pct)
    fees = Decimal(0)
    for cnt in month_over.values():
        fees += min(terms.fee_per_day * cnt, terms.fee_cap_month)
    total = interest_within + interest_over + fees
    return Charges(days_od, days_over, interest_within, interest_over, fees, total)
