from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal
from decimal import ROUND_HALF_UP, localcontext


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
    zero = Decimal(0)
    hundred = Decimal(100)
    year_days = Decimal(360)

    with localcontext() as ctx:
        ctx.prec = 50

        start = date.fromisoformat(quarter_start)
        end = date.fromisoformat(quarter_end)

        booked: dict[date, Decimal] = {}
        for entry in balances:
            booked[date.fromisoformat(entry.date)] = entry.balance

        current = opening_balance
        days_overdrawn = 0
        days_over_limit = 0
        units_within = zero   # sum over days of EUR overdrawn up to the limit
        units_over = zero     # sum over days of EUR overdrawn above the limit
        over_days_by_month: dict[tuple[int, int], int] = {}

        day = start
        while day <= end:
            if day in booked:
                current = booked[day]

            if current < zero:
                days_overdrawn += 1
                overdrawn = -current
                over_part = max(overdrawn - terms.limit, zero)
                within_part = overdrawn - over_part
                units_within += within_part
                units_over += over_part

                if over_part > zero:
                    days_over_limit += 1
                    key = (day.year, day.month)
                    over_days_by_month[key] = over_days_by_month.get(key, 0) + 1

            day += timedelta(days=1)

        interest_within = (units_within * terms.rate_within_pct / hundred / year_days).quantize(
            cent, rounding=ROUND_HALF_UP)
        interest_over = (units_over * terms.rate_over_pct / hundred / year_days).quantize(
            cent, rounding=ROUND_HALF_UP)

        fees = zero
        for count in over_days_by_month.values():
            monthly = Decimal(count) * terms.fee_per_day
            fees += min(monthly, terms.fee_cap_month)

        total = (interest_within + interest_over + fees).quantize(cent, rounding=ROUND_HALF_UP)

        return Charges(
            days_overdrawn=days_overdrawn,
            days_over_limit=days_over_limit,
            interest_within=interest_within,
            interest_over=interest_over,
            fees=fees,
            total=total,
        )
