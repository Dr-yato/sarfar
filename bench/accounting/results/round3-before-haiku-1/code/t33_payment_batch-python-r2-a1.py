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


def _normalise_iban(raw: str) -> str:
    """Remove all whitespace and upper-case the IBAN."""
    return "".join(raw.split()).upper()


def _iban_passes_check(iban: str) -> bool:
    """Standard mod-97 check-digit test on a normalised IBAN."""
    if len(iban) < 5 or not iban.isascii() or not iban.isalnum():
        return False
    if not (iban[:2].isalpha() and iban[2:4].isdigit()):
        return False
    rearranged = iban[4:] + iban[:4]
    digits: list[str] = []
    for ch in rearranged:
        if ch.isdigit():
            digits.append(ch)
        elif ch.isalpha():
            digits.append(str(ord(ch) - ord("A") + 10))
        else:
            return False
    return int("".join(digits)) % 97 == 1


def check_batch(payments: list[Payment], payment_limit: Decimal, daily_limit: Decimal,
                released_today: Decimal) -> BatchResult:
    """`payment_limit` is the limit for a single payment and `daily_limit` the limit for one day, both in EUR.
    `released_today` is what was already released today before this batch, in EUR (0 or more)."""
    decisions: list[str] = []
    seen: set[tuple[str, Decimal, str]] = set()
    day_total = Decimal(released_today)

    released_count = 0
    released_total = Decimal("0")
    held_count = 0
    held_total = Decimal("0")

    for payment in payments:
        iban = _normalise_iban(payment.iban)
        key = (iban, payment.amount, payment.reference)

        if not _iban_passes_check(iban):
            decision = "BAD_IBAN"
        elif key in seen:
            decision = "DUPLICATE"
        elif payment.amount > payment_limit:
            decision = "OVER_PAYMENT_LIMIT"
        elif day_total + payment.amount > daily_limit:
            decision = "OVER_DAILY_LIMIT"
        else:
            decision = "RELEASE"

        # Every earlier payment counts for the duplicate check, held or not.
        seen.add(key)

        decisions.append(decision)

        if decision == "RELEASE":
            day_total += payment.amount
            released_count += 1
            released_total += payment.amount
        else:
            held_count += 1
            held_total += payment.amount

    return BatchResult(
        decisions=decisions,
        released_count=released_count,
        released_total=released_total,
        held_count=held_count,
        held_total=held_total,
    )
