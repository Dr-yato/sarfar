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


def _normalize_iban(raw: str) -> str:
    """Remove whitespace and upper-case the IBAN so it can be compared and checked."""
    return "".join(ch for ch in raw if not ch.isspace()).upper()


def _iban_check_digits_ok(raw: str) -> bool:
    """Standard mod-97 IBAN test. Returns False for empty or non-alphanumeric input."""
    s = _normalize_iban(raw)
    if not s or not all(ch.isascii() and ch.isalnum() for ch in s):
        return False
    rearranged = s[4:] + s[:4]
    digits = []
    for ch in rearranged:
        if ch.isdigit():
            digits.append(ch)
        else:
            digits.append(str(ord(ch) - ord("A") + 10))
    return int("".join(digits)) % 97 == 1


def check_batch(payments: list[Payment], payment_limit: Decimal, daily_limit: Decimal,
                released_today: Decimal) -> BatchResult:
    """`payment_limit` is the limit for a single payment and `daily_limit` the limit for one day, both in EUR.
    `released_today` is what was already released today before this batch, in EUR (0 or more)."""
    decisions: list[str] = []
    seen: set[tuple[str, Decimal, str]] = set()
    running = Decimal(released_today)

    released_count = 0
    released_total = Decimal(0)
    held_count = 0
    held_total = Decimal(0)

    for p in payments:
        if not _iban_check_digits_ok(p.iban):
            decision = "BAD_IBAN"
        else:
            key = (_normalize_iban(p.iban), p.amount, p.reference)
            if key in seen:
                decision = "DUPLICATE"
            elif p.amount > payment_limit:
                decision = "OVER_PAYMENT_LIMIT"
            elif running + p.amount > daily_limit:
                decision = "OVER_DAILY_LIMIT"
            else:
                decision = "RELEASE"
                running += p.amount
            # Every payment with a valid IBAN counts as an earlier payment,
            # whether it was released or held.
            seen.add(key)

        decisions.append(decision)
        if decision == "RELEASE":
            released_count += 1
            released_total += p.amount
        else:
            held_count += 1
            held_total += p.amount

    return BatchResult(
        decisions=decisions,
        released_count=released_count,
        released_total=released_total,
        held_count=held_count,
        held_total=held_total,
    )
