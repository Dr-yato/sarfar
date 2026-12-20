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


_THRESHOLD = Decimal("2400.00")
_RATE = Decimal("0.15")
_CENT = Decimal("0.01")


def withholding(payments: list[Payment], certificates: list[Certificate]) -> list[Payout]:
    """`payments` are in date order and include every earlier payment of each year they
    cover. Return one Payout per payment, in the same order."""
    certs: dict[str, list[tuple[str, str]]] = {}
    for c in certificates:
        certs.setdefault(c.supplier, []).append((c.valid_from, c.valid_until))

    totals: dict[tuple[str, str], Decimal] = {}
    result: list[Payout] = []
    for p in payments:
        key = (p.supplier, p.date[:4])
        before = totals.get(key, Decimal(0))
        after = before + p.fee
        totals[key] = after

        exempt = any(f <= p.date <= u for f, u in certs.get(p.supplier, []))
        if exempt:
            withheld = Decimal("0.00")
        else:
            taxable = max(Decimal(0), after - _THRESHOLD) - max(Decimal(0), before - _THRESHOLD)
            withheld = (taxable * _RATE).quantize(_CENT, rounding=ROUND_HALF_UP)

        transferred = (p.fee + p.vat - withheld).quantize(_CENT, rounding=ROUND_HALF_UP)
        result.append(Payout(withheld=withheld, transferred=transferred))
    return result
