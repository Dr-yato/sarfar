from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


CENT = Decimal("0.01")


@dataclass
class Deposit:
    net: Decimal    # as printed on the deposit invoice
    vat: Decimal    # as printed on the deposit invoice
    paid: Decimal   # money received on this deposit invoice so far (0 if unpaid)


@dataclass
class FinalInvoice:
    net: Decimal
    vat: Decimal
    gross: Decimal
    deposits_net: Decimal
    deposits_vat: Decimal
    remaining_net: Decimal
    remaining_vat: Decimal
    received: Decimal
    amount_due: Decimal


def final_invoice(contract_net: Decimal, vat_pct: Decimal, deposits: list[Deposit]) -> FinalInvoice:
    """`vat_pct` is the VAT rate of the final invoice in percent (19 means 19%). All amounts
    are in EUR. Raise ValueError when the final invoice must be rejected."""
    net = Decimal(contract_net)
    rate = Decimal(vat_pct)

    # VAT on the whole contract, rounded commercially to the cent.
    vat = (net * rate.scaleb(-2)).quantize(CENT, rounding=ROUND_HALF_UP)
    gross = net + vat

    # Deposit figures are taken as printed; VAT is not recomputed.
    deposits_net = sum((d.net for d in deposits), Decimal(0))
    deposits_vat = sum((d.vat for d in deposits), Decimal(0))
    received = sum((d.paid for d in deposits), Decimal(0))

    if deposits_net > net:
        raise ValueError(
            "deposit invoices exceed the contract net; "
            "correct the deposit invoices before issuing the final invoice"
        )

    remaining_net = net - deposits_net
    remaining_vat = vat - deposits_vat

    # The final invoice replaces the deposits, so the customer owes the
    # contract gross less everything already received. Negative means refund.
    amount_due = gross - received

    return FinalInvoice(
        net=net,
        vat=vat,
        gross=gross,
        deposits_net=deposits_net,
        deposits_vat=deposits_vat,
        remaining_net=remaining_net,
        remaining_vat=remaining_vat,
        received=received,
        amount_due=amount_due,
    )
