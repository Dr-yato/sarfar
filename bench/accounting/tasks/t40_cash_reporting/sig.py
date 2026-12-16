from dataclasses import dataclass
from decimal import Decimal


@dataclass
class CashDeposit:
    id: str
    customer: str
    date: str          # "YYYY-MM-DD"
    amount: Decimal    # EUR, always positive


@dataclass
class Report:
    kind: str                # "SINGLE" or "LINKED"
    customer: str
    date: str                # "YYYY-MM-DD", the deposit that caused the report
    total: Decimal
    deposit_ids: list[str]


def cash_reports(deposits: list[CashDeposit], threshold: Decimal, window_days: int) -> list[Report]:
    """`threshold` is in EUR; `window_days` is the window length in calendar days."""
    ...
