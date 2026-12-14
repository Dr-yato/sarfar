from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class Line:
    account: int
    side: str
    amount: Decimal


@dataclass
class Entry:
    currency: str
    rate: Decimal
    lines: list[Line]


@dataclass
class Balance:
    account: int
    side: str
    amount: Decimal


def post_batch(entries: list[Entry], rounding_account: int) -> list[Balance]:
    balances: dict[int, Decimal] = {}   # debit minus credit, in EUR

    def book(account, value):
        balances[account] = balances.get(account, Decimal("0.00")) + value

    for e in entries:
        own = sum((l.amount if l.side == "D" else -l.amount for l in e.lines), Decimal(0))
        if own != 0:
            raise ValueError("entry does not balance")
        diff = Decimal("0.00")
        for l in e.lines:
            eur = (l.amount * e.rate).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
            signed = eur if l.side == "D" else -eur
            book(l.account, signed)
            diff += signed
        if diff != 0:
            book(rounding_account, -diff)
    return [Balance(a, "D" if b > 0 else "C", abs(b)) for a, b in sorted(balances.items()) if b != 0]
