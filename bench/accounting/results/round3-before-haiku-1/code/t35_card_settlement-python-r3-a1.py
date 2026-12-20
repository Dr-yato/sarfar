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
_ZERO = Decimal("0.00")
_HUNDRED = Decimal(100)


def _cents(value: Decimal) -> Decimal:
    return Decimal(value).quantize(_CENT, rounding=ROUND_HALF_UP)


def _sale_fee(contract: Contract, amount: Decimal) -> Decimal:
    percentage_part = _cents(amount * contract.percent / _HUNDRED)
    fee = percentage_part + contract.fixed
    if fee < contract.minimum:
        fee = contract.minimum
    return _cents(fee)


def settle_day(contract: Contract, transactions: list[Transaction], carried: Decimal) -> Settlement:
    """`carried` is what an earlier settlement carried forward: 0.00 or a negative EUR amount."""
    fees: list[Decimal] = []
    sales = _ZERO
    refunds = _ZERO
    chargebacks = _ZERO

    for txn in transactions:
        amount = Decimal(txn.amount)
        if txn.kind == "sale":
            sales += amount
            fees.append(_sale_fee(contract, amount))
        elif txn.kind == "refund":
            refunds += amount
            fees.append(_ZERO)
        elif txn.kind == "chargeback":
            chargebacks += amount
            fees.append(_cents(contract.chargeback_fee))
        else:
            raise ValueError(f"unknown transaction kind: {txn.kind!r}")

    sales = _cents(sales)
    refunds = _cents(refunds)
    chargebacks = _cents(chargebacks)
    fees = [_cents(f) for f in fees]
    total_fees = _cents(sum(fees, _ZERO))

    net = _cents(sales - refunds - chargebacks - total_fees + _cents(carried))

    if net < _ZERO:
        payout = _ZERO
        carried_forward = net
    else:
        payout = net
        carried_forward = _ZERO

    return Settlement(
        fees=fees,
        sales=sales,
        refunds=refunds,
        chargebacks=chargebacks,
        total_fees=total_fees,
        payout=payout,
        carried_forward=carried_forward,
    )
