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


ALLOWANCE = Decimal("2400.00")
RATE = Decimal("0.15")
CENT = Decimal("0.01")


def _is_exempt(supplier: str, pay_date: date, certificates: list[Certificate]) -> bool:
    for cert in certificates:
        if cert.supplier != supplier:
            continue
        start = date.fromisoformat(cert.valid_from)
        end = date.fromisoformat(cert.valid_until)
        if start <= pay_date <= end:
            return True
    return False


def withholding(payments: list[Payment], certificates: list[Certificate]) -> list[Payout]:
    """`payments` are in date order and include every earlier payment of each year they
    cover. Return one Payout per payment, in the same order."""
    cumulative: dict[tuple[str, int], Decimal] = {}
    result: list[Payout] = []

    for p in payments:
        pay_date = date.fromisoformat(p.date)
        key = (p.supplier, pay_date.year)
        prior = cumulative.get(key, Decimal("0"))
        new_total = prior + p.fee
        cumulative[key] = new_total

        # Portion of this payment's fee that lies above the yearly allowance.
        above = new_total - max(prior, ALLOWANCE)
        if above < 0:
            above = Decimal("0")

        if _is_exempt(p.supplier, pay_date, certificates):
            withheld = Decimal("0.00")
        else:
            withheld = (above * RATE).quantize(CENT, rounding=ROUND_HALF_UP)

        transferred = p.fee + p.vat - withheld
        result.append(Payout(withheld=withheld, transferred=transferred))

    return result
