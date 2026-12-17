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


def _normalize_iban(iban: str) -> str:
    """Remove all whitespace and uppercase the IBAN."""
    return "".join(iban.split()).upper()


def _iban_check_digits_ok(iban: str) -> bool:
    """Standard ISO 13616 mod-97 check. Length and bank-code rules are not checked here."""
    s = _normalize_iban(iban)
    if not s or not s.isascii() or not s.isalnum():
        return False
    rearranged = s[4:] + s[:4]
    remainder = 0
    for ch in rearranged:
        if "0" <= ch <= "9":
            remainder = (remainder * 10 + (ord(ch) - ord("0"))) % 97
        else:
            # Letters A-Z map to 10-35, which take two decimal digits.
            value = ord(ch) - ord("A") + 10
            remainder = (remainder * 100 + value) % 97
    return remainder == 1


def check_batch(payments: list[Payment], payment_limit: Decimal, daily_limit: Decimal,
                released_today: Decimal) -> BatchResult:
    """`payment_limit` is the limit for a single payment and `daily_limit` the limit for one day, both in EUR.
    `released_today` is what was already released today before this batch, in EUR (0 or more)."""
    decisions: list[str] = []
    seen: set[tuple[str, Decimal, str]] = set()
    running = Decimal(released_today)

    released_count = 0
    released_total = Decimal("0")
    held_count = 0
    held_total = Decimal("0")

    for p in payments:
        account = _normalize_iban(p.iban)
        key = (account, p.amount, p.reference)

        if not _iban_check_digits_ok(p.iban):
            decision = "BAD_IBAN"
        elif key in seen:
            decision = "DUPLICATE"
        elif p.amount > payment_limit:
            decision = "OVER_PAYMENT_LIMIT"
        elif running + p.amount > daily_limit:
            decision = "OVER_DAILY_LIMIT"
        else:
            decision = "RELEASE"
            running += p.amount

        # Every payment in the batch counts as an earlier payment for later duplicate checks,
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
