import calendar
from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal


@dataclass
class StandingOrder:
    order_id: int
    amount: Decimal   # EUR, above zero
    frequency: str    # "monthly" or "quarterly"
    first_date: str   # "YYYY-MM-DD", the first due date
    last_date: str    # "YYYY-MM-DD", or "" when the order runs until further notice


@dataclass
class Credit:
    date: str         # "YYYY-MM-DD", the booking day, a working day inside the period
    amount: Decimal   # EUR, above zero


@dataclass
class Execution:
    date: str         # "YYYY-MM-DD", the day the bank runs the order
    order_id: int
    amount: Decimal   # EUR
    status: str       # "EXECUTED" or "SKIPPED"


@dataclass
class Forecast:
    executions: list[Execution]
    total_executed: Decimal   # EUR
    total_skipped: Decimal    # EUR
    closing_balance: Decimal  # EUR, the balance at the end of the period


def _month_index(d: date) -> int:
    return d.year * 12 + (d.month - 1)


def _month_date(idx: int, anchor_day: int) -> date:
    """Due date in the month with the given index; falls back to the last day of the month."""
    year, month0 = divmod(idx, 12)
    last_day = calendar.monthrange(year, month0 + 1)[1]
    return date(year, month0 + 1, min(anchor_day, last_day))


def _execution_day(due: date) -> date:
    """Weekend due dates are run on the following Monday."""
    wd = due.weekday()
    if wd == 5:  # Saturday
        return due + timedelta(days=2)
    if wd == 6:  # Sunday
        return due + timedelta(days=1)
    return due


def forecast_orders(opening_balance: Decimal, period_start: str, period_end: str,
                    orders: list[StandingOrder], credits: list[Credit]) -> Forecast:
    """`opening_balance` is the balance in EUR at the start of the period, 0 or more.
    `period_start` and `period_end` are the first and the last day of the period ("YYYY-MM-DD").
    `credits` are the expected incoming payments, in date order."""
    ps = date.fromisoformat(period_start)
    pe = date.fromisoformat(period_end)
    if pe < ps:
        raise ValueError("period_end is before period_start")

    ps_idx = _month_index(ps)
    pe_idx = _month_index(pe)

    # Collect every run (execution day, list position, order) inside the period.
    runs = []
    for i, order in enumerate(orders):
        if order.frequency == "monthly":
            step = 1
        elif order.frequency == "quarterly":
            step = 3
        else:
            raise ValueError(f"unknown frequency: {order.frequency!r}")

        first = date.fromisoformat(order.first_date)
        last = date.fromisoformat(order.last_date) if order.last_date else None
        first_idx = _month_index(first)

        # Start a little before the period so weekend-shifted runs that land inside it are kept.
        k = max(0, (ps_idx - 2 - first_idx) // step)
        while True:
            idx = first_idx + k * step
            if idx > pe_idx:
                break
            due = _month_date(idx, first.day)
            k += 1
            if last is not None and due > last:
                break  # due dates only increase, so no later occurrence is due
            run_day = _execution_day(due)
            if ps <= run_day <= pe:
                runs.append((run_day, i, order))

    runs.sort(key=lambda r: (r[0], r[1]))

    # Credits inside the period, in date order.
    credit_items = sorted(
        ((date.fromisoformat(c.date), c.amount) for c in credits
         if ps <= date.fromisoformat(c.date) <= pe),
        key=lambda item: item[0],
    )

    balance = opening_balance
    total_executed = Decimal("0.00")
    total_skipped = Decimal("0.00")
    executions: list[Execution] = []
    ci = 0

    for run_day, _, order in runs:
        # Money booked on or before this day is available for this day's orders.
        while ci < len(credit_items) and credit_items[ci][0] <= run_day:
            balance += credit_items[ci][1]
            ci += 1

        if balance >= order.amount:
            balance -= order.amount
            total_executed += order.amount
            status = "EXECUTED"
        else:
            total_skipped += order.amount
            status = "SKIPPED"

        executions.append(Execution(
            date=run_day.isoformat(),
            order_id=order.order_id,
            amount=order.amount,
            status=status,
        ))

    total_credits = sum((amount for _, amount in credit_items), Decimal("0.00"))
    closing_balance = opening_balance + total_credits - total_executed

    return Forecast(
        executions=executions,
        total_executed=total_executed,
        total_skipped=total_skipped,
        closing_balance=closing_balance,
    )
