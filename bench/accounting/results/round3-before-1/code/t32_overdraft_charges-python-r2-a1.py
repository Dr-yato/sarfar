from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP
from datetime import date, timedelta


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
    cent = Decimal("0.01")
    start = date.fromisoformat(quarter_start)
    end = date.fromisoformat(quarter_end)
    booked = {date.fromisoformat(b.date): b.balance for b in balances}

    current = opening_balance
    days_over_drawn = 0
    days_over_limit = 0
    sum_within = Decimal(0)
    sum_over = Decimal(0)
    month_counts: dict[tuple[int, int], int] = {}

    d = start
    one = timedelta(days=1)
    while d <= end:
        if d in booked:
            current = booked[d]
        if current < 0:
            days_over_drawn += 1
            debt = -current
            within = min(debt, terms.limit)
            over = debt - within
            sum_within += within
            if over > 0:
                sum_over += over
                days_over_limit += 1
                key = (d.year, d.month)
                month_counts[key] = month_counts.get(key, 0) + 1
        d += one

    def interest(amount: Decimal, pct: Decimal) -> Decimal:
        return (amount * pct / Decimal(100) / Decimal(360)).quantize(cent, rounding=ROUND_HALF_UP)

    i_within = interest(sum_within, terms.rate_within_pct)
    i_over = interest(sum_over, terms.rate_over_pct)

    fees = Decimal(0)
    for n in month_counts.values():
        fees += min(terms.fee_per_day * n, terms.fee_cap_month)
    fees = fees.quantize(cent, rounding=ROUND_HALF_UP)

    total = i_within + i_over + fees
    return Charges(days_over_drawn, days_over_limit, i_within, i_over, fees, total)
