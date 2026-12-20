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


def _run_date(d: date) -> date:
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
        step = 3 if o.frequency == "quarterly" else 1
        base = first.year * 12 + first.month - 1
        k = 0
        while True:
            total = base + k * step
            y, m = divmod(total, 12)
            m += 1
            day = min(first.day, calendar.monthrange(y, m)[1])
            due = date(y, m, day)
            k += 1
            if last is not None and due > last:
                break
            if due > pe:
                break
            run = _run_date(due)
            if ps <= run <= pe:
                events.append((run, idx, o))

    events.sort(key=lambda e: (e[0], e[1]))

    cr = sorted(((date.fromisoformat(c.date), c.amount) for c in credits),
                key=lambda x: x[0])
    ci = 0
    balance = opening_balance
    executions = []
    tot_exec = Decimal("0")
    tot_skip = Decimal("0")

    for run, _, o in events:
        while ci < len(cr) and cr[ci][0] <= run:
            balance += cr[ci][1]
            ci += 1
        if balance >= o.amount:
            balance -= o.amount
            tot_exec += o.amount
            status = "EXECUTED"
        else:
            tot_skip += o.amount
            status = "SKIPPED"
        executions.append(Execution(run.isoformat(), o.order_id, o.amount, status))

    while ci < len(cr) and cr[ci][0] <= pe:
        balance += cr[ci][1]
        ci += 1

    return Forecast(executions, tot_exec, tot_skip, balance)
