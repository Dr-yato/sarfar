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
            if entry.rate <= 0:
                raise ValueError("invalid rate")
            deb = Decimal(0)
            cred = Decimal(0)
            deb_eur = Decimal(0)
            cred_eur = Decimal(0)
            booked: list[tuple[int, Decimal]] = []
            for ln in entry.lines:
                if ln.amount < 0:
                    raise ValueError("negative amount")
                eur = (ln.amount * entry.rate).quantize(_CENT, rounding=ROUND_HALF_UP)
                if ln.side == "D":
                    deb += ln.amount
                    deb_eur += eur
                    booked.append((ln.account, eur))
                elif ln.side == "C":
                    cred += ln.amount
                    cred_eur += eur
                    booked.append((ln.account, -eur))
                else:
                    raise ValueError("invalid side")
            if deb != cred:
                raise ValueError("entry does not balance")
            for acc, v in booked:
                net[acc] = net.get(acc, Decimal(0)) + v
            diff = deb_eur - cred_eur
            if diff != 0:
                # debits higher -> credit rounding account; otherwise debit it
                net[rounding_account] = net.get(rounding_account, Decimal(0)) - diff

    result: list[Balance] = []
    for acc in sorted(net):
        v = net[acc]
        if v > 0:
            result.append(Balance(acc, "D", v))
        elif v < 0:
            result.append(Balance(acc, "C", -v))
    return result
