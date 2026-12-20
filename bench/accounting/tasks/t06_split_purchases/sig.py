from dataclasses import dataclass
from decimal import Decimal


@dataclass
class Request:
    requester: str
    vendor_id: int
    date: str        # "YYYY-MM-DD"
    amount: Decimal
    currency: str    # ISO 4217 code


def approvals(requests: list[Request], rates: dict[str, Decimal]) -> list[list[str]]:
    """`rates` maps a currency code to EUR per unit. Raise ValueError for an error."""
    ...
