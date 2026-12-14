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


def _commercial_round(amount: Decimal) -> Decimal:
    """Round to the cent, halves away from zero."""
    return amount.quantize(_CENT, rounding=ROUND_HALF_UP)


def final_invoice(contract_net: Decimal, vat_pct: Decimal, deposits: list[Deposit]) -> FinalInvoice:
    """`vat_pct` is the VAT rate of the final invoice in percent (19 means 19%). All amounts
    are in EUR. Raise ValueError when the final invoice must be rejected."""
    with localcontext() as ctx:
        ctx.prec = 50

        contract_net = Decimal(contract_net)
        vat_pct = Decimal(vat_pct)

        contract_vat = _commercial_round(contract_net * vat_pct / Decimal(100))
        contract_gross = contract_net + contract_vat

        deposits_net = sum((d.net for d in deposits), Decimal(0))
        deposits_vat = sum((d.vat for d in deposits), Decimal(0))
        received = sum((d.paid for d in deposits), Decimal(0))

        if deposits_net > contract_net:
            raise ValueError(
                "deposit invoices exceed the contract net; "
                "correct the deposit invoices before issuing the final invoice"
            )

        remaining_net = contract_net - deposits_net
        remaining_vat = contract_vat - deposits_vat
        amount_due = contract_gross - received

        return FinalInvoice(
            net=contract_net,
            vat=contract_vat,
            gross=contract_gross,
            deposits_net=deposits_net,
            deposits_vat=deposits_vat,
            remaining_net=remaining_net,
            remaining_vat=remaining_vat,
            received=received,
            amount_due=amount_due,
        )
