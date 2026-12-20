"""Rows for t09_instalments: (why, [rule ids], input). The first two are the public examples."""
from decimal import Decimal


def call(m, inp):
    try:
        ps = m.payment_plan(Decimal(inp["total"]), inp["start"], inp["n"], Decimal(inp["down_pct"]))
    except ValueError:
        return "ERROR"
    return [f"{p.due_date} {p.amount}" for p in ps]


def plan(total, start, n, down_pct="0"):
    return {"total": total, "start": start, "n": n, "down_pct": down_pct}


ROWS = [
 ("public example 1", [], plan("1000.00", "2025-03-15", 3)),
 ("public example 2", [], plan("2400.00", "2025-01-10", 4, "10")),
 ("from 31 January in a leap year: 29 Feb, then back to the 31st (31 Mar, not 29 Mar), 30 Apr, 31 May",
  ["R5", "R6", "R7"], plan("1200.00", "2024-01-31", 4)),
 ("from 31 January in a normal year: 28 Feb, then 31 Mar",
  ["R5", "R6", "R7"], plan("500.00", "2025-01-31", 2)),
 ("across the year end from 30 November: 30 Dec, 30 Jan, 28 Feb, 30 Mar",
  ["R5", "R6", "R8"], plan("1000.00", "2025-11-30", 4)),
 ("from 29 February: the 29th each month, 28 Feb in 2025, then the 29th again",
  ["R5", "R6", "R7"], plan("1300.00", "2024-02-29", 13)),
 ("two left-over cents both go on the first instalment: 66.68, 66.66, 66.66 (spreading gives 66.67, 66.67, 66.66)",
  ["R3", "R4"], plan("200.00", "2025-06-05", 3)),
 ("down payment half cent rounds up: 15% of 1000.30 = 150.045 -> 150.05; the 850.25 left splits 121.49 + 6 x 121.46",
  ["R1", "R2", "R3", "R4", "R11"], plan("1000.30", "2025-04-01", 7, "15")),
 ("74.99 in 3: the instalments would be 24.99, below 25.00, so rejected (an average of 24.9967 rounded gives 25.00)",
  ["R9"], plan("74.99", "2025-05-05", 3)),
 ("75.02 in 3: 25.02, 25.00, 25.00 is allowed",
  ["R9", "R4"], plan("75.02", "2025-05-05", 3)),
 ("no instalments: rejected", ["R10"], plan("1000.00", "2025-05-05", 0)),
 ("61 instalments: rejected", ["R10"], plan("10000.00", "2025-05-05", 61)),
 ("60 instalments over five years, through the leap February of 2028; the 0.40 left over goes on the first (spreading gives forty of 166.67)",
  ["R3", "R4", "R5", "R6", "R7", "R8", "R10"], plan("10000.00", "2027-01-30", 60)),
 ("one instalment: everything left after a 12.5% down payment, one month later",
  ["R1", "R2", "R5", "R10"], plan("880.00", "2025-12-31", 1, "12.5")),
 ("the minimum applies to the monthly instalments after the down payment: 30% of 100.00 leaves 70.00, 3 x 23.33 is too small",
  ["R1", "R9"], plan("100.00", "2025-02-28", 3, "30")),
 ("start on the 30th of January: 28 Feb, then 30 Mar and 30 Apr (staying on the 28th is wrong)",
  ["R6", "R7"], plan("3000.00", "2026-01-30", 3, "0")),
 ("start on 31 August: 30 Sep, 31 Oct, 30 Nov, 31 Dec, 31 Jan, 28 Feb",
  ["R6", "R7", "R8"], plan("1234.56", "2026-08-31", 6, "5")),
]
