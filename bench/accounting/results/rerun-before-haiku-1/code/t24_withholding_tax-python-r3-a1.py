from dataclasses import dataclass
from datetime import date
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


def _day(text: str) -> date:
    return date.fromisoformat(text)


def withholding(payments: list[Payment], certificates: list[Certificate]) -> list[Payout]:
    """`payments` are in date order and include every earlier payment of each year they
    cover. Return one Payout per payment, in the same order."""
    exemptions: dict[str, list[tuple[date, date]]] = {}
    for cert in certificates:
        exemptions.setdefault(cert.supplier, []).append(
            (_day(cert.valid_from), _day(cert.valid_until))
        )

    running: dict[tuple[str, int], Decimal] = {}
    result: list[Payout] = []

    for payment in payments:
        paid_on = _day(payment.date)
        key = (payment.supplier, paid_on.year)

        before = running.get(key, Decimal("0"))
        after = before + payment.fee
        running[key] = after

        exempt = any(
            start <= paid_on <= end
            for start, end in exemptions.get(payment.supplier, [])
        )

        if exempt:
            withheld = Decimal("0.00")
        else:
            # Only the part of this fee that lies above the annual threshold is taxable.
            taxable = max(Decimal("0"), after - max(before, THRESHOLD))
            withheld = (taxable * RATE).quantize(CENT, rounding=ROUND_HALF_UP)

        result.append(
            Payout(
                withheld=withheld,
                transferred=payment.fee + payment.vat - withheld,
            )
        )

    return result
