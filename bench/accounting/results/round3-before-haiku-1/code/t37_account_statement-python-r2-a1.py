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
    end_date = date.fromisoformat(period_end)

    # Entries on this statement: booked within the period, ordered by booking date.
    # sorted() is stable, so same-day entries keep the core system's order.
    on_statement = sorted(
        (e for e in entries if period_start <= e.booking_date <= period_end),
        key=lambda e: e.booking_date,
    )

    lines: list[StatementLine] = []
    running = Decimal(opening_balance)
    for e in on_statement:
        running = running + e.amount
        lines.append(StatementLine(reference=e.reference, amount=e.amount, balance=running))

    booked = running

    # Entries booked on or before the period end (these make up the booked balance at period end).
    booked_to_end = [e for e in entries if e.booking_date <= period_end]

    # Value-dated balance: booked balance without entries whose value date is after the period end.
    future_value_total = sum(
        (e.amount for e in booked_to_end if e.value_date > period_end),
        Decimal(0),
    )
    value_dated = booked - future_value_total

    # Open card holds as at the end of the period.
    open_holds = Decimal(0)
    for h in holds:
        if h.authorised > period_end:
            continue
        if h.settled and h.settled <= period_end:
            continue  # collected by end of period: hold is gone
        days_since = (end_date - date.fromisoformat(h.authorised)).days
        if 0 <= days_since <= 7:
            open_holds += h.amount

    # Available balance: booked + overdraft - open holds - credits not yet valued.
    unvalued_credits = sum(
        (e.amount for e in booked_to_end if e.amount > 0 and e.value_date > period_end),
        Decimal(0),
    )
    available = booked + Decimal(overdraft_limit) - open_holds - unvalued_credits

    return Statement(
        lines=lines,
        booked_balance=booked,
        value_dated_balance=value_dated,
        open_holds=open_holds,
        available=available,
    )
