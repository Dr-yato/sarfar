from decimal import Decimal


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
    cents = int(abs(total) * 100)

    quotients = []
    remainders = []
    for w in weights:
        q, r = divmod(cents * w, s)
        quotients.append(q)
        remainders.append(r)

    leftover = cents - sum(quotients)
    candidates = sorted(
        (i for i, w in enumerate(weights) if w > 0),
        key=lambda i: (-remainders[i], i),
    )
    for i in candidates[:leftover]:
        quotients[i] += 1

    result = []
    for q in quotients:
        d = Decimal(q).scaleb(-2)
        if negative and q != 0:
            d = -d
        result.append(d)
    return result
