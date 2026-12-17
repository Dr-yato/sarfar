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


_HOLD_LIFETIME_DAYS = 7


def _d(text: str) -> date:
    return date.fromisoformat(text)


def _hold_open_at(hold: CardHold, as_at: date) -> bool:
    authorised = _d(hold.authorised)
    if authorised > as_at:
        return False
    if hold.settled:
        # Collected: the payment is booked as an entry and the hold is gone from the settlement day.
        return as_at < _d(hold.settled)
    # Not collected: open for seven days after the authorisation day, gone from the eighth day on.
    return as_at <= authorised + timedelta(days=_HOLD_LIFETIME_DAYS)


def account_statement(opening_balance: Decimal, period_start: str, period_end: str, overdraft_limit: Decimal,
                      entries: list[Entry], holds: list[CardHold]) -> Statement:
    """`period_start` and `period_end` are "YYYY-MM-DD", both days included. `overdraft_limit` is 0 or positive."""
    start = _d(period_start)
    end = _d(period_end)

    # Entries booked within the period, ordered by booking date; same-day entries keep input order.
    in_period = [e for e in entries if start <= _d(e.booking_date) <= end]
    in_period.sort(key=lambda e: _d(e.booking_date))

    lines: list[StatementLine] = []
    running = Decimal(opening_balance)
    for entry in in_period:
        running = running + entry.amount
        lines.append(StatementLine(reference=entry.reference, amount=entry.amount, balance=running))

    booked_balance = running

    # Entries booked up to the period end whose value date falls after the period end.
    # Entries booked before the period are already in the opening balance; they are only
    # used for the value-date and availability adjustments.
    future_value = [e for e in entries
                    if _d(e.booking_date) <= end and _d(e.value_date) > end]

    value_dated_balance = booked_balance - sum(
        (e.amount for e in future_value), Decimal(0)
    )

    open_holds = sum(
        (h.amount for h in holds if _hold_open_at(h, end)), Decimal(0)
    )

    future_credits = sum(
        (e.amount for e in future_value if e.amount > 0), Decimal(0)
    )

    available = booked_balance + Decimal(overdraft_limit) - open_holds - future_credits

    return Statement(
        lines=lines,
        booked_balance=booked_balance,
        value_dated_balance=value_dated_balance,
        open_holds=open_holds,
        available=available,
    )
