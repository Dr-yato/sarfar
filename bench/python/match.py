"""The program of bench/match.sfr in Python: n pseudo-random account events,
each applied with a `match` with guards, nested and or-patterns. The events
are dataclasses, and `match` needs Python 3.10. Python has no range pattern,
so `0..=3` is written as an or-pattern."""
import sys
from dataclasses import dataclass
from enum import Enum


class Channel(Enum):
    CASH = 0
    CARD = 1
    WIRE = 2


@dataclass
class Deposit:
    amount: int
    channel: Channel


@dataclass
class Withdraw:
    amount: int


@dataclass
class Fee:
    amount: int


@dataclass
class Interest:
    rate: int


@dataclass
class Freeze:
    pass


@dataclass
class Thaw:
    pass


def channel_of(seed):
    match seed % 3:
        case 0:
            return Channel.CASH
        case 1:
            return Channel.CARD
        case _:
            return Channel.WIRE


def event_of(seed):
    amount = seed // 7 % 1000
    match seed % 13:
        case 0 | 1 | 2 | 3:
            return Deposit(amount, channel_of(seed // 11))
        case 4 | 5 | 6 | 7:
            return Withdraw(amount)
        case 8 | 9:
            return Fee(amount % 50)
        case 10:
            return Interest(amount % 40)
        case 11:
            return Freeze()
        case _:
            return Thaw()


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 150000
    balance = 0
    frozen = False
    rejected = 0
    wire_fees = 0
    seed = 1
    for _ in range(n):
        seed = (seed * 1103515245 + 12345) % 2147483648
        match event_of(seed):
            case Deposit(amount, Channel.WIRE) if not frozen:
                balance += amount - 5
                wire_fees += 5
            case Deposit(amount, Channel.CASH | Channel.CARD) if not frozen:
                balance += amount
            case Withdraw(amount) if not frozen and amount <= balance:
                balance -= amount
            case Deposit() | Withdraw():
                rejected += 1
            case Fee(0):
                pass
            case Fee(amount):
                balance -= min(amount, balance)
            case Interest(rate):
                balance += min(balance, 1000000) * rate // 10000
            case Freeze():
                frozen = True
            case Thaw():
                frozen = False
    print(balance, rejected, wire_fees, str(frozen).lower())


main()
