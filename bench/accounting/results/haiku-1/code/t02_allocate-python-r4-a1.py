from decimal import Decimal


def allocate_payment(total: Decimal, weights: list[int]) -> list[Decimal]:
    """`total` is an amount in EUR with 2 decimal places. Raise ValueError for an error."""
    if not weights:
        raise ValueError("no weights given")
    if any(w < 0 for w in weights):
        raise ValueError("negative weight")
    weight_sum = sum(weights)
    if weight_sum == 0:
        raise ValueError("all weights are zero")

    if not isinstance(total, Decimal) or not total.is_finite():
        raise ValueError("total must be a finite Decimal")
    scaled = total.scaleb(2)
    if scaled != scaled.to_integral_value():
        raise ValueError("total must have at most 2 decimal places")

    cents_total = int(scaled)
    negative = cents_total < 0
    abs_cents = -cents_total if negative else cents_total

    # Rule 1: whole cents of each exact share, rounded toward zero.
    base: list[int] = []
    remainders: list[int] = []
    for w in weights:
        product = abs_cents * w
        base.append(product // weight_sum)
        remainders.append(product % weight_sum)

    # Rule 2: distribute leftover cents by largest remainder, ties to earlier part.
    leftover = abs_cents - sum(base)
    order = sorted(
        (i for i, w in enumerate(weights) if w > 0),
        key=lambda i: (-remainders[i], i),
    )
    parts_cents = base[:]
    for i in order[:leftover]:
        parts_cents[i] += 1

    # Rules 3 and 4: zero weights get 0; apply sign of total.
    result: list[Decimal] = []
    for i, c in enumerate(parts_cents):
        if weights[i] == 0:
            c = 0
        signed = -c if negative else c
        result.append(Decimal(signed).scaleb(-2))
    return result
