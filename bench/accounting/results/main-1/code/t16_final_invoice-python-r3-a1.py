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
        ctx.prec = 50
        net = Decimal(contract_net).quantize(cent, rounding=ROUND_HALF_UP)
        vat = (net * Decimal(vat_pct) / Decimal(100)).quantize(cent, rounding=ROUND_HALF_UP)
        gross = net + vat
        dn = sum((d.net for d in deposits), Decimal(0))
        dv = sum((d.vat for d in deposits), Decimal(0))
        received = sum((d.paid for d in deposits), Decimal(0))
        if dn > net:
            raise ValueError("deposit invoices exceed contract net")
        return FinalInvoice(
            net=net,
            vat=vat,
            gross=gross,
            deposits_net=dn,
            deposits_vat=dv,
            remaining_net=net - dn,
            remaining_vat=vat - dv,
            received=received,
            amount_due=gross - received,
        )
