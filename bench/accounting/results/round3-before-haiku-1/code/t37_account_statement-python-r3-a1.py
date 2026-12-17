from dataclasses import dataclass
from datetime import date, timedelta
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


HOLD_LIFETIME_DAYS = 7


def account_statement(opening_balance: Decimal, period_start: str, period_end: str, overdraft_limit: Decimal,
                      entries: list[Entry], holds: list[CardHold]) -> Statement:
    """`period_start` and `period_end` are "YYYY-MM-DD", both days included. `overdraft_limit` is 0 or positive."""
    zero = Decimal("0")
    end_day = date.fromisoformat(period_end)

    # Entries on the statement: booked within the period, stable order by booking date.
    in_period = sorted(
        (e for e in entries if period_start <= e.booking_date <= period_end),
        key=lambda e: e.booking_date,
    )

    lines: list[StatementLine] = []
    balance = opening_balance
    for e in in_period:
        balance += e.amount
        lines.append(StatementLine(reference=e.reference, amount=e.amount, balance=balance))

    # Booked balance at end of period: opening balance plus everything booked up to the period end.
    booked = balance

    # Entries contained in the booked balance at period end (booked on or before period end),
    # whose value date is after the period end.
    future_value = [
        e for e in entries
        if e.booking_date <= period_end and e.value_date > period_end
    ]
    value_dated = booked - sum((e.amount for e in future_value), zero)

    # Open card holds at end of period.
    open_holds = zero
    for h in holds:
        auth_day = date.fromisoformat(h.authorised)
        if auth_day > end_day:
            continue  # not yet authorised at period end
        if h.settled:
            if date.fromisoformat(h.settled) <= end_day:
                continue  # collected; now booked as an entry
        if end_day > auth_day + timedelta(days=HOLD_LIFETIME_DAYS):
            continue  # expired without collection
        open_holds += h.amount

    # Credits booked but not yet spendable (value date after period end).
    future_credits = sum((e.amount for e in future_value if e.amount > zero), zero)

    available = booked + overdraft_limit - open_holds - future_credits

    return Statement(
        lines=lines,
        booked_balance=booked,
        value_dated_balance=value_dated,
        open_holds=open_holds,
        available=available,
    )
