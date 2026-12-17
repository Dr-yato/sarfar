from dataclasses import dataclass
from datetime import date
from decimal import Decimal


@dataclass
class Entry:
    reference: str
    booking_date: str  # "YYYY-MM-DD"
    value_date: str    # "YYYY-MM-DD"
    amount: Decimal    # EUR; a credit is positive, a debit negative


@dataclass
class CardHold:
    reference: str
    authorised: str    # "YYYY-MM-DD"
    amount: Decimal    # EUR, positive
    settled: str       # "YYYY-MM-DD" when the merchant collected the money, "" if not (yet)


@dataclass
class StatementLine:
    reference: str
    amount: Decimal
    balance: Decimal   # the running balance after this entry


@dataclass
class Statement:
    lines: list[StatementLine]
    booked_balance: Decimal
    value_dated_balance: Decimal
    open_holds: Decimal
    available: Decimal


def account_statement(opening_balance: Decimal, period_start: str, period_end: str, overdraft_limit: Decimal,
                      entries: list[Entry], holds: list[CardHold]) -> Statement:
    """`period_start` and `period_end` are "YYYY-MM-DD", both days included. `overdraft_limit` is 0 or positive."""
    # Entries on the statement: booked within the period, keeping core-system order for same-day entries
    # (sorted() is stable).
    in_period = [e for e in entries if period_start <= e.booking_date <= period_end]
    in_period.sort(key=lambda e: e.booking_date)

    lines: list[StatementLine] = []
    running = opening_balance
    for e in in_period:
        running += e.amount
        lines.append(StatementLine(reference=e.reference, amount=e.amount, balance=running))

    booked_balance = running

    # Entries already in the booked balance at period end whose value date is after the period end.
    late = [e for e in entries if e.booking_date <= period_end and e.value_date > period_end]
    late_total = sum((e.amount for e in late), Decimal(0))
    value_dated_balance = booked_balance - late_total

    # Card holds open at the end of the period: authorised, not yet collected by period end,
    # and within seven days after the authorisation day.
    end_day = date.fromisoformat(period_end)
    open_holds = Decimal(0)
    for h in holds:
        if h.authorised > period_end:
            continue
        if h.settled != "" and h.settled <= period_end:
            continue
        age = (end_day - date.fromisoformat(h.authorised)).days
        if 0 <= age <= 7:
            open_holds += h.amount

    # Credits not yet spendable (value date after the period end) are taken off the available balance.
    future_credits = sum((e.amount for e in late if e.amount > 0), Decimal(0))

    available = booked_balance + overdraft_limit - open_holds - future_credits

    return Statement(
        lines=lines,
        booked_balance=booked_balance,
        value_dated_balance=value_dated_balance,
        open_holds=open_holds,
        available=available,
    )
