"""Rows for t22_deferred_revenue: (why, [rule ids], input). The first two are the public examples."""
from decimal import Decimal


def call(m, inp):
    s = m.revenue_schedule(Decimal(inp["invoice"]), inp["start"], inp["end"], inp["last"])
    return [f"{x.month} {x.revenue}" for x in s.months] + [f"refund {s.refund}"]


def sub(invoice, start, end, last=""):
    return {"invoice": invoice, "start": start, "end": end, "last": last}


ROWS = [
 ("public example 1", [], sub("1200.00", "2025-01-01", "2025-03-31")),
 ("public example 2", [], sub("600.00", "2025-04-01", "2025-09-30", "2025-05-20")),
 ("both the start and the end day count: 15 Jan to 14 Feb is 31 days, 17 in January",
  ["R1", "R2"], sub("310.00", "2025-01-15", "2025-02-14")),
 ("leap year: 366 days, February has 29",
  ["R1", "R2", "R4", "R9"], sub("1200.00", "2024-01-01", "2024-12-31")),
 ("one year from mid-November crosses the year end: 13 calendar months, part months at both ends",
  ["R2", "R3", "R4", "R9"], sub("9999.00", "2025-11-16", "2026-11-15")),
 ("share from the unrounded amount: 1,000.00 x 31/365 = 84.93 (a daily rate rounded to 2.74 gives 84.94)",
  ["R2", "R3"], sub("1000.00", "2025-01-01", "2025-12-31")),
 ("month share exactly half a cent: 100.01 x 15/30 = 50.005 -> 50.01 (half-even gives 50.00)",
  ["R3", "R4"], sub("100.01", "2025-04-16", "2025-05-15")),
 ("last month takes what is left: 344.44, 311.11, 344.45 (rounding running totals gives 311.12 and 344.44)",
  ["R3", "R4"], sub("1000.00", "2025-01-01", "2025-03-31")),
 ("service period inside one month: all of it in that month",
  ["R1", "R4"], sub("499.99", "2025-02-01", "2025-02-28")),
 ("cancelled with the last service day on a month end: nothing after June, June takes the rest",
  ["R5", "R6", "R7", "R8"], sub("1800.00", "2025-01-01", "2025-12-31", "2025-06-30")),
 ("cancelled in the first month: one month with the invoice less the refund",
  ["R5", "R6", "R7"], sub("365.00", "2025-03-10", "2026-03-09", "2025-03-25")),
 ("cancelled mid-September: September takes what is left, 93.16 (its own 17-day share is 93.15)",
  ["R5", "R6", "R7"], sub("2000.00", "2025-05-01", "2026-04-30", "2025-09-17")),
 ("last service day is the end date: no refund, normal schedule",
  ["R5", "R4"], sub("900.00", "2025-07-01", "2025-09-30", "2025-09-30")),
 ("cancellation over a leap February",
  ["R5", "R6", "R7", "R9"], sub("2400.00", "2024-01-15", "2025-01-14", "2024-03-10")),
 ("period starting on the 31st: January has one day",
  ["R1", "R2", "R4"], sub("750.00", "2025-01-31", "2025-04-30")),
 ("two years over a leap day: 731 days, 24 months",
  ["R1", "R2", "R4", "R9"], sub("4800.00", "2024-03-01", "2026-02-28")),
]
