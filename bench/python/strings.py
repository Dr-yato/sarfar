"""The program of bench/strings.sfr in Python: n `name:value` records joined
into one text, split apart again, and parsed."""
import sys


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 300000
    records = [f"item{i}:{i * 7919 % 10007}" for i in range(n)]
    text = ",".join(records)
    total = 0
    sevens = 0
    longest = ""
    for record in text.split(","):
        name, value = record.split(":")
        total += int(value)
        if "7" in name:
            sevens += 1
        if len(name) > len(longest):
            longest = name.upper()
    print(len(text), total, sevens, longest)


main()
