"""Input rows of t11 (the first two are the public examples) and how the reference is called.
A line is [day, category, currency, amount, quantity, has_receipt]."""
from decimal import Decimal


def call(m, inp):
    lines = [m.ClaimLine(d, cat, Decimal(a), cur, q, bool(rc)) for d, cat, cur, a, q, rc in inp["lines"]]
    v = m.expense_payout(lines, Decimal(inp["rate"]))
    return [str(v.paid), str(v.not_paid), ",".join(v.approvals)]


def meal(day, a, cur="EUR", receipt=True):
    return [day, "meal", cur, a, 1, receipt]


def hotel(day, nights, a, cur="EUR", receipt=True):
    return [day, "hotel", cur, a, nights, receipt]


def other(day, a, cur="EUR", receipt=True):
    return [day, "other", cur, a, 1, receipt]


def km(day, n):
    return [day, "mileage", "EUR", "0.00", n, False]


def claim(*lines, rate="1"):
    return {"rate": rate, "lines": list(lines)}


ROWS = [
 ("public example 1", [], claim(meal(1, "28.50"), meal(1, "18.00"), other(1, "89.90"), other(1, "9.00", receipt=False), km(1, 46))),
 ("public example 2", [], claim(hotel(1, 3, "540.00", "USD"), other(1, "35.00", "USD", receipt=False), meal(2, "30.00", "USD"), other(3, "120.00"), rate="0.92")),
 ("meals of 55.50 on day 1 and 18.00 on day 2: 40.00 + 18.00; day 2's unused allowance does not cover day 1",
  ["R4"], claim(meal(1, "31.00"), meal(1, "24.50"), meal(2, "18.00"))),
 ("meal lines not sorted by day: day 1 has 39.00 (paid in full), day 2 has 47.00 (cut to 40.00)",
  ["R4"], claim(meal(2, "22.00"), meal(1, "30.00"), meal(2, "25.00"), meal(1, "9.00"))),
 ("two hotel bills: 2 nights for 356.00 are cut to 300.00, and the cheap night in the other hotel (98.00) does not make up for it",
  ["R5"], claim(hotel(1, 2, "356.00"), hotel(3, 1, "98.00"))),
 ("a line of exactly 10.00 without a receipt is paid",
  ["R2", "R6"], claim(other(1, "10.00", receipt=False), other(1, "64.20"))),
 ("a line of 10.01 without a receipt is not paid at all (not 10.00 of it)",
  ["R2", "R6"], claim(other(1, "10.01", receipt=False), other(1, "64.20"))),
 ("a 12.00 meal without a receipt is refused and takes nothing from the day's meal limit: the 35.00 meal is paid in full",
  ["R2", "R4"], claim(meal(1, "35.00"), meal(1, "12.00", receipt=False))),
 ("an 8.00 meal without a receipt is accepted, so it counts towards the day's 40.00 like any meal",
  ["R2", "R4"], claim(meal(1, "36.00"), meal(1, "8.00", receipt=False))),
 ("three receipts of USD 13.00 at 0.925: each is 12.025 and rounds to 12.03, so 36.09 (converting the sum gives 36.08; half-even gives 36.06)",
  ["R1"], claim(other(1, "13.00", "USD"), other(2, "13.00", "USD"), other(3, "13.00", "USD"), rate="0.925")),
 ("USD 10.80 without a receipt is EUR 9.99 and is paid: the 10.00 limit is checked in EUR",
  ["R1", "R2"], claim(other(1, "240.00", "USD"), other(2, "10.80", "USD", receipt=False), rate="0.925")),
 ("CHF 9.60 without a receipt is EUR 10.27 and is not paid: the 10.00 limit is checked in EUR",
  ["R1", "R2"], claim(other(1, "88.00", "CHF"), other(1, "9.60", "CHF", receipt=False), rate="1.07")),
 ("mileage has no receipt and is still paid: 412 km at 0.30",
  ["R3", "R6"], claim(km(1, 206), other(2, "18.00"), km(3, 206))),
 ("we pay exactly 500.00: not more than 500.00, so the manager alone approves (boundary of 'more than')",
  ["R7", "R4"], claim(hotel(1, 2, "298.00"), other(1, "162.00"), meal(1, "47.50"))),
 ("565.00 claimed but 490.00 paid: approvals follow the amount paid",
  ["R7", "R4", "R5"], claim(hotel(1, 3, "520.00"), meal(1, "45.00"))),
 ("a USD hotel bill is converted first and then cut: 305.25 becomes 300.00; the day's USD and EUR meals are added in EUR and cut to 40.00",
  ["R1", "R4", "R5"], claim(hotel(1, 2, "330.00", "USD"), meal(2, "24.00", "USD"), meal(2, "19.50"), rate="0.925")),
 ("nothing is payable: the amount paid is 0.00 and the claim still goes to the manager",
  ["R2", "R7", "R8"], claim(other(1, "45.00", receipt=False), meal(1, "14.90", receipt=False))),
 ("a week in the UK with every rule at once: over 2,500.00 paid, so all three approve",
  ["R1", "R2", "R4", "R5", "R6", "R7", "R8"], claim(other(1, "1840.00"), hotel(1, 5, "610.00", "GBP"), meal(1, "38.00", "GBP"), meal(2, "25.40", "GBP"),
                                                  meal(3, "31.00", "GBP"), meal(4, "12.00", "GBP"), meal(4, "30.00", "GBP"), other(5, "22.00", "GBP", receipt=False), rate="1.17")),
]
