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


_ALNUM = frozenset("0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ")
_DIGITS = "0123456789"
_UPPER = "ABCDEFGHIJKLMNOPQRSTUVWXYZ"


def _normalize_iban(raw: str) -> str:
    """Drop all whitespace and upper-case the IBAN."""
    return "".join(ch for ch in raw if not ch.isspace()).upper()


def _iban_ok(raw: str) -> bool:
    """ISO 13616 mod-97 check. Structure: 2 letters, 2 digits, then alphanumerics."""
    s = _normalize_iban(raw)
    if len(s) < 4:
        return False
    if not all(ch in _ALNUM for ch in s):
        return False
    if not all(ch in _UPPER for ch in s[:2]):
        return False
    if not all(ch in _DIGITS for ch in s[2:4]):
        return False
    rearranged = s[4:] + s[:4]
    digits = "".join(str(int(ch, 36)) for ch in rearranged)
    return int(digits) % 97 == 1


def check_batch(payments: list[Payment], payment_limit: Decimal, daily_limit: Decimal,
                released_today: Decimal) -> BatchResult:
    """`payment_limit` is the limit for a single payment and `daily_limit` the limit for one day, both in EUR.
    `released_today` is what was already released today before this batch, in EUR (0 or more)."""
    decisions: list[str] = []
    seen: list[tuple[str, Decimal, str]] = []  # (normalized iban, amount, reference) of all earlier payments
    running = Decimal(released_today)

    released_count = 0
    released_total = Decimal("0")
    held_count = 0
    held_total = Decimal("0")

    for p in payments:
        amount = Decimal(p.amount)
        norm = _normalize_iban(p.iban)

        if not _iban_ok(p.iban):
            decision = "BAD_IBAN"
        elif any(n == norm and a == amount and r == p.reference for n, a, r in seen):
            decision = "DUPLICATE"
        elif amount > payment_limit:
            decision = "OVER_PAYMENT_LIMIT"
        elif running + amount > daily_limit:
            decision = "OVER_DAILY_LIMIT"
        else:
            decision = "RELEASE"
            running += amount

        decisions.append(decision)
        seen.append((norm, amount, p.reference))

        if decision == "RELEASE":
            released_count += 1
            released_total += amount
        else:
            held_count += 1
            held_total += amount

    return BatchResult(
        decisions=decisions,
        released_count=released_count,
        released_total=released_total,
        held_count=held_count,
        held_total=held_total,
    )
