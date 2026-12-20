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


HOLD_WINDOW_DAYS = 7


def _hold_is_open(hold: CardHold, end_text: str, end_day: date) -> bool:
    """A hold is open on the last day of the period if it was authorised on or before
    that day, no more than HOLD_WINDOW_DAYS days earlier, and not yet collected by then."""
    if hold.settled and hold.settled <= end_text:
        return False
    days_since_auth = (end_day - date.fromisoformat(hold.authorised)).days
    return 0 <= days_since_auth <= HOLD_WINDOW_DAYS


def account_statement(opening_balance: Decimal, period_start: str, period_end: str, overdraft_limit: Decimal,
                      entries: list[Entry], holds: list[CardHold]) -> Statement:
    """`period_start` and `period_end` are "YYYY-MM-DD", both days included. `overdraft_limit` is 0 or positive."""
    if period_start > period_end:
        raise ValueError("period_start must not be after period_end")

    end_day = date.fromisoformat(period_end)

    # Entries booked within the period, in booking-date order; ties keep input order (sorted is stable).
    period_entries = sorted(
        (e for e in entries if period_start <= e.booking_date <= period_end),
        key=lambda e: e.booking_date,
    )

    # Running balance lines.
    lines: list[StatementLine] = []
    running = Decimal(opening_balance)
    for e in period_entries:
        running = running + e.amount
        lines.append(StatementLine(reference=e.reference, amount=e.amount, balance=running))

    booked_balance = running

    # Entries booked up to the end of the period (these make up the booked balance at period end),
    # including those booked before the period whose value date falls after the period end.
    booked_by_end = [e for e in entries if e.booking_date <= period_end]

    # Value-dated balance: remove entries whose value date is after the period end.
    late_value_total = sum(
        (e.amount for e in booked_by_end if e.value_date > period_end),
        Decimal(0),
    )
    value_dated_balance = booked_balance - late_value_total

    # Open card holds at the end of the period.
    open_holds = sum(
        (h.amount for h in holds if _hold_is_open(h, period_end, end_day)),
        Decimal(0),
    )

    # Credits booked by period end whose value date is after the period end are not yet spendable.
    future_credits = sum(
        (e.amount for e in booked_by_end if e.amount > 0 and e.value_date > period_end),
        Decimal(0),
    )

    available = booked_balance + overdraft_limit - open_holds - future_credits

    return Statement(
        lines=lines,
        booked_balance=booked_balance,
        value_dated_balance=value_dated_balance,
        open_holds=open_holds,
        available=available,
    )
