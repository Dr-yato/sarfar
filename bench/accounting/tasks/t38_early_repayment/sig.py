from dataclasses import dataclass
from decimal import Decimal


@dataclass
class PayoffRequest:
    balance: Decimal            # EUR still owed after the last instalment
    annual_rate_pct: Decimal    # contract rate, e.g. 4.5 for 4.5% a year
    last_instalment: str        # "YYYY-MM-DD"
    repayment_day: str          # "YYYY-MM-DD"
    term_end: str               # "YYYY-MM-DD", agreed end of the term
    free_amount_left: Decimal   # EUR of this year's free special repayments not used yet


@dataclass
class PayoffQuote:
    interest: Decimal
    compensation: Decimal
    total: Decimal


def payoff_quote(req: PayoffRequest) -> PayoffQuote:
    """Raise ValueError for an error."""
    ...
