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


def _to_eur(amount: Decimal, rate: Decimal) -> Decimal:
    return (amount * rate).quantize(_CENT, rounding=ROUND_HALF_UP)


def _check_entry(entry: Entry) -> None:
    debits = Decimal(0)
    credits = Decimal(0)
    for line in entry.lines:
        if line.side == "D":
            debits += line.amount
        elif line.side == "C":
            credits += line.amount
        else:
            raise ValueError(f"invalid side {line.side!r} on account {line.account}")
    if debits != credits:
        raise ValueError(
            f"entry in {entry.currency} is unbalanced: debits {debits}, credits {credits}"
        )


def post_batch(entries: list[Entry], rounding_account: int) -> list[Balance]:
    """`rounding_account` is the number of the rounding differences account.
    Raise ValueError when the batch must be rejected."""
    # Validate the whole batch before computing anything.
    for entry in entries:
        _check_entry(entry)

    with localcontext() as ctx:
        ctx.prec = 60

        # Net EUR balance per account: positive means debit, negative means credit.
        net: dict[int, Decimal] = {}

        for entry in entries:
            entry_debits = Decimal(0)
            entry_credits = Decimal(0)
            for line in entry.lines:
                eur = _to_eur(line.amount, entry.rate)
                current = net.get(line.account, Decimal(0))
                if line.side == "D":
                    net[line.account] = current + eur
                    entry_debits += eur
                else:
                    net[line.account] = current - eur
                    entry_credits += eur

            # Book the EUR rounding difference so the entry balances in EUR.
            # diff > 0 (debits higher) -> credit the rounding account;
            # diff < 0 (credits higher) -> debit the rounding account.
            diff = entry_debits - entry_credits
            if diff != 0:
                net[rounding_account] = net.get(rounding_account, Decimal(0)) - diff

        result: list[Balance] = []
        for account in sorted(net):
            value = net[account]
            if value == 0:
                continue
            side = "D" if value > 0 else "C"
            result.append(Balance(account=account, side=side, amount=abs(value)))
        return result
