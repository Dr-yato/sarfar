"""The program of bench/closures.sfr in Python: ten rounds of `map`, `filter`,
`reduce`, and a count over n numbers, with lambdas that capture the round. The
program is about calling closures, so it keeps `map` and `filter` where a
comprehension would need no call; the results are lists, as SARFAR's are
arrays."""
import sys
from functools import reduce

MODULUS = 1000000007


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 20000
    xs = list(range(n))
    total = 0
    for turn in range(10):
        scaled = list(map(lambda x: x * 3 + turn, xs))
        odd = list(filter(lambda x: x % 2 == 1, scaled))
        folded = reduce(lambda acc, x: (acc + x * turn) % MODULUS, odd, 0)
        big = sum(map(lambda x: x > n, scaled))
        total = (total + folded + big) % MODULUS
    print(total)


main()
