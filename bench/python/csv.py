"""The program of bench/csv.sfr in Python: a text of n rows is taken apart, row
by row and field by field, checked, and written as another text. The `csv` module
would do more of it in C; this does what the SARFAR program does."""
import sys
from dataclasses import dataclass
from decimal import Decimal


@dataclass(slots=True)
class Payment:
    id: int
    name: str
    amount: Decimal
    status: str


def row(text):
    fields = text.split(";")
    if len(fields) != 4:
        raise ValueError("4 fields expected")
    return Payment(int(fields[0].strip()), fields[1].strip(), Decimal(fields[2]), fields[3].lower())


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 30000
    states = ["Paid", "OPEN", "failed"]
    rows = ["id;name;amount;status"]
    seed = 9
    for i in range(n):
        seed = (seed * 1103515245 + 12345) % 2147483648
        if seed % 50 == 0:
            rows.append(f"{i};broken")
        else:
            rows.append(f"{i}; Customer {seed % 1000} ;{seed % 9000}.{seed // 9000 % 90 + 10};{states[seed // 11 % 3]}")
    text = "\n".join(rows)
    out = "id,name,amount,balance\n"
    total = Decimal("0.00")
    bad = 0
    skipped = 0
    for i, line in enumerate(text.split("\n")):
        if i == 0:
            continue
        try:
            payment = row(line)
        except ValueError:
            bad += 1
            continue
        if payment.status == "failed":
            skipped += 1
        else:
            total += payment.amount
            out += f"{payment.id},{payment.name},{payment.amount},{total}\n"
    print(len(text), len(out), total, bad, skipped)


main()
