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


def _to_cents(value: Decimal) -> Decimal:
    """Round a EUR amount commercially (half away from zero) to the cent."""
    return value.quantize(_CENT, rounding=ROUND_HALF_UP)


def _sale_fee(contract: Contract, amount: Decimal) -> Decimal:
    """Fee on one sale: percentage part rounded to the cent, plus fixed part,
    but never less than the contract minimum."""
    percentage_part = _to_cents(amount * contract.percent / Decimal(100))
    fee = _to_cents(percentage_part + contract.fixed)
    if fee < contract.minimum:
        fee = _to_cents(contract.minimum)
    return fee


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
            fee = _to_cents(contract.chargeback_fee)
            chargebacks += t.amount
        else:
            raise ValueError(f"unknown transaction kind: {t.kind!r}")
        fees.append(fee)

    sales = _to_cents(sales)
    refunds = _to_cents(refunds)
    chargebacks = _to_cents(chargebacks)
    total_fees = _to_cents(sum(fees, _ZERO))

    net = _to_cents(sales - refunds - chargebacks - total_fees + _to_cents(carried))

    if net < 0:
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
