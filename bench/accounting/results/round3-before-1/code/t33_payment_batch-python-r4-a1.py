import re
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


_IBAN_RE = re.compile(r"^[A-Z]{2}[0-9]{2}[A-Z0-9]{1,30}$")


def _normalize_iban(iban: str) -> str:
    return re.sub(r"\s+", "", iban).upper()


def _iban_valid(norm: str) -> bool:
    if not _IBAN_RE.match(norm):
        return False
    rearranged = norm[4:] + norm[:4]
    digits = "".join(str(int(ch, 36)) for ch in rearranged)
    return int(digits) % 97 == 1


def check_batch(payments: list[Payment], payment_limit: Decimal, daily_limit: Decimal,
                released_today: Decimal) -> BatchResult:
    """`payment_limit` is the limit for a single payment and `daily_limit` the limit for one day, both in EUR.
    `released_today` is what was already released today before this batch, in EUR (0 or more)."""
    decisions: list[str] = []
    seen: set = set()
    day_total = Decimal(released_today)
    released_count = 0
    held_count = 0
    released_total = Decimal(0)
    held_total = Decimal(0)

    for p in payments:
        norm = _normalize_iban(p.iban)
        if not _iban_valid(norm):
            decision = "BAD_IBAN"
        else:
            key = (norm, p.amount, p.reference)
            if key in seen:
                decision = "DUPLICATE"
            else:
                seen.add(key)
                if p.amount > payment_limit:
                    decision = "OVER_PAYMENT_LIMIT"
                elif day_total + p.amount > daily_limit:
                    decision = "OVER_DAILY_LIMIT"
                else:
                    decision = "RELEASE"
        decisions.append(decision)
        if decision == "RELEASE":
            day_total += p.amount
            released_count += 1
            released_total += p.amount
        else:
            held_count += 1
            held_total += p.amount

    return BatchResult(decisions, released_count, released_total, held_count, held_total)
