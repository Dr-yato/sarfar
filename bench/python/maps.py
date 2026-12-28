"""The program of bench/maps.sfr in Python: counts pseudo-random keys in dicts
and a set, looks keys up, and walks them in key order. SARFAR's maps and sets
keep their keys in order; Python's do not, so each is sorted once, when it is
walked."""
import sys
from collections import defaultdict

MODULUS = 1000000007


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 100000
    counts = defaultdict(int)
    names = defaultdict(int)
    seen = set()
    seed = 7
    hits = 0
    for i in range(n):
        seed = (seed * 1103515245 + 12345) % 2147483648
        counts[seed % 5003] += 1
        names[f"k{seed % 997}"] += i % 10
        value = seed % 20011
        if value in seen:
            hits += 1
        else:
            seen.add(value)
        if i % 5003 in counts:
            hits += 1
    check = 0
    for key, count in sorted(counts.items()):
        check = (check * 31 + key * count) % MODULUS
    for name, total in sorted(names.items()):
        check = (check * 31 + len(name) + total) % MODULUS
    for value in sorted(seen):
        check = (check + value) % MODULUS
    print(len(counts), len(names), len(seen), hits, check)


main()
