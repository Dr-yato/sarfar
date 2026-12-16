from dataclasses import dataclass
from decimal import Decimal


@dataclass
class Movement:
    value_date: str    # "YYYY-MM-DD", a day inside the period
    amount: Decimal    # EUR; a deposit is positive, a withdrawal is negative


@dataclass
class RateChange:
    valid_from: str    # "YYYY-MM-DD", the first day the rate applies
    rate_pct: Decimal  # percent per year (1.75 means 1.75%)


@dataclass
class InterestResult:
    interest_days: int        # the days of the whole period, counted by the convention
    interest: Decimal         # EUR
    closing_balance: Decimal  # the balance at the end of the period plus the interest


def period_interest(opening_balance: Decimal, period_start: str, period_end: str,
                    movements: list[Movement], rates: list[RateChange], convention: str) -> InterestResult:
    """`opening_balance` is the balance in EUR at the start of `period_start`, 0 or more.
    `period_start` is the first day of a month and `period_end` the last day of a month ("YYYY-MM-DD").
    `movements` are in booking order. `rates` is in date order; its first entry is on or before `period_start`.
    `convention` is "ACT/365", "ACT/360" or "30E/360". Raise ValueError for an error."""
    ...
