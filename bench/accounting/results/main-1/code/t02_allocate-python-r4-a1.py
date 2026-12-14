from decimal import Decimal, ROUND_HALF_UP


def allocate_payment(total: Decimal, weights: list[int]) -> list[Decimal]:
    """`total` is an amount in EUR with 2 decimal places. Raise ValueError for an error."""
    if not weights:
        raise ValueError("no weights")
    if any(w < 0 for w in weights):
        raise ValueError("negative weight")
    wsum = sum(weights)
    if wsum == 0:
        raise ValueError("all weights are zero")

    negative = total < 0
    cents = int((abs(total) * 100).quantize(Decimal("1"), rounding=ROUND_HALF_UP))

    shares = []
    remainders = []
    for w in weights:
        q, r = divmod(cents * w, wsum)
        shares.append(q)
        remainders.append(r)

    left = cents - sum(shares)
    order = sorted(
        (i for i, w in enumerate(weights) if w > 0),
        key=lambda i: (-remainders[i], i),
    )
    for i in order[:left]:
        shares[i] += 1

    sign = -1 if negative else 1
    return [Decimal(s * sign).scaleb(-2) if s else Decimal("0.00") for s in shares]
