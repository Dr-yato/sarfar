from dataclasses import dataclass
from decimal import Decimal
from datetime import date, timedelta
import calendar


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


def _run_day(d: date) -> date:
    wd = d.weekday()
    if wd == 5:
        return d + timedelta(days=2)
    if wd == 6:
        return d + timedelta(days=1)
    return d


def forecast_orders(opening_balance: Decimal, period_start: str, period_end: str,
                    orders: list[StandingOrder], credits: list[Credit]) -> Forecast:
    """`opening_balance` is the balance in EUR at the start of the period, 0 or more.
    `period_start` and `period_end` are the first and the last day of the period ("YYYY-MM-DD").
    `credits` are the expected incoming payments, in date order."""
    ps = date.fromisoformat(period_start)
    pe = date.fromisoformat(period_end)

    events = []  # (run_date, index, order)
    for idx, o in enumerate(orders):
        first = date.fromisoformat(o.first_date)
        last = date.fromisoformat(o.last_date) if o.last_date else None
        step = 1 if o.frequency == "monthly" else 3
        base = first.year * 12 + (first.month - 1)
        k = 0
        while True:
            m = base + k * step
            y, mo = divmod(m, 12)
            mo += 1
            day = min(first.day, calendar.monthrange(y, mo)[1])
            due = date(y, mo, day)
            if due > pe:
                break
            if last is not None and due > last:
                break
            run = _run_day(due)
            if ps <= run <= pe:
                events.append((run, idx, o))
            k += 1

    events.sort(key=lambda e: (e[0], e[1]))

    cr = sorted(((date.fromisoformat(c.date), c.amount) for c in credits),
                key=lambda x: x[0])
    ci = 0
    balance = opening_balance
    executions = []
    total_exec = Decimal(0)
    total_skip = Decimal(0)

    for run, _, o in events:
        while ci < len(cr) and cr[ci][0] <= run:
            balance += cr[ci][1]
            ci += 1
        if balance >= o.amount:
            balance -= o.amount
            total_exec += o.amount
            status = "EXECUTED"
        else:
            total_skip += o.amount
            status = "SKIPPED"
        executions.append(Execution(run.isoformat(), o.order_id, o.amount, status))

    while ci < len(cr):
        balance += cr[ci][1]
        ci += 1

    return Forecast(executions, total_exec, total_skip, balance)
