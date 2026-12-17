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


def _due_dates(order: StandingOrder, end: date):
    first = date.fromisoformat(order.first_date)
    last = date.fromisoformat(order.last_date) if order.last_date else None
    step = 3 if order.frequency == "quarterly" else 1
    base = first.year * 12 + first.month - 1
    k = 0
    while True:
        total = base + k * step
        y, m = divmod(total, 12)
        m += 1
        d = min(first.day, calendar.monthrange(y, m)[1])
        due = date(y, m, d)
        if due > end:
            return
        if last is not None and due > last:
            return
        yield due
        k += 1


def forecast_orders(opening_balance: Decimal, period_start: str, period_end: str,
                    orders: list[StandingOrder], credits: list[Credit]) -> Forecast:
    start = date.fromisoformat(period_start)
    end = date.fromisoformat(period_end)

    events = []
    for idx, o in enumerate(orders):
        for due in _due_dates(o, end):
            run = due
            wd = run.weekday()
            if wd == 5:
                run = run + timedelta(days=2)
            elif wd == 6:
                run = run + timedelta(days=1)
            if start <= run <= end:
                events.append((run, idx, o))
    events.sort(key=lambda e: (e[0], e[1]))

    cr = sorted(
        ((date.fromisoformat(c.date), c.amount) for c in credits),
        key=lambda x: x[0],
    )
    cr = [c for c in cr if start <= c[0] <= end]

    balance = opening_balance
    ci = 0
    executions = []
    tot_exec = Decimal(0)
    tot_skip = Decimal(0)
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
    while ci < len(cr):
        balance += cr[ci][1]
        ci += 1

    return Forecast(executions, tot_exec, tot_skip, balance)
