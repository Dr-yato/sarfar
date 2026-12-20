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


def final_invoice(contract_net: Decimal, vat_pct: Decimal, deposits: list[Deposit]) -> FinalInvoice:
    """`vat_pct` is the VAT rate of the final invoice in percent (19 means 19%). All amounts
    are in EUR. Raise ValueError when the final invoice must be rejected."""
    cent = Decimal("0.01")
    with localcontext() as ctx:
        ctx.prec = 60
        if contract_net < 0:
            raise ValueError("contract net must not be negative")
        if vat_pct < 0:
            raise ValueError("VAT rate must not be negative")

        vat = (contract_net * vat_pct / Decimal(100)).quantize(cent, rounding=ROUND_HALF_UP)
        gross = contract_net + vat

        deposits_net = sum((d.net for d in deposits), Decimal(0))
        deposits_vat = sum((d.vat for d in deposits), Decimal(0))
        received = sum((d.paid for d in deposits), Decimal(0))

        if deposits_net > contract_net:
            raise ValueError("deposit invoices exceed contract net")

        remaining_net = contract_net - deposits_net
        remaining_vat = vat - deposits_vat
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
