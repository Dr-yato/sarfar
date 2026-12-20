from decimal import Decimal


def allocate_payment(total: Decimal, weights: list[int]) -> list[Decimal]:
    """`total` is an amount in EUR with 2 decimal places. Raise ValueError for an error."""
    if not weights:
        raise ValueError("no weights given")
    if any(w < 0 for w in weights):
        raise ValueError("weights must not be negative")
    s = sum(weights)
    if s == 0:
        raise ValueError("all weights are zero")

    cents_exact = Decimal(total).scaleb(2)
    if cents_exact != cents_exact.to_integral_value():
        raise ValueError("total must have at most 2 decimal places")
    cents = int(cents_exact)

    negative = cents < 0
    amount = abs(cents)

    # Exact shares in cents, split into floor part and remainder (over common denominator s).
    bases = []
    rems = []
    for w in weights:
        num = amount * w
        bases.append(num // s)
        rems.append(num % s)

    leftover = amount - sum(bases)

    # Hand out leftover cents to largest remainders; ties go to earlier positions.
    order = sorted(range(len(weights)), key=lambda i: (-rems[i], i))
    parts = bases[:]
    for i in order:
        if leftover == 0:
            break
        if weights[i] == 0:
            continue
        parts[i] += 1
        leftover -= 1

    result: list[Decimal] = []
    for p in parts:
        value = -p if negative else p
        result.append(Decimal(value).scaleb(-2))
    return result
