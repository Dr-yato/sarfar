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


def post_batch(entries: list[Entry], rounding_account: int) -> list[Balance]:
    """`rounding_account` is the number of the rounding differences account.
    Raise ValueError when the batch must be rejected."""
    cent = Decimal("0.01")
    net: dict[int, Decimal] = {}

    with localcontext() as ctx:
        ctx.prec = 60
        for entry in entries:
            debit_native = Decimal(0)
            credit_native = Decimal(0)
            debit_eur = Decimal(0)
            credit_eur = Decimal(0)
            posted: list[tuple[int, Decimal]] = []
            for line in entry.lines:
                if line.side == "D":
                    sign = 1
                    debit_native += line.amount
                elif line.side == "C":
                    sign = -1
                    credit_native += line.amount
                else:
                    raise ValueError("invalid side: %r" % (line.side,))
                eur = (line.amount * entry.rate).quantize(cent, rounding=ROUND_HALF_UP)
                if sign == 1:
                    debit_eur += eur
                else:
                    credit_eur += eur
                posted.append((line.account, eur * sign))
            if debit_native != credit_native:
                raise ValueError("entry does not balance")
            diff = debit_eur - credit_eur
            if diff != 0:
                # debits higher -> credit the rounding account
                posted.append((rounding_account, -diff))
            for acct, val in posted:
                net[acct] = net.get(acct, Decimal(0)) + val

    result = []
    for acct in sorted(net):
        val = net[acct]
        if val > 0:
            result.append(Balance(acct, "D", val))
        elif val < 0:
            result.append(Balance(acct, "C", -val))
    return result
