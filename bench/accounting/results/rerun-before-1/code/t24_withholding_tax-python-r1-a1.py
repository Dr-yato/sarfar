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
        prior = totals.get(key, Decimal(0))
        new_total = prior + p.fee
        totals[key] = new_total

        exempt = any(
            c.valid_from <= p.date <= c.valid_until
            for c in certs.get(p.supplier, [])
        )
        if exempt:
            withheld = Decimal("0.00")
        else:
            taxable = new_total - max(prior, THRESHOLD)
            if taxable < 0:
                taxable = Decimal(0)
            withheld = (taxable * RATE).quantize(CENT, rounding=ROUND_HALF_UP)

        transferred = (p.fee + p.vat - withheld).quantize(CENT, rounding=ROUND_HALF_UP)
        result.append(Payout(withheld=withheld, transferred=transferred))
    return result
