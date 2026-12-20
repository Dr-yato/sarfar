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
    cents = int((abs(total) * 100).quantize(Decimal("1"), rounding=ROUND_HALF_UP))

    parts = []
    rems = []
    for w in weights:
        q, r = divmod(cents * w, s)
        parts.append(q)
        rems.append(r)

    leftover = cents - sum(parts)
    order = sorted(range(len(weights)), key=lambda i: (-rems[i], i))
    for i in order[:leftover]:
        parts[i] += 1

    result = []
    for c in parts:
        if negative and c != 0:
            c = -c
        result.append(Decimal(c).scaleb(-2))
    return result
