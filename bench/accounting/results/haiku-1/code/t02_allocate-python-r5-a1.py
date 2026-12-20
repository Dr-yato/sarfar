from decimal import Decimal


def _total_to_cents(total: Decimal) -> int:
    """Convert a finite Decimal amount with at most 2 decimal places to an exact integer number of cents."""
    if not total.is_finite():
        raise ValueError("total must be a finite amount")
    sign, digits, exponent = total.as_tuple()
    value = int("".join(str(d) for d in digits)) if digits else 0
    cent_exponent = exponent + 2
    if cent_exponent >= 0:
        cents = value * (10 ** cent_exponent)
    else:
        divisor = 10 ** (-cent_exponent)
        if value % divisor != 0:
            raise ValueError("total must have at most 2 decimal places")
        cents = value // divisor
    return -cents if sign else cents


def allocate_payment(total: Decimal, weights: list[int]) -> list[Decimal]:
    """`total` is an amount in EUR with 2 decimal places. Raise ValueError for an error."""
    if not weights:
        raise ValueError("no weights given")
    for w in weights:
        if w < 0:
            raise ValueError("weights must not be negative")
    weight_sum = sum(weights)
    if weight_sum == 0:
        raise ValueError("all weights are zero")

    cents = _total_to_cents(total)
    negative = cents < 0
    abs_cents = abs(cents)

    bases = []
    remainders = []
    for w in weights:
        num = abs_cents * w
        bases.append(num // weight_sum)
        remainders.append(num % weight_sum)

    leftover = abs_cents - sum(bases)
    # Candidates for extra cents: parts with positive weight, ordered by
    # largest remainder first, then by earlier position.
    order = sorted(
        (i for i, w in enumerate(weights) if w > 0),
        key=lambda i: (-remainders[i], i),
    )
    parts = list(bases)
    for i in order[:leftover]:
        parts[i] += 1

    result = []
    for p in parts:
        value = -p if negative else p
        result.append(Decimal(value).scaleb(-2))
    return result
