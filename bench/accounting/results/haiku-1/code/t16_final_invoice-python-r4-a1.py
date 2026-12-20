from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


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


_CENT = Decimal("0.01")
_HUNDRED_TH = Decimal("0.01")


def final_invoice(contract_net: Decimal, vat_pct: Decimal, deposits: list[Deposit]) -> FinalInvoice:
    """`vat_pct` is the VAT rate of the final invoice in percent (19 means 19%). All amounts
    are in EUR. Raise ValueError when the final invoice must be rejected."""
    with localcontext() as ctx:
        ctx.prec = 60

        # VAT on the whole contract, rounded commercially (half away from zero) to the cent.
        vat = (contract_net * vat_pct * _HUNDRED_TH).quantize(_CENT, rounding=ROUND_HALF_UP)
        gross = contract_net + vat

        # Deposit figures are taken exactly as printed; VAT is not recalculated.
        deposits_net = sum((d.net for d in deposits), Decimal(0))
        deposits_vat = sum((d.vat for d in deposits), Decimal(0))
        received = sum((d.paid for d in deposits), Decimal(0))

        if deposits_net > contract_net:
            raise ValueError(
                "deposit invoices exceed the contract net; the final invoice is rejected"
            )

        remaining_net = contract_net - deposits_net
        remaining_vat = vat - deposits_vat

        # The final invoice replaces the deposit invoices: the customer owes the contract
        # gross less everything actually received. A negative result is a refund.
        amount_due = gross - received

    return FinalInvoice(
        net=contract_net,
        vat=vat,
        gross=gross,
        deposits_net=deposits_net,
        deposits_vat=deposits_vat,
        remaining_net=remaining_net,
        remaining_vat=remaining_vat,
        received=received,
        amount_due=amount_due,
    )
