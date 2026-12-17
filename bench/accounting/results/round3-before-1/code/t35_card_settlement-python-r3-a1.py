from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class Contract:
    percent: Decimal         # 1.40 means 1.40%
    fixed: Decimal           # per sale, EUR; 0 if none
    minimum: Decimal         # per sale, EUR; 0 if none
    chargeback_fee: Decimal  # EUR


@dataclass
class Transaction:
    reference: str
    kind: str        # "sale", "refund" or "chargeback"
    amount: Decimal  # EUR, always positive


@dataclass
class Settlement:
    fees: list[Decimal]   # one per transaction, in the order given
    sales: Decimal
    refunds: Decimal
    chargebacks: Decimal
    total_fees: Decimal
    payout: Decimal
    carried_forward: Decimal


_CENT = Decimal("0.01")


def _q(d: Decimal) -> Decimal:
    return d.quantize(_CENT, rounding=ROUND_HALF_UP)


def settle_day(contract: Contract, transactions: list[Transaction], carried: Decimal) -> Settlement:
    """`carried` is what an earlier settlement carried forward: 0.00 or a negative EUR amount."""
    fees: list[Decimal] = []
    sales = Decimal("0.00")
    refunds = Decimal("0.00")
    chargebacks = Decimal("0.00")

    for t in transactions:
        if t.kind == "sale":
            pct_part = _q(t.amount * contract.percent / Decimal(100))
            fee = pct_part + contract.fixed
            if fee < contract.minimum:
                fee = contract.minimum
            fee = _q(fee)
            sales += t.amount
        elif t.kind == "refund":
            fee = Decimal("0.00")
            refunds += t.amount
        elif t.kind == "chargeback":
            fee = _q(contract.chargeback_fee)
            chargebacks += t.amount
        else:
            raise ValueError(f"unknown transaction kind: {t.kind}")
        fees.append(fee)

    total_fees = sum(fees, Decimal("0.00"))
    net = sales - refunds - chargebacks - total_fees + carried
    net = _q(net)
    if net < 0:
        payout = Decimal("0.00")
        carry = net
    else:
        payout = net
        carry = Decimal("0.00")

    return Settlement(
        fees=fees,
        sales=_q(sales),
        refunds=_q(refunds),
        chargebacks=_q(chargebacks),
        total_fees=_q(total_fees),
        payout=payout,
        carried_forward=carry,
    )
