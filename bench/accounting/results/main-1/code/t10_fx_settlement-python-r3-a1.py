from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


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


def _r(x: Decimal) -> Decimal:
    return x.quantize(_CENT, rounding=ROUND_HALF_UP)


def settle(invoice: Invoice, payments: list[Payment]) -> Settlement:
    """Raise ValueError for a rejected request."""
    if invoice.amount <= 0:
        raise ValueError("invoice amount must be positive")

    lines: list[PaymentResult] = []
    open_amount = invoice.amount
    open_eur = _r(invoice.booked_eur)
    booked = invoice.booked_eur

    with localcontext() as ctx:
        ctx.prec = 60
        for p in payments:
            if p.amount <= 0:
                raise ValueError("payment amount must be positive")
            if p.rate <= 0:
                raise ValueError("rate must be positive")
            if p.amount > open_amount:
                raise ValueError("payment exceeds open amount")

            received = _r(p.amount / p.rate)
            if p.amount == open_amount:
                cleared = open_eur
            else:
                cleared = _r(booked * p.amount / invoice.amount)
                if cleared > open_eur:
                    cleared = open_eur

            lines.append(PaymentResult(received, cleared, received - cleared))
            open_amount -= p.amount
            open_eur -= cleared

    return Settlement(lines=lines, open_amount=open_amount, open_eur=open_eur)
