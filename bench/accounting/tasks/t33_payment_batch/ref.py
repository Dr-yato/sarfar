from dataclasses import dataclass
from decimal import Decimal


@dataclass
class Payment:
    iban: str        # the beneficiary's account, as it was typed
    amount: Decimal  # EUR, above zero
    reference: str   # the payment reference


@dataclass
class BatchResult:
    decisions: list[str]     # one per payment, in batch order: "RELEASE", "BAD_IBAN", "DUPLICATE", "OVER_PAYMENT_LIMIT" or "OVER_DAILY_LIMIT"
    released_count: int
    released_total: Decimal  # EUR
    held_count: int
    held_total: Decimal      # EUR


def _account(typed: str) -> str:
    """The IBAN without spaces and in capitals."""
    return typed.replace(" ", "").upper()


def _iban_ok(iban: str) -> bool:
    """The mod-97 test of ISO 13616 on an IBAN without spaces."""
    if len(iban) < 5 or not all(ch in "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ" for ch in iban):
        return False
    moved = iban[4:] + iban[:4]
    return int("".join(str(int(ch, 36)) for ch in moved)) % 97 == 1


def check_batch(payments: list[Payment], payment_limit: Decimal, daily_limit: Decimal,
                released_today: Decimal) -> BatchResult:
    """`payment_limit` is the limit for a single payment and `daily_limit` the limit for one day, both in EUR.
    `released_today` is what was already released today before this batch, in EUR (0 or more)."""
    decisions = []
    seen = set()
    day_total = released_today
    released_count = held_count = 0
    released_total = held_total = Decimal("0.00")
    for p in payments:
        account = _account(p.iban)
        key = (account, p.amount, p.reference)
        if not _iban_ok(account):
            decision = "BAD_IBAN"
        elif key in seen:
            decision = "DUPLICATE"
        elif p.amount > payment_limit:
            decision = "OVER_PAYMENT_LIMIT"
        elif day_total + p.amount > daily_limit:
            decision = "OVER_DAILY_LIMIT"
        else:
            decision = "RELEASE"
        seen.add(key)
        decisions.append(decision)
        if decision == "RELEASE":
            day_total += p.amount
            released_count += 1
            released_total += p.amount
        else:
            held_count += 1
            held_total += p.amount
    return BatchResult(decisions, released_count, released_total, held_count, held_total)
