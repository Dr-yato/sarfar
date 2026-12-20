from dataclasses import dataclass
from decimal import Decimal
from decimal import ROUND_HALF_UP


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


_CENT = Decimal("0.01")
_THRESHOLD = Decimal("2400.00")
_RATE = Decimal("0.15")
_ZERO = Decimal("0")


def _is_exempt(payment: Payment, certificates: list[Certificate]) -> bool:
    for cert in certificates:
        if cert.supplier != payment.supplier:
            continue
        # ISO "YYYY-MM-DD" strings compare correctly as text; both ends inclusive.
        if cert.valid_from <= payment.date <= cert.valid_until:
            return True
    return False


def withholding(payments: list[Payment], certificates: list[Certificate]) -> list[Payout]:
    """`payments` are in date order and include every earlier payment of each year they
    cover. Return one Payout per payment, in the same order."""
    # Running fee totals per (supplier, calendar year of payment).
    running: dict[tuple[str, str], Decimal] = {}
    result: list[Payout] = []

    for payment in payments:
        year = payment.date[:4]
        key = (payment.supplier, year)
        prior = running.get(key, _ZERO)
        new_total = prior + payment.fee
        running[key] = new_total

        # Only the part of this fee that lies above 2,400.00 (cumulative for the year)
        # is subject to withholding.
        taxable_base = (
            max(_ZERO, new_total - _THRESHOLD)
            - max(_ZERO, prior - _THRESHOLD)
        )

        if _is_exempt(payment, certificates):
            withheld = Decimal("0.00")
        else:
            withheld = (taxable_base * _RATE).quantize(_CENT, rounding=ROUND_HALF_UP)

        transferred = (payment.fee + payment.vat - withheld).quantize(
            _CENT, rounding=ROUND_HALF_UP
        )

        result.append(Payout(withheld=withheld, transferred=transferred))

    return result
