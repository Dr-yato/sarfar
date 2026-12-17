from calendar import monthrange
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


def _nominal_due_dates(first: date, step_months: int, period_end: date, last_date):
    """Yield nominal (unadjusted) due dates in order, stopping after period_end or last_date."""
    k = 0
    while True:
        total = first.month - 1 + k * step_months
        year = first.year + total // 12
        month = total % 12 + 1
        day = min(first.day, monthrange(year, month)[1])
        due = date(year, month, day)
        if due > period_end:
            return
        if last_date is not None and due > last_date:
            return
        yield due
        k += 1


def _bank_run_day(due: date) -> date:
    """Saturday and Sunday move to the following Monday."""
    weekday = due.weekday()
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

    # Each event: (day, kind, list_index, item). kind 0 = credit, 1 = order execution.
    events = []

    for index, order in enumerate(orders):
        if order.frequency == "monthly":
            step = 1
        elif order.frequency == "quarterly":
            step = 3
        else:
            raise ValueError(f"unknown frequency: {order.frequency!r}")

        first = date.fromisoformat(order.first_date)
        last = date.fromisoformat(order.last_date) if order.last_date else None

        for due in _nominal_due_dates(first, step, end, last):
            run = _bank_run_day(due)
            if start <= run <= end:
                events.append((run, 1, index, order))

    for credit in credits:
        booked = date.fromisoformat(credit.date)
        if start <= booked <= end:
            events.append((booked, 0, 0, credit))

    # Same day: credits first, then orders in list order.
    events.sort(key=lambda e: (e[0], e[1], e[2]))

    balance = Decimal(opening_balance)
    executions: list[Execution] = []
    total_executed = Decimal(0)
    total_skipped = Decimal(0)

    for day, kind, _index, item in events:
        if kind == 0:
            balance += item.amount
            continue

        if balance >= item.amount:
            balance -= item.amount
            status = "EXECUTED"
            total_executed += item.amount
        else:
            status = "SKIPPED"
            total_skipped += item.amount

        executions.append(
            Execution(
                date=day.isoformat(),
                order_id=item.order_id,
                amount=item.amount,
                status=status,
            )
        )

    return Forecast(
        executions=executions,
        total_executed=total_executed,
        total_skipped=total_skipped,
        closing_balance=balance,
    )
