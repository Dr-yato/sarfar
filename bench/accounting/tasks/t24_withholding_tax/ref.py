from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP

THRESHOLD = Decimal("2400.00")
RATE = Decimal("0.15")


@dataclass
class Payment:
    supplier: str
    date: str
    fee: Decimal
    vat: Decimal


@dataclass
class Certificate:
    supplier: str
    valid_from: str
    valid_until: str


@dataclass
class Payout:
    withheld: Decimal
    transferred: Decimal


def withholding(payments: list[Payment], certificates: list[Certificate]) -> list[Payout]:
    paid = {}   # (supplier, year) -> fees so far
    out = []
    for p in payments:
        key = (p.supplier, p.date[:4])
        before = paid.get(key, Decimal(0))
        after = before + p.fee
        paid[key] = after
        subject = max(after - max(before, THRESHOLD), Decimal(0))
        exempt = any(c.supplier == p.supplier and c.valid_from <= p.date <= c.valid_until for c in certificates)
        tax = Decimal("0.00") if exempt else (subject * RATE).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        out.append(Payout(tax, p.fee + p.vat - tax))
    return out
