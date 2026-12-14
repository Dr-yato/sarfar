from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class Payment:
    supplier: str
    date: str        # "YYYY-MM-DD", the day we pay
    fee: Decimal     # EUR, the fee before VAT, always positive
    vat: Decimal     # EUR, the VAT on the fee (0 for freelancers who charge none)


@dataclass
class Certificate:
    supplier: str
    valid_from: str  # "YYYY-MM-DD"
    valid_until: str # "YYYY-MM-DD"


@dataclass
class Payout:
    withheld: Decimal
    transferred: Decimal


THRESHOLD = Decimal("2400.00")
RATE = Decimal("0.15")
CENT = Decimal("0.01")


def withholding(payments: list[Payment], certificates: list[Certificate]) -> list[Payout]:
    """`payments` are in date order and include every earlier payment of each year they
    cover. Return one Payout per payment, in the same order."""
    certs: dict[str, list[Certificate]] = {}
    for c in certificates:
        certs.setdefault(c.supplier, []).append(c)

    totals: dict[tuple[str, str], Decimal] = {}
    result: list[Payout] = []
    for p in payments:
        key = (p.supplier, p.date[:4])
        before = totals.get(key, Decimal(0))
        after = before + p.fee
        totals[key] = after

        exempt = any(
            c.valid_from <= p.date <= c.valid_until
            for c in certs.get(p.supplier, [])
        )
        if exempt:
            tax = Decimal("0.00")
        else:
            taxable = max(Decimal(0), after - THRESHOLD) - max(Decimal(0), before - THRESHOLD)
            tax = (taxable * RATE).quantize(CENT, rounding=ROUND_HALF_UP)

        transferred = p.fee + p.vat - tax
        result.append(Payout(withheld=tax, transferred=transferred))
    return result
