"""The program of bench/rules.sfr in Python: n orders are held against a list of
rules, each an object of one of five classes, told apart with `match`. Amounts and
rates are `decimal.Decimal`."""
import sys
from dataclasses import dataclass
from decimal import ROUND_HALF_UP, Decimal

CENT = Decimal("0.01")


@dataclass(slots=True)
class MaxAmount:
    limit: Decimal


@dataclass(slots=True)
class Country:
    code: str


@dataclass(slots=True)
class MinAge:
    days: int


@dataclass(slots=True)
class Discount:
    start: Decimal
    rate: Decimal


@dataclass(slots=True)
class Blocked:
    customer: int


@dataclass(slots=True)
class Pass:
    pass


@dataclass(slots=True)
class Review:
    reason: int


@dataclass(slots=True)
class Reduce:
    by: Decimal


@dataclass(slots=True)
class Reject:
    pass


@dataclass(slots=True)
class Order:
    customer: int
    country: str
    age: int
    amount: Decimal


def decide(rule, order):
    match rule:
        case MaxAmount(limit) if order.amount > limit:
            return Review(1)
        case Country(code) if order.country == code:
            return Review(2)
        case MinAge(days) if order.age < days:
            return Review(3)
        case Discount(start, rate) if order.amount >= start:
            return Reduce((order.amount * rate).quantize(CENT, ROUND_HALF_UP))
        case Blocked(customer) if customer == order.customer:
            return Reject()
        case _:
            return Pass()


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 30000
    rules = [
        Blocked(13),
        Country("XX"),
        MinAge(14),
        MaxAmount(Decimal(900)),
        Discount(Decimal(200), Decimal("0.03")),
        Blocked(77),
    ]
    countries = ["DE", "FR", "XX", "IT", "ES"]
    reviews = [0, 0, 0, 0]
    rejected = 0
    passed = 0
    total = Decimal("0.00")
    seed = 17
    for _ in range(n):
        seed = (seed * 1103515245 + 12345) % 2147483648
        order = Order(seed % 500, countries[seed // 500 % 5], seed // 2500 % 365, seed // 1000 % 100000 * CENT)
        due = order.amount
        good = True
        for rule in rules:
            match decide(rule, order):
                case Pass():
                    passed += 1
                case Review(reason):
                    reviews[reason] += 1
                case Reduce(by):
                    due -= by
                case Reject():
                    rejected += 1
                    good = False
                    break
        if good:
            total += due
    print(passed, reviews[1], reviews[2], reviews[3], rejected, f"EUR {total}")


main()
