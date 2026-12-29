"""The program of bench/invoices.sfr in Python: n orders become invoices, a
class with a list of lines, whose totals functions compute. Amounts and rates are
`decimal.Decimal`, which is what Python programs use for money; `quantize`
rounds as SARFAR's `mul` does."""
import sys
from dataclasses import dataclass
from decimal import ROUND_HALF_EVEN, ROUND_HALF_UP, Decimal

CENT = Decimal("0.01")
DISCOUNT = Decimal("0.05")


@dataclass(slots=True)
class Line:
    item: str
    price: Decimal
    quantity: int
    vat: Decimal


@dataclass(slots=True)
class Invoice:
    number: int
    customer: int
    lines: list
    paid: bool


@dataclass(slots=True)
class Totals:
    net: Decimal
    vat: Decimal
    gross: Decimal


def line_net(line):
    full = line.price * line.quantity
    if line.quantity >= 10:
        return full - (full * DISCOUNT).quantize(CENT, ROUND_HALF_UP)
    return full


def totals_of(invoice):
    net = Decimal("0.00")
    vat = Decimal("0.00")
    for line in invoice.lines:
        amount = line_net(line)
        net += amount
        vat += (amount * line.vat).quantize(CENT, ROUND_HALF_EVEN)
    return Totals(net, vat, net + vat)


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 12000
    rates = [Decimal("0.19"), Decimal("0.07"), Decimal("0")]
    invoices = []
    seed = 5
    for number in range(n):
        lines = []
        for _ in range(number % 5 + 2):
            seed = (seed * 1103515245 + 12345) % 2147483648
            price = seed % 50000 * CENT
            lines.append(Line(f"article {seed % 400}", price, seed // 50000 % 12 + 1, rates[seed // 7 % 3]))
        invoices.append(Invoice(number, seed % 300, lines, seed % 4 == 0))
    net = vat = still_open = largest = Decimal("0.00")
    reminders = 0
    limit = Decimal(2500)
    for invoice in invoices:
        totals = totals_of(invoice)
        net += totals.net
        vat += totals.vat
        if not invoice.paid:
            still_open += totals.gross
            if totals.gross > limit:
                reminders += 1
        if totals.gross > largest:
            largest = totals.gross
    print(len(invoices), f"EUR {net} EUR {vat} EUR {still_open} EUR {largest}", reminders)


main()
