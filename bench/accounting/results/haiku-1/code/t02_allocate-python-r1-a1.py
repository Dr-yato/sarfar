from decimal import Decimal


def allocate_payment(total: Decimal, weights: list[int]) -> list[Decimal]:
    """`total` is an amount in EUR with 2 decimal places. Raise ValueError for an error."""
    if not weights:
        raise ValueError("no weights given")
    if any(w < 0 for w in weights):
        raise ValueError("weights must not be negative")
    weight_sum = sum(weights)
    if weight_sum == 0:
        raise ValueError("all weights are zero")

    negative = total < 0
    # Work with the absolute value in whole cents (exact for 2-place amounts).
    cents = int(abs(total) * 100)

    bases: list[int] = []
    remainders: list[int] = []
    for w in weights:
        num = cents * w
        bases.append(num // weight_sum)
        remainders.append(num % weight_sum)

    leftover = cents - sum(bases)

    # Hand out leftover cents to the largest remainders; ties go to the earlier part.
    # Zero-weight parts never receive a cent.
    order = sorted(
        (i for i, w in enumerate(weights) if w > 0),
        key=lambda i: (-remainders[i], i),
    )
    amounts = list(bases)
    for i in order[:leftover]:
        amounts[i] += 1

    result: list[Decimal] = []
    for c in amounts:
        value = Decimal(c).scaleb(-2)
        if negative and c != 0:
            value = -value
        result.append(value)
    return result
