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


def _normalize(iban: str) -> str:
    return "".join(iban.split()).upper()


def _valid_iban(s: str) -> bool:
    if len(s) < 5 or len(s) > 34:
        return False
    if not (s[:2].isascii() and s[:2].isalpha() and s[2:4].isascii() and s[2:4].isdigit()):
        return False
    if not (s.isascii() and s.isalnum()):
        return False
    rearranged = s[4:] + s[:4]
    digits = "".join(str(int(c, 36)) for c in rearranged)
    return int(digits) % 97 == 1


def check_batch(payments: list[Payment], payment_limit: Decimal, daily_limit: Decimal,
                released_today: Decimal) -> BatchResult:
    """`payment_limit` is the limit for a single payment and `daily_limit` the limit for one day, both in EUR.
    `released_today` is what was already released today before this batch, in EUR (0 or more)."""
    decisions: list[str] = []
    seen = set()
    day_total = Decimal(released_today)
    released_count = 0
    held_count = 0
    released_total = Decimal(0)
    held_total = Decimal(0)

    for p in payments:
        iban = _normalize(p.iban)
        if not _valid_iban(iban):
            decision = "BAD_IBAN"
        else:
            key = (iban, p.amount, p.reference)
            if key in seen:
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

    return BatchResult(
        decisions=decisions,
        released_count=released_count,
        released_total=released_total,
        held_count=held_count,
        held_total=held_total,
    )
