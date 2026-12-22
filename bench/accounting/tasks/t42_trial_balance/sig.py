from dataclasses import dataclass
from datetime import date
from decimal import Decimal

# How the JSON documents write values:
#   an amount of money (`Money` below) is an object {"amount": "12.50", "currency": "USD"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3


@dataclass
class Money:
    amount: Decimal
    currency: str            # ISO 4217 code


@dataclass
class OpeningBalance:
    account: str
    balance: Money           # signed: a debit balance is positive, a credit balance negative


@dataclass
class EntryLine:
    account: str
    side: str                # "D" for debit, "C" for credit
    amount: Money            # negative for a red storno


@dataclass
class JournalEntry:
    entry_number: str
    posting_date: date
    status: str              # "posted" or "parked"
    lines: list[EntryLine]


@dataclass
class TrialBalanceRequest:   # the document that comes in
    period_start: date
    period_end: date
    opening_balances: list[OpeningBalance]
    entries: list[JournalEntry]


@dataclass
class TrialBalanceRow:
    account: str
    currency: str
    opening: Money           # signed, as `OpeningBalance.balance`
    debit: Money
    credit: Money
    closing: Money           # signed


@dataclass
class CurrencyTotal:
    currency: str
    debit: Money
    credit: Money


@dataclass
class TrialBalance:          # the document to return
    rows: list[TrialBalanceRow]
    totals: list[CurrencyTotal]
    posted_entries: int


def trial_balance(text: str) -> str:
    """`text` is one JSON document with the fields of `TrialBalanceRequest`. Return one JSON document with the
    fields of `TrialBalance`. Raise ValueError to reject the trial balance."""
    ...
