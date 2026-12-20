from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class Line:
    account: int
    side: str          # "D" for debit, "C" for credit
    amount: Decimal    # in the entry's currency, always positive


@dataclass
class Entry:
    currency: str      # ISO 4217 code
    rate: Decimal      # EUR per unit of the entry's currency; 1 for EUR
    lines: list[Line]


@dataclass
class Balance:
    account: int
    side: str          # "D" or "C"
    amount: Decimal    # EUR, always positive


_CENT = Decimal("0.01")


def post_batch(entries: list[Entry], rounding_account: int) -> list[Balance]:
    """`rounding_account` is the number of the rounding differences account.
    Raise ValueError when the batch must be rejected."""
    net: dict[int, Decimal] = {}  # debit positive, credit negative

    with localcontext() as ctx:
        ctx.prec = 60
        for entry in entries:
            debits = Decimal(0)
            credits = Decimal(0)
            debits_eur = Decimal(0)
            credits_eur = Decimal(0)
            booked: list[tuple[int, Decimal]] = []
            for line in entry.lines:
                if line.side not in ("D", "C"):
                    raise ValueError("invalid side")
                if line.amount <= 0:
                    raise ValueError("amount must be positive")
                eur = (line.amount * entry.rate).quantize(_CENT, rounding=ROUND_HALF_UP)
                if line.side == "D":
                    debits += line.amount
                    debits_eur += eur
                    booked.append((line.account, eur))
                else:
                    credits += line.amount
                    credits_eur += eur
                    booked.append((line.account, -eur))
            if debits != credits:
                raise ValueError("entry does not balance")
            diff = debits_eur - credits_eur
            if diff != 0:
                # debits higher -> credit rounding account; otherwise debit it
                booked.append((rounding_account, -diff))
            for account, amt in booked:
                net[account] = net.get(account, Decimal(0)) + amt

    result: list[Balance] = []
    for account in sorted(net):
        amt = net[account]
        if amt > 0:
            result.append(Balance(account, "D", amt))
        elif amt < 0:
            result.append(Balance(account, "C", -amt))
    return result
