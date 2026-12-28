"""The program of bench/money.sfr in Python: n invoice lines in USD. Python's
standard library has a decimal type, which is what its programs use for money,
so this uses `decimal`; the Rust version keeps whole cents because Rust's has
none. `quantize` does the rounding SARFAR does: half away from zero for
`round_to` (ROUND_HALF_UP), half to even for `mul`. Only `allocate` and
`split` count whole cents."""
import sys
from decimal import ROUND_HALF_EVEN, ROUND_HALF_UP, Decimal

CENT = Decimal("0.01")


def allocate(total, ratios):
    """Parts in proportion to `ratios` by the largest-remainder method, the
    earlier part first on a tie."""
    cents = int(total / CENT)
    whole = sum(ratios)
    parts = [cents * ratio // whole for ratio in ratios]
    order = sorted(range(len(ratios)), key=lambda i: -(cents * ratios[i] % whole))
    for i in order[: cents - sum(parts)]:
        parts[i] += 1
    return [part * CENT for part in parts]


def split(total, n):
    """`n` equal parts, the first ones a cent larger when needed."""
    each, left = divmod(int(total / CENT), n)
    return [(each + (i < left)) * CENT for i in range(n)]


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 200000
    rate = Decimal("0.0825")
    discount_rate = Decimal("0.15")
    subtotal = Decimal("0.00")
    discounts = Decimal("0.00")
    tax = Decimal("0.00")
    seed = 11
    for _ in range(n):
        seed = (seed * 1103515245 + 12345) % 2147483648
        price = seed % 100000 * CENT
        line = price * (seed // 100000 % 7 + 1)
        discount = (line * discount_rate).quantize(CENT, ROUND_HALF_UP)
        net = line - discount
        subtotal += net
        discounts += discount
        tax += (net * rate).quantize(CENT, ROUND_HALF_EVEN)
    total = subtotal + tax
    shares = allocate(total, [5, 3, 2])
    guests = split(total, 7)
    amounts = [subtotal, discounts, tax, total, *shares, guests[0], guests[6]]
    print(" ".join(f"USD {amount}" for amount in amounts))


main()
