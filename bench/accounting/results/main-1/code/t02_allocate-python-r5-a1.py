from decimal import Decimal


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
    cents = int(abs(total).scaleb(2).to_integral_value())

    base = []
    rems = []
    for w in weights:
        q, r = divmod(cents * w, wsum)
        base.append(q)
        rems.append(r)

    leftover = cents - sum(base)
    order = sorted(
        (i for i, w in enumerate(weights) if w > 0),
        key=lambda i: (-rems[i], i),
    )
    for i in order[:leftover]:
        base[i] += 1

    result = []
    for c in base:
        d = Decimal(c).scaleb(-2)
        d = d.quantize(Decimal("0.01"))
        if negative and c != 0:
            d = -d
        result.append(d)
    return result
