from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP


THRESHOLD = Decimal("2400.00")
RATE = Decimal("0.15")
CENT = Decimal("0.01")
ZERO = Decimal("0")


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


def withholding(payments: list[Payment], certificates: list[Certificate]) -> list[Payout]:
    """`payments` are in date order and include every earlier payment of each year they
    cover. Return one Payout per payment, in the same order."""
    parsed_certs = [
        (c.supplier, date.fromisoformat(c.valid_from), date.fromisoformat(c.valid_until))
        for c in certificates
    ]
    cumulative: dict[tuple[str, int], Decimal] = {}
    result: list[Payout] = []

    for p in payments:
        pay_date = date.fromisoformat(p.date)
        key = (p.supplier, pay_date.year)
        before = cumulative.get(key, ZERO)
        after = before + p.fee
        cumulative[key] = after

        exempt = any(
            supplier == p.supplier and start <= pay_date <= end
            for supplier, start, end in parsed_certs
        )

        if exempt:
            tax = Decimal("0.00")
        else:
            taxable = after - max(before, THRESHOLD)
            if taxable < ZERO:
                taxable = ZERO
            tax = (taxable * RATE).quantize(CENT, rounding=ROUND_HALF_UP)

        transferred = p.fee + p.vat - tax
        result.append(Payout(withheld=tax, transferred=transferred))

    return result
