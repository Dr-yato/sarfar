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
    """Round a EUR amount commercially (half away from zero) to the cent."""
    return value.quantize(_CENT, rounding=ROUND_HALF_UP)


def _sale_fee(contract: Contract, amount: Decimal) -> Decimal:
    """Fee for one sale: percentage part rounded to the cent, plus fixed part,
    never less than the contract minimum."""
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

    for t in transactions:
        if t.kind == "sale":
            fee = _sale_fee(contract, t.amount)
            sales += t.amount
        elif t.kind == "refund":
            fee = _ZERO
            refunds += t.amount
        elif t.kind == "chargeback":
            fee = _cents(contract.chargeback_fee)
            chargebacks += t.amount
        else:
            raise ValueError(f"unknown transaction kind: {t.kind!r}")
        fees.append(fee)

    sales = _cents(sales)
    refunds = _cents(refunds)
    chargebacks = _cents(chargebacks)
    total_fees = _cents(sum(fees, _ZERO))

    net = sales - refunds - chargebacks - total_fees + _cents(carried)

    if net < _ZERO:
        payout = _ZERO
        carried_forward = _cents(net)
    else:
        payout = _cents(net)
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
