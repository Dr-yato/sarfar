"""The program of bench/loops.sfr in Python: total Collatz steps from 1 to n."""
import sys


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 10000
    total = 0
    longest = 0
    for start in range(1, n + 1):
        x = start
        steps = 0
        while x != 1:
            if x % 2 == 0:
                x = x // 2
            else:
                x = 3 * x + 1
            steps = steps + 1
        total = total + steps
        longest = max(longest, steps)
    print(total, longest)


main()
