from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")


@dataclass
class Invoice:
    amount: Decimal
    currency: str
    booked_eur: Decimal


@dataclass
class Payment:
    amount: Decimal
    rate: Decimal


@dataclass
class PaymentResult:
    eur_received: Decimal
    cleared_eur: Decimal
    difference: Decimal


@dataclass
class Settlement:
    lines: list[PaymentResult]
    open_amount: Decimal
    open_eur: Decimal


def cents(d: Decimal) -> Decimal:
    return d.quantize(CENT, rounding=ROUND_HALF_UP)


def settle(invoice: Invoice, payments: list[Payment]) -> Settlement:
    open_amount = invoice.amount
    open_eur = invoice.booked_eur
    lines = []
    for p in payments:
        if p.amount > open_amount:
            raise ValueError("payment is larger than the open amount")
        received = cents(p.amount / p.rate)
        if p.amount == open_amount:
            cleared = open_eur
        else:
            cleared = cents(invoice.booked_eur * p.amount / invoice.amount)
        open_amount -= p.amount
        open_eur -= cleared
        lines.append(PaymentResult(received, cleared, received - cleared))
    return Settlement(lines, open_amount, open_eur)
