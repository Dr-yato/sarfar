"""Input rows of t27 (the first two are the public examples) and how the reference is called."""
from decimal import Decimal


def call(m, inp):
    items = [m.OpenItem(n, k, Decimal(a), c, Decimal(b), d) for n, k, c, a, b, d in inp["items"]]
    try:
        v = m.revalue(inp["closing_date"], items, {k: Decimal(x) for k, x in inp["rates"].items()})
    except ValueError:
        return "ERROR"
    return ([f"{l.number} {l.value_eur} {l.difference}" for l in v.items]
            + [f"{c.currency} {c.gains} {c.losses}" for c in v.currencies] + [f"{v.total_gains} {v.total_losses}"])


def run(closing_date, rates, *items):
    return {"closing_date": closing_date, "rates": rates, "items": [list(i) for i in items]}


def rec(n, cur, amount, booked, due):
    return (n, "receivable", cur, amount, booked, due)


def pay(n, cur, amount, booked, due):
    return (n, "payable", cur, amount, booked, due)


ROWS = [
 ("public example 1", [], run("2025-12-31", {"USD": "1.1000"},
     rec(1, "USD", "11000.00", "10476.19", "2026-01-31"), rec(2, "USD", "2200.00", "1913.04", "2026-03-15"))),
 ("public example 2", [], run("2025-12-31", {"USD": "1.1000", "GBP": "0.8700"},
     pay(7, "USD", "5500.00", "4782.61", "2026-02-15"), rec(8, "GBP", "8700.00", "10235.29", "2027-06-30"),
     pay(9, "GBP", "4350.00", "5178.57", "2026-01-20"))),
 ("a long-term receivable is worth more than booked: the gain of 434.78 is not booked and the item stays at 9,565.22",
  ["R4", "R7"], run("2025-12-31", {"USD": "1.1000"}, rec(1, "USD", "11000.00", "9565.22", "2027-06-30"))),
 ("long-term payables: one costs less EUR than booked (a gain, not booked), one costs more (a loss, booked); a long-term receivable with a loss is booked too",
  ["R3", "R4"], run("2025-12-31", {"USD": "1.1000", "CHF": "0.9400"},
     pay(21, "USD", "11000.00", "10476.19", "2028-01-15"), pay(22, "USD", "33000.00", "28695.65", "2027-09-30"),
     rec(23, "CHF", "4700.00", "5108.70", "2027-03-31"))),
 ("due exactly one year after the closing date (2026-12-31): not later than one year, so the gain is booked",
  ["R5"], run("2025-12-31", {"USD": "1.1000"}, rec(5, "USD", "11000.00", "9565.22", "2026-12-31"))),
 ("due one year and one day after the closing date (2027-01-01): long-term, so the gain is not booked",
  ["R4", "R5"], run("2025-12-31", {"USD": "1.1000"}, rec(5, "USD", "11000.00", "9565.22", "2027-01-01"))),
 ("an overdue item (due before the closing date) is not long-term: the gain on the payable is booked",
  ["R3", "R5"], run("2025-12-31", {"GBP": "0.8700"}, pay(31, "GBP", "4350.00", "5178.57", "2025-11-30"))),
 ("closing in the middle of the year (2025-06-30): due 2026-06-30 is within one year (gain booked), due 2026-07-01 is not, although it is in the next calendar year",
  ["R4", "R5"], run("2025-06-30", {"USD": "1.1000"},
     rec(41, "USD", "11000.00", "9565.22", "2026-06-30"), rec(42, "USD", "11000.00", "9565.22", "2026-07-01"))),
 ("one year across a leap day: closing 2023-12-31, due 2024-12-31 is 366 days later and still within one year",
  ["R5"], run("2023-12-31", {"USD": "1.1000"}, pay(51, "USD", "5500.00", "5238.10", "2024-12-31"))),
 ("the EUR value is exactly 2,500.025 and rounds up to 2,500.03 (half-even gives 2,500.02); boundary on commercial rounding",
  ["R2"], run("2025-12-31", {"AUD": "1.6000"}, rec(61, "AUD", "4000.04", "2450.00", "2026-02-28"))),
 ("gains and losses of one currency are not netted (USD and CHF have both); three currencies given out of alphabetical order; the GBP and JPY rates have no open items and get no line",
  ["R1", "R3", "R6", "R7"], run("2025-12-31", {"USD": "1.0850", "CHF": "0.9400", "GBP": "0.8700", "SEK": "11.2500", "JPY": "162.40"},
     rec(71, "USD", "12500.00", "11363.64", "2026-01-15"), pay(72, "SEK", "90000.00", "7826.09", "2026-02-10"),
     rec(73, "USD", "8400.00", "7850.47", "2026-03-01"), pay(74, "CHF", "15000.00", "15463.92", "2026-01-31"),
     pay(75, "USD", "3100.00", "2767.86", "2026-04-30"), rec(76, "CHF", "2600.00", "2736.84", "2026-02-15"))),
 ("no closing rate for the currency of the last item: the whole run is stopped",
  ["R8"], run("2025-12-31", {"USD": "1.0850", "GBP": "0.8700"},
     rec(81, "USD", "1000.00", "900.00", "2026-01-31"), pay(82, "GBP", "2000.00", "2350.00", "2026-01-31"),
     rec(83, "CHF", "500.00", "530.00", "2026-01-31"))),
 ("a JPY item (no decimals) and a KWD item (three decimals): the EUR values are still rounded to the cent",
  ["R1", "R2", "R3"], run("2025-12-31", {"JPY": "162.40", "KWD": "0.3362"},
     rec(91, "JPY", "2480000", "15214.72", "2026-03-31"), pay(92, "KWD", "12500.500", "37313.43", "2026-02-28"))),
 ("two USD receivables with a gain, one due in three months and one in three years: only the first gain is booked; the loss on a long-term GBP payable is booked",
  ["R3", "R4", "R6"], run("2025-12-31", {"USD": "1.1000", "GBP": "0.8700"},
     rec(101, "USD", "11000.00", "9565.22", "2026-03-31"), rec(102, "USD", "22000.00", "19130.43", "2028-12-31"),
     pay(103, "GBP", "8700.00", "9666.67", "2029-06-30"))),
 ("an unbooked long-term gain does not reduce the losses of its currency: USD shows the loss of 476.19 only",
  ["R4", "R6"], run("2025-12-31", {"USD": "1.1000"},
     rec(111, "USD", "22000.00", "19130.43", "2028-06-30"), rec(112, "USD", "11000.00", "10476.19", "2026-01-31"))),
 ("no open items: no item lines, no currency lines, and totals of 0.00",
  ["R7"], run("2025-12-31", {"USD": "1.1000"})),
 ("a receivable and a payable in each direction, all short-term, plus one item whose value has not changed (0.00, neither gain nor loss)",
  ["R3", "R6"], run("2025-09-30", {"USD": "1.1000", "GBP": "0.8700"},
     rec(121, "USD", "5500.00", "4782.61", "2025-10-31"), rec(122, "GBP", "8700.00", "10235.29", "2025-11-15"),
     pay(123, "GBP", "4350.00", "5178.57", "2025-10-20"), pay(124, "USD", "5500.00", "4782.61", "2025-12-01"),
     rec(125, "USD", "1100.00", "1000.00", "2025-10-05"))),
]
