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


def _run_date(due: date) -> date:
    """Saturday and Sunday due dates are run on the following Monday."""
    weekday = due.weekday()
    if weekday == 5:
        return due + timedelta(days=2)
    if weekday == 6:
        return due + timedelta(days=1)
    return due


def _order_run_dates(order: StandingOrder, start: date, end: date) -> list[date]:
    """Return the run dates of an order that fall within [start, end]."""
    if order.frequency == "monthly":
        step = 1
    elif order.frequency == "quarterly":
        step = 3
    else:
        raise ValueError(f"unknown frequency: {order.frequency!r}")

    first = date.fromisoformat(order.first_date)
    last = date.fromisoformat(order.last_date) if order.last_date else None

    runs: list[date] = []
    k = 0
    while True:
        month_index = first.year * 12 + (first.month - 1) + k * step
        year, month0 = divmod(month_index, 12)
        month = month0 + 1
        # Anchor day is the day of the first due date; clamp to month end.
        # Each due date is computed from the anchor, so the usual day returns
        # after a short month.
        day = min(first.day, calendar.monthrange(year, month)[1])
        due = date(year, month, day)

        # Due dates only increase, so once past the period or the last date we can stop.
        if due > end:
            break
        if last is not None and due > last:
            break

        run = _run_date(due)
        if start <= run <= end:
            runs.append(run)
        k += 1
    return runs


def forecast_orders(opening_balance: Decimal, period_start: str, period_end: str,
                    orders: list[StandingOrder], credits: list[Credit]) -> Forecast:
    """`opening_balance` is the balance in EUR at the start of the period, 0 or more.
    `period_start` and `period_end` are the first and the last day of the period ("YYYY-MM-DD").
    `credits` are the expected incoming payments, in date order."""
    start = date.fromisoformat(period_start)
    end = date.fromisoformat(period_end)

    # Each event: (day, kind, seq, payload). kind 0 = credit, kind 1 = order run.
    # Credits sort before orders on the same day, so incoming money is available
    # for that day's orders. Orders on the same day keep the order of the list.
    events: list[tuple[date, int, int, object]] = []

    for index, credit in enumerate(credits):
        booking = date.fromisoformat(credit.date)
        if start <= booking <= end:
            events.append((booking, 0, index, credit))

    for index, order in enumerate(orders):
        for run in _order_run_dates(order, start, end):
            events.append((run, 1, index, order))

    events.sort(key=lambda event: (event[0], event[1], event[2]))

    balance = Decimal(opening_balance)
    executions: list[Execution] = []
    total_executed = Decimal(0)
    total_skipped = Decimal(0)

    for day, kind, _seq, payload in events:
        if kind == 0:
            balance += payload.amount
            continue

        order = payload
        if balance >= order.amount:
            balance -= order.amount
            total_executed += order.amount
            status = "EXECUTED"
        else:
            total_skipped += order.amount
            status = "SKIPPED"

        executions.append(
            Execution(
                date=day.isoformat(),
                order_id=order.order_id,
                amount=order.amount,
                status=status,
            )
        )

    return Forecast(
        executions=executions,
        total_executed=total_executed,
        total_skipped=total_skipped,
        closing_balance=balance,
    )
