from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal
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


def _run_dates(order: StandingOrder, start: date, end: date) -> list[date]:
    first = date.fromisoformat(order.first_date)
    last = date.fromisoformat(order.last_date) if order.last_date else None
    step = 3 if order.frequency == "quarterly" else 1
    result = []
    idx = 0
    while True:
        total = first.year * 12 + (first.month - 1) + idx * step
        y, m = divmod(total, 12)
        m += 1
        d = min(first.day, calendar.monthrange(y, m)[1])
        due = date(y, m, d)
        if due > end:
            break
        if last is not None and due > last:
            break
        run = due
        wd = run.weekday()
        if wd == 5:
            run += timedelta(days=2)
        elif wd == 6:
            run += timedelta(days=1)
        if start <= run <= end:
            result.append(run)
        idx += 1
    return result


def forecast_orders(opening_balance: Decimal, period_start: str, period_end: str,
                    orders: list[StandingOrder], credits: list[Credit]) -> Forecast:
    """`opening_balance` is the balance in EUR at the start of the period, 0 or more.
    `period_start` and `period_end` are the first and the last day of the period ("YYYY-MM-DD").
    `credits` are the expected incoming payments, in date order."""
    start = date.fromisoformat(period_start)
    end = date.fromisoformat(period_end)

    items = []
    for pos, o in enumerate(orders):
        for run in _run_dates(o, start, end):
            items.append((run.isoformat(), pos, o))
    items.sort(key=lambda t: (t[0], t[1]))

    cr = sorted(
        (c for c in credits if period_start <= c.date <= period_end),
        key=lambda c: c.date,
    )
    ci = 0
    balance = opening_balance
    executed = Decimal(0)
    skipped = Decimal(0)
    out = []
    for day, _, o in items:
        while ci < len(cr) and cr[ci].date <= day:
            balance += cr[ci].amount
            ci += 1
        if balance >= o.amount:
            balance -= o.amount
            executed += o.amount
            status = "EXECUTED"
        else:
            skipped += o.amount
            status = "SKIPPED"
        out.append(Execution(day, o.order_id, o.amount, status))
    while ci < len(cr):
        balance += cr[ci].amount
        ci += 1

    return Forecast(out, executed, skipped, balance)
