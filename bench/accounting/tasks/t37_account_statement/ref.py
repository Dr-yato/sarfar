from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal


@dataclass
class Entry:
    reference: str
    booking_date: str
    value_date: str
    amount: Decimal


@dataclass
class CardHold:
    reference: str
    authorised: str
    amount: Decimal
    settled: str


@dataclass
class StatementLine:
    reference: str
    amount: Decimal
    balance: Decimal


@dataclass
class Statement:
    lines: list[StatementLine]
    booked_balance: Decimal
    value_dated_balance: Decimal
    open_holds: Decimal
    available: Decimal


def account_statement(opening_balance: Decimal, period_start: str, period_end: str, overdraft_limit: Decimal,
                      entries: list[Entry], holds: list[CardHold]) -> Statement:
    start, end = date.fromisoformat(period_start), date.fromisoformat(period_end)
    booked = [e for e in entries if start <= date.fromisoformat(e.booking_date) <= end]
    booked.sort(key=lambda e: date.fromisoformat(e.booking_date))   # stable: same-day entries keep their order
    balance = opening_balance
    lines = []
    not_yet_valued = Decimal("0.00")
    credits_not_valued = Decimal("0.00")
    for e in booked:
        balance += e.amount
        lines.append(StatementLine(e.reference, e.amount, balance))
        if date.fromisoformat(e.value_date) > end:
            not_yet_valued += e.amount
            if e.amount > 0:
                credits_not_valued += e.amount
    open_holds = Decimal("0.00")
    for h in holds:
        auth = date.fromisoformat(h.authorised)
        collected = h.settled != "" and date.fromisoformat(h.settled) <= end
        if auth <= end and end <= auth + timedelta(days=7) and not collected:
            open_holds += h.amount
    available = balance + overdraft_limit - open_holds - credits_not_valued
    return Statement(lines, balance, balance - not_yet_valued, open_holds, available)
