"""Rows for t14_late_interest. An invoice is [number, amount, due_date, [[date, amount], ...]]."""
from decimal import Decimal


def call(m, inp):
    invs = [m.Invoice(n, Decimal(a), due, [m.Payment(d, Decimal(x)) for d, x in pays]) for n, a, due, pays in inp["invoices"]]
    c = m.late_charges(invs, Decimal(inp["rate"]))
    return [f"{l.number} {l.days_late} {l.interest} {l.fee}" for l in c.lines] + [str(c.total)]


def run(rate, *invoices):
    return {"rate": rate, "invoices": list(invoices)}


def paid(n, a, due, d):
    """An invoice paid in full in one go."""
    return [n, a, due, [[d, a]]]


ROWS = [
 ("public example 1", [], run("11.27", paid(501, "1000.00", "2025-03-31", "2025-04-30"))),
 ("public example 2", [], run("12.62", paid(610, "750.00", "2024-01-15", "2024-02-14"), paid(611, "120.00", "2024-01-20", "2024-01-27"))),
 ("paid on the due date: not late, no interest, no fee", ["R1", "R6", "R7"],
  run("11.27", paid(701, "5000.00", "2025-05-15", "2025-05-15"))),
 ("one day late: 1 day; the interest rounds to 0.00 but the fee is still due", ["R1", "R6", "R7"],
  run("11.27", paid(702, "15.90", "2025-05-15", "2025-05-16"))),
 ("leap day counts: 2024-02-27 to 2024-03-01 is 3 days", ["R1", "R2", "R8"],
  run("12.62", paid(703, "8000.00", "2024-02-27", "2024-03-01"))),
 ("leap year: 335 days over 365, not over 366", ["R2", "R8"],
  run("12.62", paid(704, "10000.00", "2024-01-31", "2024-12-31"))),
 ("across a year end: 2024-12-20 to 2025-01-10 is 21 days", ["R1", "R8"],
  run("12.12", paid(705, "3200.00", "2024-12-20", "2025-01-10"))),
 ("a late part payment lowers the balance from the next day: 10 days on 1,000 and 20 on 600 (reducing on the same day gives 6.67)", ["R3", "R1"],
  run("11.27", [706, "1000.00", "2025-01-31", [["2025-02-10", "400.00"], ["2025-03-02", "600.00"]]])),
 ("a part payment before the due date: interest only on the rest", ["R4", "R1"],
  run("11.27", [707, "1000.00", "2025-04-30", [["2025-04-25", "700.00"], ["2025-05-20", "300.00"]]])),
 ("a part payment on the due date counts from the start", ["R4", "R1"],
  run("11.27", [708, "1000.00", "2025-06-30", [["2025-06-30", "500.00"], ["2025-07-30", "500.00"]]])),
 ("interest is rounded once per invoice: 9.02 (rounding each stretch gives 2.96 + 6.05 = 9.01)", ["R5", "R3"],
  run("11.27", [709, "2400.00", "2025-07-31", [["2025-08-04", "1000.00"], ["2025-08-18", "1400.00"]]])),
 ("interest of exactly half a cent: 750.00 x 73 days x 11.27% = 16.905 rounds to 16.91 (banker's gives 16.90)", ["R5", "R9"],
  run("11.27", paid(710, "750.00", "2025-02-28", "2025-05-12"))),
 ("three late instalments: the fee is charged once; days late run to the last instalment", ["R3", "R6", "R10"],
  run("10.27", [711, "3000.00", "2025-09-30", [["2025-10-10", "1000.00"], ["2025-10-20", "1000.00"], ["2025-11-05", "1000.00"]]])),
 ("paid in full early: 0 days, nothing to charge", ["R4", "R7"],
  run("10.27", [712, "640.00", "2025-10-15", [["2025-10-01", "640.00"]]])),
 ("two instalments on the same late day", ["R3", "R1"],
  run("10.27", [713, "900.00", "2025-08-31", [["2025-09-15", "300.00"], ["2025-09-15", "600.00"]]])),
 ("over a year end into a leap year: 2023-12-15 to 2024-03-15 is 91 days", ["R1", "R2", "R8"],
  run("12.12", paid(714, "4321.09", "2023-12-15", "2024-03-15"))),
 ("a run with on-time, late and part-paid invoices: totals add up", ["R1", "R3", "R4", "R6", "R7", "R10"],
  run("11.27", paid(720, "1500.00", "2025-03-31", "2025-03-28"), [721, "2750.50", "2025-04-15", [["2025-04-10", "750.50"], ["2025-05-05", "1000.00"], ["2025-06-01", "1000.00"]]],
      paid(722, "89.99", "2025-04-30", "2025-05-02"))),
]
