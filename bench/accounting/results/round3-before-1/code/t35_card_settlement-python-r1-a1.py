from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP

_CENT = Decimal("0.01")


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
            pct = _q(t.amount * contract.percent / Decimal(100))
            fee = pct + contract.fixed
            if fee < contract.minimum:
                fee = contract.minimum
            fees.append(_q(fee))
            sales += t.amount
        elif t.kind == "refund":
            fees.append(Decimal("0.00"))
            refunds += t.amount
        elif t.kind == "chargeback":
            fees.append(_q(contract.chargeback_fee))
            chargebacks += t.amount
        else:
            raise ValueError(f"unknown transaction kind: {t.kind!r}")

    total_fees = sum(fees, Decimal("0.00"))
    net = sales - refunds - chargebacks - total_fees + carried
    if net < 0:
        payout = Decimal("0.00")
        carry = _q(net)
    else:
        payout = _q(net)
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
