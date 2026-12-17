from dataclasses import dataclass
from calendar import monthrange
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


def _due_date(first: date, k: int, step: int) -> date:
    """k-th due date of an order: anchored on the day of `first`, clamped to month end."""
    month_index = first.year * 12 + (first.month - 1) + k * step
    year, month0 = divmod(month_index, 12)
    month = month0 + 1
    day = min(first.day, monthrange(year, month)[1])
    return date(year, month, day)


def _run_date(due: date) -> date:
    """Weekend due dates are run on the following Monday."""
    weekday = due.weekday()  # Monday=0 ... Saturday=5, Sunday=6
    if weekday == 5:
        return due + timedelta(days=2)
    if weekday == 6:
        return due + timedelta(days=1)
    return due


def forecast_orders(opening_balance: Decimal, period_start: str, period_end: str,
                    orders: list[StandingOrder], credits: list[Credit]) -> Forecast:
    """`opening_balance` is the balance in EUR at the start of the period, 0 or more.
    `period_start` and `period_end` are the first and the last day of the period ("YYYY-MM-DD").
    `credits` are the expected incoming payments, in date order."""
    start = date.fromisoformat(period_start)
    end = date.fromisoformat(period_end)

    # Collect every run inside the period: (run_date, list_index, order, due_date).
    events = []
    for idx, order in enumerate(orders):
        if order.frequency == "monthly":
            step = 1
        elif order.frequency == "quarterly":
            step = 3
        else:
            raise ValueError(f"unknown frequency: {order.frequency!r}")

        first = date.fromisoformat(order.first_date)
        last = date.fromisoformat(order.last_date) if order.last_date else None

        # Start a little before the period so that weekend due dates
        # just before the period start are still considered.
        month_diff = (start.year * 12 + start.month) - (first.year * 12 + first.month)
        k = max(0, month_diff // step - 1)

        while True:
            due = _due_date(first, k, step)
            if due > end:
                break
            if last is not None and due > last:
                break
            run = _run_date(due)
            if start <= run <= end:
                events.append((run, idx, order, due))
            k += 1

    events.sort(key=lambda e: (e[0], e[1]))

    # Credits booked inside the period, grouped by booking day.
    credit_by_date: dict[date, Decimal] = {}
    for c in credits:
        d = date.fromisoformat(c.date)
        if start <= d <= end:
            credit_by_date[d] = credit_by_date.get(d, Decimal(0)) + c.amount
    credit_dates = sorted(credit_by_date)

    balance = Decimal(opening_balance)
    executions: list[Execution] = []
    ci = 0

    for run, _idx, order, _due in events:
        # Money booked on a day is available for that day's orders.
        while ci < len(credit_dates) and credit_dates[ci] <= run:
            balance += credit_by_date[credit_dates[ci]]
            ci += 1

        if balance >= order.amount:
            balance -= order.amount
            status = "EXECUTED"
        else:
            status = "SKIPPED"

        executions.append(Execution(
            date=run.isoformat(),
            order_id=order.order_id,
            amount=order.amount,
            status=status,
        ))

    # Credits booked after the last execution still count towards the closing balance.
    while ci < len(credit_dates):
        balance += credit_by_date[credit_dates[ci]]
        ci += 1

    total_executed = sum((e.amount for e in executions if e.status == "EXECUTED"), Decimal(0))
    total_skipped = sum((e.amount for e in executions if e.status == "SKIPPED"), Decimal(0))

    return Forecast(
        executions=executions,
        total_executed=total_executed,
        total_skipped=total_skipped,
        closing_balance=balance,
    )
