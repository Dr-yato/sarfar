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
_PREC = 80


def _to_eur(amount: Decimal, rate: Decimal) -> Decimal:
    """Convert a line amount to EUR and round commercially to the cent."""
    return (amount * rate).quantize(_CENT, rounding=ROUND_HALF_UP)


def post_batch(entries: list[Entry], rounding_account: int) -> list[Balance]:
    """`rounding_account` is the number of the rounding differences account.
    Raise ValueError when the batch must be rejected."""
    with localcontext() as ctx:
        ctx.prec = _PREC

        # Validate every entry in its own currency before posting anything.
        for entry in entries:
            debit_total = Decimal(0)
            credit_total = Decimal(0)
            for line in entry.lines:
                if line.side not in ("D", "C"):
                    raise ValueError(f"invalid side {line.side!r} on account {line.account}")
                if line.amount <= 0:
                    raise ValueError(f"non-positive amount on account {line.account}")
                if line.side == "D":
                    debit_total += line.amount
                else:
                    credit_total += line.amount
            if debit_total != credit_total:
                raise ValueError(
                    f"entry in {entry.currency} does not balance: "
                    f"debits {debit_total}, credits {credit_total}"
                )

        # Post every line in EUR, balancing each entry through the rounding account.
        net: dict[int, Decimal] = {}
        for entry in entries:
            debit_eur = Decimal(0)
            credit_eur = Decimal(0)
            for line in entry.lines:
                eur = _to_eur(line.amount, entry.rate)
                if line.side == "D":
                    debit_eur += eur
                    net[line.account] = net.get(line.account, Decimal(0)) + eur
                else:
                    credit_eur += eur
                    net[line.account] = net.get(line.account, Decimal(0)) - eur

            diff = debit_eur - credit_eur
            if diff != 0:
                # Debits higher -> credit the rounding account; otherwise debit it.
                net[rounding_account] = net.get(rounding_account, Decimal(0)) - diff

        # Build the result: nonzero balances sorted by account number.
        result: list[Balance] = []
        for account in sorted(net):
            value = net[account].quantize(_CENT, rounding=ROUND_HALF_UP)
            if value == 0:
                continue
            side = "D" if value > 0 else "C"
            result.append(Balance(account=account, side=side, amount=abs(value)))
        return result
