from dataclasses import dataclass
from decimal import Decimal


@dataclass
class MonthRevenue:
    month: str        # "YYYY-MM"
    revenue: Decimal


@dataclass
class Schedule:
    months: list[MonthRevenue]   # in calendar order
    refund: Decimal


def revenue_schedule(invoice: Decimal, period_start: str, period_end: str, last_service_day: str) -> Schedule:
    """`invoice` is the net invoice amount in EUR, always positive. Dates are "YYYY-MM-DD";
    `period_end` is the last day of the service period. `last_service_day` is "" when the
    customer did not cancel."""
    ...
