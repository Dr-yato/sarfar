"""The program of bench/ledger.sfr in Python: n entries are booked to the
accounts of a dict, and grouped by quarter in another whose values are objects.
Amounts are `decimal.Decimal`. SARFAR's maps are ordered by key, so the last loops
go over the sorted keys."""
import sys
from dataclasses import dataclass
from decimal import Decimal

CENT = Decimal("0.01")


@dataclass(slots=True)
class Entry:
    day: int
    debit: str
    credit: str
    amount: Decimal


@dataclass(slots=True)
class Balance:
    debit: Decimal
    credit: Decimal


def account(seed):
    return f"{1000 + seed % 90 * 10}"


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 60000
    zero = Decimal("0.00")
    entries = []
    seed = 3
    for i in range(n):
        seed = (seed * 1103515245 + 12345) % 2147483648
        entries.append(Entry(i % 365, account(seed), account(seed // 97), seed % 900000 * CENT))
    balances = {}
    counts = {}
    quarters = {}
    limit = Decimal(4500)
    for entry in entries:
        balances[entry.debit] = balances.get(entry.debit, zero) + entry.amount
        balances[entry.credit] = balances.get(entry.credit, zero) - entry.amount
        counts[entry.debit] = counts.get(entry.debit, 0) + 1
        quarter = entry.day // 92
        before = quarters.get(quarter, Balance(zero, zero))
        if entry.amount > limit:
            quarters[quarter] = Balance(before.debit + entry.amount, before.credit)
        else:
            quarters[quarter] = Balance(before.debit, before.credit + entry.amount)
    total = zero
    highest = zero
    busiest = 0
    for name in sorted(balances):
        balance = balances[name]
        total += balance
        if balance > highest:
            highest = balance
        busiest = max(busiest, counts.get(name, 0))
    large = zero
    small = zero
    for quarter in sorted(quarters):
        large += quarters[quarter].debit
        small += quarters[quarter].credit
    print(len(balances), f"USD {total} USD {highest}", busiest, f"USD {large} USD {small}")


main()
