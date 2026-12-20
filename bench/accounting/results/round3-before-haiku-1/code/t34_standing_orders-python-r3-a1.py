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


_STEP_MONTHS = {"monthly": 1, "quarterly": 3}


def _due_dates(order: StandingOrder, end: date):
    """Yield the due dates of an order that are on or before `end`
    and on or before its last date (if any)."""
    try:
        step = _STEP_MONTHS[order.frequency]
    except KeyError:
        raise ValueError(f"unknown frequency: {order.frequency!r}")

    first = date.fromisoformat(order.first_date)
    last = date.fromisoformat(order.last_date) if order.last_date else None
    anchor = first.day
    idx = first.year * 12 + (first.month - 1)

    while True:
        y, m0 = divmod(idx, 12)
        m = m0 + 1
        last_day = calendar.monthrange(y, m)[1]
        due = date(y, m, min(anchor, last_day))
        if due > end:
            break
        if last is not None and due > last:
            break
        yield due
        idx += step


def _execution_day(due: date) -> date:
    """Saturday and Sunday are moved to the following Monday."""
    wd = due.weekday()
    if wd >= 5:
        return due + timedelta(days=7 - wd)
    return due


def forecast_orders(opening_balance: Decimal, period_start: str, period_end: str,
                    orders: list[StandingOrder], credits: list[Credit]) -> Forecast:
    """`opening_balance` is the balance in EUR at the start of the period, 0 or more.
    `period_start` and `period_end` are the first and the last day of the period ("YYYY-MM-DD").
    `credits` are the expected incoming payments, in date order."""
    start = date.fromisoformat(period_start)
    end = date.fromisoformat(period_end)

    # Collect every execution that falls inside the period.
    # Each entry: (execution day, position in the order list, order)
    scheduled = []
    for position, order in enumerate(orders):
        for due in _due_dates(order, end):
            run_day = _execution_day(due)
            if start <= run_day <= end:
                scheduled.append((run_day, position, order))
    scheduled.sort(key=lambda item: (item[0], item[1]))

    # Credits inside the period, in date order.
    incoming = []
    for credit in credits:
        booked = date.fromisoformat(credit.date)
        if start <= booked <= end:
            incoming.append((booked, credit.amount))
    incoming.sort(key=lambda item: item[0])

    balance = Decimal(opening_balance)
    total_executed = Decimal(0)
    total_skipped = Decimal(0)
    executions: list[Execution] = []
    ci = 0

    for run_day, _position, order in scheduled:
        # Money booked on a day is available for that day's orders.
        while ci < len(incoming) and incoming[ci][0] <= run_day:
            balance += incoming[ci][1]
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

    # Credits booked after the last execution still count toward the closing balance.
    while ci < len(incoming):
        balance += incoming[ci][1]
        ci += 1

    return Forecast(
        executions=executions,
        total_executed=total_executed,
        total_skipped=total_skipped,
        closing_balance=balance,
    )
