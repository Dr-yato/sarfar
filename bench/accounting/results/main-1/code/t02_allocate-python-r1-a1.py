from decimal import Decimal, ROUND_HALF_UP


def allocate_payment(total: Decimal, weights: list[int]) -> list[Decimal]:
    """`total` is an amount in EUR with 2 decimal places. Raise ValueError for an error."""
    if not weights:
        raise ValueError("no weights")
    if any(w < 0 for w in weights):
        raise ValueError("negative weight")
    s = sum(weights)
    if s == 0:
        raise ValueError("all weights are zero")

    negative = total < 0
    cents = int((abs(total) * 100).to_integral_value(rounding=ROUND_HALF_UP))

    bases = []
    rems = []
    for w in weights:
        q, r = divmod(cents * w, s)
        bases.append(q)
        rems.append(r)

    leftover = cents - sum(bases)
    order = sorted(
        (i for i, w in enumerate(weights) if w > 0),
        key=lambda i: (-rems[i], i),
    )
    for i in order[:leftover]:
        bases[i] += 1

    result = []
    for c in bases:
        v = -c if negative else c
        result.append(Decimal(v).scaleb(-2))
    return result
