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
    return "".join(raw.split()).upper()


def _iban_passes_mod97(raw: str) -> bool:
    s = _normalise_iban(raw)
    if len(s) < 5 or not s.isascii() or not s.isalnum():
        return False
    rearranged = s[4:] + s[:4]
    remainder = 0
    for ch in rearranged:
        if "0" <= ch <= "9":
            remainder = (remainder * 10 + (ord(ch) - 48)) % 97
        elif "A" <= ch <= "Z":
            remainder = (remainder * 100 + (ord(ch) - 55)) % 97
        else:
            return False
    return remainder == 1


def check_batch(payments: list[Payment], payment_limit: Decimal, daily_limit: Decimal,
                released_today: Decimal) -> BatchResult:
    """`payment_limit` is the limit for a single payment and `daily_limit` the limit for one day, both in EUR.
    `released_today` is what was already released today before this batch, in EUR (0 or more)."""
    decisions: list[str] = []
    seen: list[tuple[str, Decimal, str]] = []  # (normalised iban, amount, reference) of earlier payments
    running_total = Decimal(released_today)

    released_count = 0
    released_total = Decimal(0)
    held_count = 0
    held_total = Decimal(0)

    for p in payments:
        key = (_normalise_iban(p.iban), p.amount, p.reference)
        decision: str

        if not _iban_passes_mod97(p.iban):
            decision = "BAD_IBAN"
        elif any(k[0] == key[0] and k[1] == key[1] and k[2] == key[2] for k in seen):
            decision = "DUPLICATE"
        elif p.amount > payment_limit:
            decision = "OVER_PAYMENT_LIMIT"
        elif running_total + p.amount > daily_limit:
            decision = "OVER_DAILY_LIMIT"
        else:
            decision = "RELEASE"

        if decision == "RELEASE":
            running_total += p.amount
            released_count += 1
            released_total += p.amount
        else:
            held_count += 1
            held_total += p.amount

        if _iban_passes_mod97(p.iban):
            seen.append(key)

        decisions.append(decision)

    return BatchResult(
        decisions=decisions,
        released_count=released_count,
        released_total=released_total,
        held_count=held_count,
        held_total=held_total,
    )
