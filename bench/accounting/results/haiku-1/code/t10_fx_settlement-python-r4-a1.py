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


def _to_cents(value: Decimal) -> Decimal:
    return value.quantize(_CENT, rounding=ROUND_HALF_UP)


def settle(invoice: Invoice, payments: list[Payment]) -> Settlement:
    """Raise ValueError for a rejected request."""
    if invoice.amount <= 0:
        raise ValueError("invoice amount must be positive")
    if invoice.booked_eur < 0:
        raise ValueError("booked EUR must not be negative")
    if len(invoice.currency) != 3 or invoice.currency.upper() != invoice.currency \
            or invoice.currency == "EUR":
        raise ValueError("invoice currency must be a foreign ISO 4217 code")

    with localcontext() as ctx:
        ctx.prec = 50

        open_amount = invoice.amount
        open_eur = invoice.booked_eur
        lines: list[PaymentResult] = []

        for payment in payments:
            if payment.amount <= 0:
                raise ValueError("payment amount must be positive")
            if payment.rate <= 0:
                raise ValueError("exchange rate must be positive")
            if payment.amount > open_amount:
                raise ValueError("payment exceeds the open amount on the invoice")

            eur_received = _to_cents(payment.amount / payment.rate)

            if payment.amount == open_amount:
                # Final payment: clear whatever booked EUR is still open.
                cleared = open_eur
            else:
                share = invoice.booked_eur * payment.amount / invoice.amount
                cleared = min(_to_cents(share), open_eur)

            difference = eur_received - cleared

            lines.append(
                PaymentResult(
                    eur_received=eur_received,
                    cleared_eur=cleared,
                    difference=difference,
                )
            )

            open_amount = open_amount - payment.amount
            open_eur = open_eur - cleared

        return Settlement(lines=lines, open_amount=open_amount, open_eur=open_eur)
