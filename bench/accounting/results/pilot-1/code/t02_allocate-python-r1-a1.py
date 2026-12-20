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

    cents_dec = (Decimal(total) * 100).quantize(Decimal("1"), rounding=ROUND_HALF_UP)
    cents = int(cents_dec)
    negative = cents < 0
    cents = abs(cents)

    floors = [cents * w // s for w in weights]
    rems = [cents * w % s for w in weights]
    leftover = cents - sum(floors)

    order = sorted(
        (i for i, w in enumerate(weights) if w > 0),
        key=lambda i: (-rems[i], i),
    )
    for i in order[:leftover]:
        floors[i] += 1

    result = []
    for f in floors:
        n = -f if negative else f
        result.append(Decimal(n).scaleb(-2))
    return result
