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
ZERO = Decimal("0.00")


def _is_exempt(supplier: str, day: date, certificates: list[Certificate]) -> bool:
    for cert in certificates:
        if cert.supplier != supplier:
            continue
        start = date.fromisoformat(cert.valid_from)
        end = date.fromisoformat(cert.valid_until)
        if start <= day <= end:
            return True
    return False


def _excess_over_threshold(total: Decimal) -> Decimal:
    return max(ZERO, total - THRESHOLD)


def withholding(payments: list[Payment], certificates: list[Certificate]) -> list[Payout]:
    """`payments` are in date order and include every earlier payment of each year they
    cover. Return one Payout per payment, in the same order."""
    cumulative: dict[tuple[str, int], Decimal] = {}
    result: list[Payout] = []

    for payment in payments:
        day = date.fromisoformat(payment.date)
        key = (payment.supplier, day.year)
        prior = cumulative.get(key, ZERO)
        new_total = prior + payment.fee
        cumulative[key] = new_total

        taxable = _excess_over_threshold(new_total) - _excess_over_threshold(prior)

        if _is_exempt(payment.supplier, day, certificates):
            withheld = ZERO
        else:
            withheld = (taxable * RATE).quantize(CENT, rounding=ROUND_HALF_UP)

        transferred = (payment.fee + payment.vat - withheld).quantize(CENT, rounding=ROUND_HALF_UP)
        result.append(Payout(withheld=withheld, transferred=transferred))

    return result
