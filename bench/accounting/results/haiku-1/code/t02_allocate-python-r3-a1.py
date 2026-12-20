from decimal import Decimal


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

    # Work in integer cents.
    total_cents = int(Decimal(total).scaleb(2))
    negative = total_cents < 0
    magnitude = -total_cents if negative else total_cents

    # Whole-cent parts (rounded toward zero) and fractional remainders.
    bases = []
    remainders = []
    for w in weights:
        product = magnitude * w
        bases.append(product // weight_sum)
        remainders.append(product % weight_sum)

    # Distribute leftover cents by largest remainder, earlier part first on ties.
    leftover = magnitude - sum(bases)
    candidates = sorted(
        (i for i, w in enumerate(weights) if w > 0),
        key=lambda i: (-remainders[i], i),
    )
    parts = list(bases)
    for i in candidates[:leftover]:
        parts[i] += 1

    result = []
    for c in parts:
        signed = -c if negative else c
        result.append(Decimal(signed).scaleb(-2))
    return result
