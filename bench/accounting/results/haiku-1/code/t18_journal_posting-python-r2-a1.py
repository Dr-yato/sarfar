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
    return (amount * rate).quantize(_CENT, rounding=ROUND_HALF_UP)


def post_batch(entries: list[Entry], rounding_account: int) -> list[Balance]:
    """`rounding_account` is the number of the rounding differences account.
    Raise ValueError when the batch must be rejected."""
    with localcontext() as ctx:
        ctx.prec = 80

        # account -> [total debits in EUR, total credits in EUR]
        totals: dict[int, list[Decimal]] = {}

        def post(account: int, side: str, amount: Decimal) -> None:
            pair = totals.setdefault(account, [Decimal(0), Decimal(0)])
            if side == "D":
                pair[0] += amount
            else:
                pair[1] += amount

        for entry in entries:
            own_debit = Decimal(0)
            own_credit = Decimal(0)
            eur_debit = Decimal(0)
            eur_credit = Decimal(0)

            for line in entry.lines:
                if line.side not in ("D", "C"):
                    raise ValueError(f"invalid side {line.side!r}")
                if line.amount < 0:
                    raise ValueError("negative line amount")
                if line.side == "D":
                    own_debit += line.amount
                else:
                    own_credit += line.amount

            # An entry must balance in its own currency, or the whole batch is rejected.
            if own_debit != own_credit:
                raise ValueError(
                    f"entry in {entry.currency} does not balance: "
                    f"debits {own_debit}, credits {own_credit}"
                )

            for line in entry.lines:
                eur_amount = _line_to_eur(line.amount, entry.rate)
                if line.side == "D":
                    eur_debit += eur_amount
                else:
                    eur_credit += eur_amount
                post(line.account, line.side, eur_amount)

            # Book the EUR rounding difference so the entry balances in EUR.
            diff = eur_debit - eur_credit
            if diff > 0:
                # Debits higher: credit the rounding account.
                post(rounding_account, "C", diff)
            elif diff < 0:
                # Credits higher: debit the rounding account.
                post(rounding_account, "D", -diff)

        balances: list[Balance] = []
        for account in sorted(totals):
            debit_total, credit_total = totals[account]
            net = debit_total - credit_total
            if net > 0:
                balances.append(Balance(account, "D", net.quantize(_CENT)))
            elif net < 0:
                balances.append(Balance(account, "C", (-net).quantize(_CENT)))

        return balances
