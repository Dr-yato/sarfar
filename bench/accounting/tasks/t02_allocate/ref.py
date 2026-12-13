from decimal import Decimal


def allocate_payment(total: Decimal, weights: list[int]) -> list[Decimal]:
    if not weights or any(w < 0 for w in weights) or sum(weights) == 0:
        raise ValueError("bad weights")
    cents = int(abs(total) * 100)
    s = sum(weights)
    parts = [cents * w // s for w in weights]
    rems = [cents * w % s for w in weights]
    left = cents - sum(parts)
    order = sorted(range(len(weights)), key=lambda i: (-rems[i], i))
    for i in order[:left]:
        parts[i] += 1
    sign = -1 if total < 0 else 1
    return [Decimal(sign * p) / 100 for p in parts]
