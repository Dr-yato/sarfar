from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal, ROUND_HALF_UP, localcontext
from decimal import Decimal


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


_CENT = Decimal("0.01")
_DAY_BASIS_PCT = Decimal(36000)  # 100 percent times 360 days


def _to_cents(amount: Decimal) -> Decimal:
    return amount.quantize(_CENT, rounding=ROUND_HALF_UP)


def overdraft_charges(opening_balance: Decimal, quarter_start: str, quarter_end: str,
                      balances: list[DayBalance], terms: Terms) -> Charges:
    """`opening_balance` is the closing balance in EUR of the last day before the quarter.
    `quarter_start` and `quarter_end` are the first and the last day of the quarter ("YYYY-MM-DD").
    `balances` is in date order, with at most one entry per day."""
    with localcontext() as ctx:
        ctx.prec = 60

        start = date.fromisoformat(quarter_start)
        end = date.fromisoformat(quarter_end)
        if end < start:
            raise ValueError("quarter_end is before quarter_start")

        booked: dict[date, Decimal] = {}
        for entry in balances:
            booked[date.fromisoformat(entry.date)] = entry.balance

        current = opening_balance
        within_numerator = Decimal(0)   # sum of (EUR within limit) * (percent), divided once at the end
        over_numerator = Decimal(0)     # sum of (EUR above limit) * (percent), divided once at the end
        days_overdrawn = 0
        days_over_limit = 0
        over_limit_days_by_month: dict[tuple[int, int], int] = {}

        day = start
        while day <= end:
            if day in booked:
                current = booked[day]

            if current < 0:
                days_overdrawn += 1
                owed = -current
                within_amount = min(owed, terms.limit)
                over_amount = owed - within_amount
                within_numerator += within_amount * terms.rate_within_pct
                over_numerator += over_amount * terms.rate_over_pct

                if owed > terms.limit:
                    days_over_limit += 1
                    key = (day.year, day.month)
                    over_limit_days_by_month[key] = over_limit_days_by_month.get(key, 0) + 1

            day += timedelta(days=1)

        interest_within = _to_cents(within_numerator / _DAY_BASIS_PCT)
        interest_over = _to_cents(over_numerator / _DAY_BASIS_PCT)

        fees = Decimal(0)
        for count in over_limit_days_by_month.values():
            fees += min(count * terms.fee_per_day, terms.fee_cap_month)
        fees = _to_cents(fees)

        total = interest_within + interest_over + fees

        return Charges(
            days_overdrawn=days_overdrawn,
            days_over_limit=days_over_limit,
            interest_within=interest_within,
            interest_over=interest_over,
            fees=fees,
            total=total,
        )
