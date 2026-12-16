from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class Contract:
    percent: Decimal
    fixed: Decimal
    minimum: Decimal
    chargeback_fee: Decimal


@dataclass
class Transaction:
    reference: str
    kind: str
    amount: Decimal


@dataclass
class Settlement:
    fees: list[Decimal]
    sales: Decimal
    refunds: Decimal
    chargebacks: Decimal
    total_fees: Decimal
    payout: Decimal
    carried_forward: Decimal


CENT = Decimal("0.01")


def settle_day(contract: Contract, transactions: list[Transaction], carried: Decimal) -> Settlement:
    zero = Decimal("0.00")
    fees, sales, refunds, chargebacks = [], zero, zero, zero
    for t in transactions:
        if t.kind == "sale":
            fee = (t.amount * contract.percent / 100).quantize(CENT, rounding=ROUND_HALF_UP) + contract.fixed
            fee = max(fee, contract.minimum)
            sales += t.amount
        elif t.kind == "refund":
            fee = zero
            refunds += t.amount
        else:
            fee = contract.chargeback_fee
            chargebacks += t.amount
        fees.append(fee)
    total_fees = sum(fees, zero)
    net = sales - refunds - chargebacks - total_fees + carried
    if net >= 0:
        return Settlement(fees, sales, refunds, chargebacks, total_fees, net, zero)
    return Settlement(fees, sales, refunds, chargebacks, total_fees, zero, net)
