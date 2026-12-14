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


def _line_to_eur(amount: Decimal, rate: Decimal) -> Decimal:
    with localcontext() as ctx:
        ctx.prec = 60
        return (amount * rate).quantize(_CENT, rounding=ROUND_HALF_UP)


def _check_entry_balances(entry: Entry, index: int) -> None:
    debit_total = Decimal("0")
    credit_total = Decimal("0")
    with localcontext() as ctx:
        ctx.prec = 60
        for line in entry.lines:
            if line.side == "D":
                debit_total += line.amount
            elif line.side == "C":
                credit_total += line.amount
            else:
                raise ValueError(
                    f"entry {index}: invalid side {line.side!r}"
                )
    if debit_total != credit_total:
        raise ValueError(
            f"entry {index} ({entry.currency}) does not balance: "
            f"debits {debit_total}, credits {credit_total}"
        )


def post_batch(entries: list[Entry], rounding_account: int) -> list[Balance]:
    """`rounding_account` is the number of the rounding differences account.
    Raise ValueError when the batch must be rejected."""
    # Validate the whole batch before posting anything.
    for index, entry in enumerate(entries):
        _check_entry_balances(entry, index)

    # Signed EUR balances: positive means net debit, negative means net credit.
    totals: dict[int, Decimal] = {}

    for entry in entries:
        entry_diff = Decimal("0")  # EUR debits minus EUR credits for this entry
        for line in entry.lines:
            eur = _line_to_eur(line.amount, entry.rate)
            signed = eur if line.side == "D" else -eur
            entry_diff += signed
            totals[line.account] = totals.get(line.account, Decimal("0")) + signed

        if entry_diff != 0:
            # Debits higher -> credit the rounding account; otherwise debit it.
            totals[rounding_account] = (
                totals.get(rounding_account, Decimal("0")) - entry_diff
            )

    result: list[Balance] = []
    for account in sorted(totals):
        value = totals[account]
        if value == 0:
            continue
        side = "D" if value > 0 else "C"
        amount = abs(value).quantize(_CENT, rounding=ROUND_HALF_UP)
        result.append(Balance(account=account, side=side, amount=amount))

    return result
