from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class Deposit:
    net: Decimal
    vat: Decimal
    paid: Decimal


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
    zero = Decimal("0.00")
    dep_net = sum((d.net for d in deposits), zero)
    dep_vat = sum((d.vat for d in deposits), zero)
    received = sum((d.paid for d in deposits), zero)
    if dep_net > contract_net:
        raise ValueError("deposit invoices exceed the contract net")
    vat = (contract_net * vat_pct / 100).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
    gross = contract_net + vat
    return FinalInvoice(contract_net, vat, gross, dep_net, dep_vat, contract_net - dep_net, vat - dep_vat,
                        received, gross - received)
