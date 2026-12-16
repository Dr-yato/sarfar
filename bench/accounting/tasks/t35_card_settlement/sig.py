from dataclasses import dataclass
from decimal import Decimal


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


def settle_day(contract: Contract, transactions: list[Transaction], carried: Decimal) -> Settlement:
    """`carried` is what an earlier settlement carried forward: 0.00 or a negative EUR amount."""
    ...
