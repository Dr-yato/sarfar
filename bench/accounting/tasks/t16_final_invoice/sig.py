from dataclasses import dataclass
from decimal import Decimal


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
    ...
