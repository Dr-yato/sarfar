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
    zero = Decimal(0)

    with localcontext() as ctx:
        ctx.prec = 60

        # Validate the whole batch first, so nothing is posted on rejection.
        for e in entries:
            d = zero
            c = zero
            for ln in e.lines:
                if ln.side == "D":
                    d += ln.amount
                elif ln.side == "C":
                    c += ln.amount
                else:
                    raise ValueError("invalid side")
            if d != c:
                raise ValueError("entry does not balance in its currency")

        balances: dict[int, Decimal] = {}  # signed: debit positive

        for e in entries:
            deb = zero
            cred = zero
            for ln in e.lines:
                eur = (ln.amount * e.rate).quantize(cent, rounding=ROUND_HALF_UP)
                if ln.side == "D":
                    deb += eur
                    balances[ln.account] = balances.get(ln.account, zero) + eur
                else:
                    cred += eur
                    balances[ln.account] = balances.get(ln.account, zero) - eur
            diff = deb - cred
            if diff != 0:
                # debits higher -> credit rounding account, and vice versa
                balances[rounding_account] = balances.get(rounding_account, zero) - diff

        result: list[Balance] = []
        for acct in sorted(balances):
            b = balances[acct]
            if b > 0:
                result.append(Balance(acct, "D", b))
            elif b < 0:
                result.append(Balance(acct, "C", -b))
        return result
