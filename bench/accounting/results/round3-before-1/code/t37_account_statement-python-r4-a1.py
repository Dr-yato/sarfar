from dataclasses import dataclass
from decimal import Decimal
from datetime import date, timedelta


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
    in_period = [e for e in entries if period_start <= e.booking_date <= period_end]
    in_period = sorted(in_period, key=lambda e: e.booking_date)  # stable

    balance = opening_balance
    lines = []
    for e in in_period:
        balance += e.amount
        lines.append(StatementLine(e.reference, e.amount, balance))
    booked = balance

    # Entries already booked by period end whose value date lies after it
    # (includes any booked shortly before the period, already in the opening balance).
    future_valued = [e for e in entries
                     if e.booking_date <= period_end and e.value_date > period_end]
    value_dated = booked - sum((e.amount for e in future_valued), Decimal(0))
    future_credits = sum((e.amount for e in future_valued if e.amount > 0), Decimal(0))

    end = date.fromisoformat(period_end)
    open_holds = Decimal(0)
    for h in holds:
        auth = date.fromisoformat(h.authorised)
        if auth > end:
            continue
        if end > auth + timedelta(days=7):
            continue
        if h.settled and h.settled <= period_end:
            continue
        open_holds += h.amount

    available = booked + overdraft_limit - open_holds - future_credits
    return Statement(lines, booked, value_dated, open_holds, available)
