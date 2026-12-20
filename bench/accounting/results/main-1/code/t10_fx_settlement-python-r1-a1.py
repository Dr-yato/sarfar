from dataclasses import dataclass
from decimal import Decimal
from fractions import Fraction
from math import floor


@dataclass
class Invoice:
    amount: Decimal       # invoice amount in the invoice currency
    currency: str         # ISO 4217 code of the invoice currency (never EUR)
    booked_eur: Decimal   # the EUR amount the receivable was booked at


@dataclass
class Payment:
    amount: Decimal       # in the invoice currency, always positive
    rate: Decimal         # units of the invoice currency for 1 EUR on the payment day


@dataclass
class PaymentResult:
    eur_received: Decimal
    cleared_eur: Decimal
    difference: Decimal   # gain positive, loss negative


@dataclass
class Settlement:
    lines: list[PaymentResult]   # one per payment, in the same order
    open_amount: Decimal         # still open, in the invoice currency
    open_eur: Decimal            # booked EUR still open


_CENT = Decimal("0.01")


def _round_cent(x: Fraction) -> Decimal:
    """Round an exact fraction to cents, half away from zero."""
    sign = -1 if x < 0 else 1
    cents = floor(abs(x) * 100 + Fraction(1, 2))
    return (Decimal(sign * cents) / Decimal(100)).quantize(_CENT)


def settle(invoice: Invoice, payments: list[Payment]) -> Settlement:
    """Raise ValueError for a rejected request."""
    if invoice.amount <= 0:
        raise ValueError("invoice amount must be positive")

    total = Fraction(invoice.amount)
    open_amount = invoice.amount
    open_eur = invoice.booked_eur.quantize(_CENT) if invoice.booked_eur == invoice.booked_eur.quantize(_CENT) else _round_cent(Fraction(invoice.booked_eur))
    booked = Fraction(invoice.booked_eur)

    lines: list[PaymentResult] = []
    for p in payments:
        if p.amount <= 0:
            raise ValueError("payment amount must be positive")
        if p.rate <= 0:
            raise ValueError("rate must be positive")
        if p.amount > open_amount:
            raise ValueError("payment exceeds open amount")

        received = _round_cent(Fraction(p.amount) / Fraction(p.rate))
        new_open = open_amount - p.amount
        if new_open == 0:
            cleared = open_eur
        else:
            cleared = _round_cent(booked * Fraction(p.amount) / total)
            if cleared > open_eur:
                cleared = open_eur
        lines.append(PaymentResult(received, cleared, received - cleared))
        open_amount = new_open
        open_eur = open_eur - cleared

    return Settlement(lines=lines, open_amount=open_amount, open_eur=open_eur)
