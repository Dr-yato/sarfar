from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal, ROUND_HALF_UP, localcontext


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
    start = date.fromisoformat(quarter_start)
    end = date.fromisoformat(quarter_end)
    booked = {date.fromisoformat(b.date): b.balance for b in balances}

    # Apply bookings before the quarter start (defensive) to the opening balance.
    current = opening_balance
    for d in sorted(booked):
        if d < start:
            current = booked[d]

    cent = Decimal("0.01")
    sum_within = Decimal(0)
    sum_over = Decimal(0)
    days_overdrawn = 0
    days_over_limit = 0
    month_days: dict[tuple[int, int], int] = {}

    d = start
    while d <= end:
        if d in booked:
            current = booked[d]
        if current < 0:
            overdraft = -current
            days_overdrawn += 1
            within = min(overdraft, terms.limit)
            excess = overdraft - within
            sum_within += within
            if excess > 0:
                sum_over += excess
                days_over_limit += 1
                key = (d.year, d.month)
                month_days[key] = month_days.get(key, 0) + 1
        d += timedelta(days=1)

    with localcontext() as ctx:
        ctx.prec = 60
        interest_within = (sum_within * terms.rate_within_pct / Decimal(36000)).quantize(
            cent, rounding=ROUND_HALF_UP)
        interest_over = (sum_over * terms.rate_over_pct / Decimal(36000)).quantize(
            cent, rounding=ROUND_HALF_UP)
        fees = Decimal(0)
        for n in month_days.values():
            fees += min(terms.fee_per_day * n, terms.fee_cap_month)
        fees = fees.quantize(cent, rounding=ROUND_HALF_UP)
        total = interest_within + interest_over + fees

    return Charges(
        days_overdrawn=days_overdrawn,
        days_over_limit=days_over_limit,
        interest_within=interest_within,
        interest_over=interest_over,
        fees=fees,
        total=total,
    )
