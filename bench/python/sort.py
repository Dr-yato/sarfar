"""The program of bench/sort.sfr in Python: n pseudo-random numbers, one copy
sorted by value and one stably by the last three digits, then a checksum over
both."""
import sys

MODULUS = 1000000007


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 20000
    xs = []
    seed = 42
    for _ in range(n):
        seed = (seed * 1103515245 + 12345) % 2147483648
        xs.append(seed % 1000000)
    by_digits = xs.copy()
    xs.sort()
    by_digits.sort(key=lambda x: x % 1000)
    check = 0
    for x in xs:
        check = (check * 31 + x) % MODULUS
    for i, x in enumerate(by_digits):
        check = (check * 31 + x + i) % MODULUS
    print(xs[0], xs[-1], check)


main()
