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


def _cents(value: Decimal) -> Decimal:
    """Round a EUR amount commercially (half away from zero) to the cent."""
    return value.quantize(_CENT, rounding=ROUND_HALF_UP)


def _sale_fee(contract: Contract, amount: Decimal) -> Decimal:
    """Fee on one sale: percentage part rounded to the cent, plus the fixed
    amount, but never less than the contract minimum."""
    percent_part = _cents(amount * contract.percent / Decimal(100))
    fee = _cents(percent_part + contract.fixed)
    if fee < contract.minimum:
        fee = _cents(contract.minimum)
    return fee


def settle_day(contract: Contract, transactions: list[Transaction], carried: Decimal) -> Settlement:
    """`carried` is what an earlier settlement carried forward: 0.00 or a negative EUR amount."""
    fees: list[Decimal] = []
    sales = _ZERO
    refunds = _ZERO
    chargebacks = _ZERO

    for tx in transactions:
        if tx.kind == "sale":
            sales += tx.amount
            fees.append(_sale_fee(contract, tx.amount))
        elif tx.kind == "refund":
            refunds += tx.amount
            fees.append(_ZERO)
        elif tx.kind == "chargeback":
            chargebacks += tx.amount
            fees.append(_cents(contract.chargeback_fee))
        else:
            raise ValueError(f"unknown transaction kind: {tx.kind!r}")

    sales = _cents(sales)
    refunds = _cents(refunds)
    chargebacks = _cents(chargebacks)
    total_fees = _cents(sum(fees, _ZERO))

    net = sales - refunds - chargebacks - total_fees + _cents(carried)

    if net < 0:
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
