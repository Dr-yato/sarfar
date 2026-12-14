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
    with localcontext() as ctx:
        ctx.prec = 60

        # Validate the whole batch first.
        for e in entries:
            debits = Decimal(0)
            credits = Decimal(0)
            for ln in e.lines:
                if ln.side == "D":
                    debits += ln.amount
                elif ln.side == "C":
                    credits += ln.amount
                else:
                    raise ValueError("invalid line side")
            if debits != credits:
                raise ValueError("entry does not balance")
            if e.rate <= 0:
                raise ValueError("invalid rate")

        net: dict[int, Decimal] = {}  # debit positive, credit negative

        def add(acc: int, v: Decimal) -> None:
            net[acc] = net.get(acc, Decimal(0)) + v

        for e in entries:
            d_eur = Decimal(0)
            c_eur = Decimal(0)
            for ln in e.lines:
                eur = (ln.amount * e.rate).quantize(cent, rounding=ROUND_HALF_UP)
                if ln.side == "D":
                    d_eur += eur
                    add(ln.account, eur)
                else:
                    c_eur += eur
                    add(ln.account, -eur)
            diff = d_eur - c_eur
            if diff > 0:
                add(rounding_account, -diff)
            elif diff < 0:
                add(rounding_account, -diff)  # diff negative -> debit positive

        result = []
        for acc in sorted(net):
            v = net[acc]
            if v == 0:
                continue
            if v > 0:
                result.append(Balance(acc, "D", v))
            else:
                result.append(Balance(acc, "C", -v))
        return result
