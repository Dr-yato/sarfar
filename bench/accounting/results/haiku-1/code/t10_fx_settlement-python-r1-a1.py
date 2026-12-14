import math
from dataclasses import dataclass
from decimal import Decimal
from fractions import Fraction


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


def _round_cent(value: Fraction) -> Decimal:
    """Round an exact value to the cent, halves away from zero."""
    magnitude = abs(value) * 100
    cents = math.floor(magnitude + Fraction(1, 2))
    if value < 0:
        cents = -cents
    return Decimal(cents).scaleb(-2)


def _check_decimal(name: str, value: Decimal) -> None:
    if not isinstance(value, Decimal) or not value.is_finite():
        raise ValueError(f"{name} must be a finite Decimal")


def settle(invoice: Invoice, payments: list[Payment]) -> Settlement:
    """Raise ValueError for a rejected request."""
    if not isinstance(invoice.currency, str) or not invoice.currency:
        raise ValueError("invoice currency is required")
    if invoice.currency.upper() == "EUR":
        raise ValueError("invoice currency must not be EUR")

    _check_decimal("invoice amount", invoice.amount)
    _check_decimal("booked EUR", invoice.booked_eur)
    if invoice.amount <= 0:
        raise ValueError("invoice amount must be positive")
    if invoice.booked_eur < 0:
        raise ValueError("booked EUR must not be negative")

    for p in payments:
        _check_decimal("payment amount", p.amount)
        _check_decimal("rate", p.rate)
        if p.amount <= 0:
            raise ValueError("payment amount must be positive")
        if p.rate <= 0:
            raise ValueError("rate must be positive")

    total_amount = Fraction(invoice.amount)
    total_booked = Fraction(invoice.booked_eur)

    # Validate the whole request before producing any result.
    open_amount = invoice.amount
    for p in payments:
        if p.amount > open_amount:
            raise ValueError("payment exceeds the amount still open on the invoice")
        open_amount = open_amount - p.amount

    lines: list[PaymentResult] = []
    open_amount = invoice.amount
    open_eur = invoice.booked_eur

    for p in payments:
        eur_received = _round_cent(Fraction(p.amount) / Fraction(p.rate))
        remaining_after = open_amount - p.amount
        if remaining_after == 0:
            cleared = open_eur
        else:
            cleared = _round_cent(total_booked * Fraction(p.amount) / total_amount)
        difference = eur_received - cleared

        lines.append(PaymentResult(
            eur_received=eur_received,
            cleared_eur=cleared,
            difference=difference,
        ))

        open_amount = remaining_after
        open_eur = open_eur - cleared

    return Settlement(lines=lines, open_amount=open_amount, open_eur=open_eur)
