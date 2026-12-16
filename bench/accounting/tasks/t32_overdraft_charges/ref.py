from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal, ROUND_HALF_UP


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


def overdraft_charges(opening_balance: Decimal, quarter_start: str, quarter_end: str,
                      balances: list[DayBalance], terms: Terms) -> Charges:
    """`opening_balance` is the closing balance in EUR of the last day before the quarter.
    `quarter_start` and `quarter_end` are the first and the last day of the quarter ("YYYY-MM-DD").
    `balances` is in date order, with at most one entry per day."""
    booked = {date.fromisoformat(b.date): b.balance for b in balances}
    day, last = date.fromisoformat(quarter_start), date.fromisoformat(quarter_end)
    balance = opening_balance
    days_overdrawn = days_over = 0
    sum_within = sum_over = Decimal(0)   # the overdrawn euros of all days, per rate
    month_fees = {}                      # (year, month) -> fees before the cap
    while day <= last:
        balance = booked.get(day, balance)
        if balance < 0:
            days_overdrawn += 1
            overdraft = -balance
            sum_within += min(overdraft, terms.limit)
            if overdraft > terms.limit:
                days_over += 1
                sum_over += overdraft - terms.limit
                key = (day.year, day.month)
                month_fees[key] = month_fees.get(key, Decimal(0)) + terms.fee_per_day
        day += timedelta(days=1)
    cent = Decimal("0.01")
    interest_within = (sum_within * terms.rate_within_pct / 36000).quantize(cent, rounding=ROUND_HALF_UP)
    interest_over = (sum_over * terms.rate_over_pct / 36000).quantize(cent, rounding=ROUND_HALF_UP)
    fees = sum((min(f, terms.fee_cap_month) for f in month_fees.values()), Decimal("0.00"))
    return Charges(days_overdrawn, days_over, interest_within, interest_over, fees,
                   interest_within + interest_over + fees)
