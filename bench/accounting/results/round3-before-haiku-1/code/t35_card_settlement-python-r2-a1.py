from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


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


def _cents(value: Decimal) -> Decimal:
    return value.quantize(_CENT, rounding=ROUND_HALF_UP)


def _sale_fee(contract: Contract, amount: Decimal) -> Decimal:
    with localcontext() as ctx:
        ctx.prec = 50
        percent_part = _cents(amount * contract.percent / Decimal(100))
    fee = percent_part + contract.fixed
    if fee < contract.minimum:
        fee = contract.minimum
    return _cents(fee)


def settle_day(contract: Contract, transactions: list[Transaction], carried: Decimal) -> Settlement:
    """`carried` is what an earlier settlement carried forward: 0.00 or a negative EUR amount."""
    fees: list[Decimal] = []
    sales_total = Decimal("0")
    refunds_total = Decimal("0")
    chargebacks_total = Decimal("0")

    for txn in transactions:
        if txn.kind == "sale":
            fees.append(_sale_fee(contract, txn.amount))
            sales_total += txn.amount
        elif txn.kind == "refund":
            fees.append(Decimal("0.00"))
            refunds_total += txn.amount
        elif txn.kind == "chargeback":
            fees.append(_cents(contract.chargeback_fee))
            chargebacks_total += txn.amount
        else:
            raise ValueError(f"unknown transaction kind: {txn.kind!r}")

    fees_total = _cents(sum(fees, Decimal("0")))
    sales_total = _cents(sales_total)
    refunds_total = _cents(refunds_total)
    chargebacks_total = _cents(chargebacks_total)

    net = _cents(sales_total - refunds_total - chargebacks_total - fees_total + _cents(carried))

    if net < 0:
        payout = Decimal("0.00")
        carried_forward = net
    else:
        payout = net
        carried_forward = Decimal("0.00")

    return Settlement(
        fees=fees,
        sales=sales_total,
        refunds=refunds_total,
        chargebacks=chargebacks_total,
        total_fees=fees_total,
        payout=payout,
        carried_forward=carried_forward,
    )
