from dataclasses import dataclass
from decimal import Decimal


@dataclass
class Line:
    qty: int
    unit_price: Decimal
    discount_pct: Decimal
    vat_rate: int


def invoice_totals(lines: list[Line], currency: str) -> tuple[Decimal, Decimal, Decimal]:
    """Every unit_price is in `currency`. Return (net, vat, gross)."""
    ...
