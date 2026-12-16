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


def _due_dates(order: StandingOrder, upto: date):
    """The due dates of an order, from its first date to `upto` or its last date."""
    first = date.fromisoformat(order.first_date)
    last = date.fromisoformat(order.last_date) if order.last_date else upto
    step = 3 if order.frequency == "quarterly" else 1
    k = 0
    while True:
        months = first.month - 1 + k * step
        y, m = first.year + months // 12, months % 12 + 1
        due = date(y, m, min(first.day, monthrange(y, m)[1]))   # always from the first date, so the day comes back
        if due > upto or due > last:
            return
        yield due
        k += 1


def _run_day(due: date) -> date:
    """Saturday and Sunday move to the following Monday."""
    return due + timedelta(days={5: 2, 6: 1}.get(due.weekday(), 0))


def forecast_orders(opening_balance: Decimal, period_start: str, period_end: str,
                    orders: list[StandingOrder], credits: list[Credit]) -> Forecast:
    """`opening_balance` is the balance in EUR at the start of the period, 0 or more.
    `period_start` and `period_end` are the first and the last day of the period ("YYYY-MM-DD").
    `credits` are the expected incoming payments, in date order."""
    start, end = date.fromisoformat(period_start), date.fromisoformat(period_end)
    runs = []
    for pos, o in enumerate(orders):
        for due in _due_dates(o, end):
            day = _run_day(due)
            if start <= day <= end:
                runs.append((day, pos, o))
    runs.sort(key=lambda r: (r[0], r[1]))

    incoming = sorted((date.fromisoformat(c.date), c.amount) for c in credits)
    balance = opening_balance
    executed = skipped = Decimal("0.00")
    out = []
    for day, _, o in runs:
        while incoming and incoming[0][0] <= day:   # money that comes in on the day is there for the day's orders
            balance += incoming.pop(0)[1]
        if o.amount <= balance:
            balance -= o.amount
            executed += o.amount
            out.append(Execution(day.isoformat(), o.order_id, o.amount, "EXECUTED"))
        else:
            skipped += o.amount
            out.append(Execution(day.isoformat(), o.order_id, o.amount, "SKIPPED"))
    balance += sum((a for _, a in incoming), Decimal(0))
    return Forecast(out, executed, skipped, balance)
