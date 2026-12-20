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
    """Convert one line to EUR and round commercially to the cent."""
    with localcontext() as ctx:
        ctx.prec = 100
        value = amount * rate
        return value.quantize(_CENT, rounding=ROUND_HALF_UP)


def post_batch(entries: list[Entry], rounding_account: int) -> list[Balance]:
    """`rounding_account` is the number of the rounding differences account.
    Raise ValueError when the batch must be rejected."""
    # Net EUR movement per account: positive = debit, negative = credit.
    net: dict[int, Decimal] = {}

    def post(account: int, side: str, amount: Decimal) -> None:
        signed = amount if side == "D" else -amount
        net[account] = net.get(account, Decimal("0")) + signed

    # Validate and compute every entry before anything is considered posted.
    prepared: list[tuple[list[tuple[int, str, Decimal]], Decimal]] = []

    for entry in entries:
        own_debit = Decimal("0")
        own_credit = Decimal("0")
        eur_debit = Decimal("0")
        eur_credit = Decimal("0")
        eur_lines: list[tuple[int, str, Decimal]] = []

        for line in entry.lines:
            if line.side not in ("D", "C"):
                raise ValueError(f"invalid side {line.side!r}")
            eur_amount = _line_to_eur(line.amount, entry.rate)
            if line.side == "D":
                own_debit += line.amount
                eur_debit += eur_amount
            else:
                own_credit += line.amount
                eur_credit += eur_amount
            eur_lines.append((line.account, line.side, eur_amount))

        if own_debit != own_credit:
            raise ValueError(
                f"entry in {entry.currency} does not balance: "
                f"debits {own_debit}, credits {own_credit}"
            )

        # Positive difference: EUR debits are higher, so credit the rounding account.
        # Negative difference: EUR credits are higher, so debit the rounding account.
        prepared.append((eur_lines, eur_debit - eur_credit))

    for eur_lines, difference in prepared:
        for account, side, eur_amount in eur_lines:
            post(account, side, eur_amount)
        if difference > 0:
            post(rounding_account, "C", difference)
        elif difference < 0:
            post(rounding_account, "D", -difference)

    result: list[Balance] = []
    for account in sorted(net):
        value = net[account]
        if value == 0:
            continue
        side = "D" if value > 0 else "C"
        result.append(Balance(account=account, side=side, amount=abs(value)))
    return result
