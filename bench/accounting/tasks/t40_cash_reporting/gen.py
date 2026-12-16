"""Input rows of t40 (the first two are the public examples) and how the reference is called."""
from decimal import Decimal


def call(m, inp):
    reps = m.cash_reports([m.CashDeposit(i, c, d, Decimal(a)) for i, c, d, a in inp["deposits"]],
                          Decimal(inp["threshold"]), inp["window"])
    return [f"{x.kind} {x.customer} {x.date} {x.total} {','.join(x.deposit_ids)}" for x in reps]


def run(threshold, window, *deps):
    return {"threshold": threshold, "window": window, "deposits": [list(d) for d in deps]}


T = "10000.00"

ROWS = [
 ("public example 1", [], run(T, 7, ("D1", "anna", "2025-03-03", "4000.00"), ("D2", "anna", "2025-03-05", "3500.00"),
                              ("D3", "ben", "2025-03-05", "12000.00"), ("D4", "anna", "2025-03-08", "3000.00"))),
 ("public example 2", [], run("15000.00", 10, ("D1", "carl", "2025-06-02", "8000.00"), ("D2", "carl", "2025-06-04", "8000.00"),
                              ("D3", "carl", "2025-06-06", "8000.00"))),
 ("a deposit of exactly the threshold is reported on its own; 9,999.99 is not",
  ["R1"], run(T, 7, ("D1", "dora", "2025-04-01", "10000.00"), ("D2", "emil", "2025-04-01", "9999.99"))),
 ("two smaller deposits that add up to exactly the threshold are reported",
  ["R2", "R3"], run(T, 7, ("D1", "dora", "2025-04-01", "6000.00"), ("D2", "dora", "2025-04-02", "4000.00"))),
 ("7-day window: a deposit on 03-07 looks back to 03-01, so the two are linked",
  ["R3", "R4"], run(T, 7, ("D1", "finn", "2025-03-01", "5000.00"), ("D2", "finn", "2025-03-07", "5000.00"))),
 ("7-day window: 03-01 and 03-08 are eight days, not linked (counting days between as at most 7 would link them)",
  ["R4"], run(T, 7, ("D1", "finn", "2025-03-01", "5000.00"), ("D2", "finn", "2025-03-08", "5000.00"))),
 ("the window slides: on 01-09 only the deposits of 01-05 and 01-09 are in it (8,000.00), so nothing is reported, although each is within 7 days of the one before",
  ["R4", "R5"], run(T, 7, ("D1", "gina", "2025-01-01", "4000.00"), ("D2", "gina", "2025-01-05", "4000.00"), ("D3", "gina", "2025-01-09", "4000.00"))),
 ("the window slides: on 01-10 the deposits of 01-05, 01-09 and 01-10 reach 10,000.00; the one of 01-01 is not in the report",
  ["R4", "R5", "R3"], run(T, 7, ("D1", "gina", "2025-01-01", "4000.00"), ("D2", "gina", "2025-01-05", "4000.00"),
                          ("D3", "gina", "2025-01-09", "4000.00"), ("D4", "gina", "2025-01-10", "2000.00"))),
 ("a deposit reported on its own is not counted again: 12,000.00 then 3,000.00 gives only the SINGLE report",
  ["R1", "R6"], run(T, 7, ("D1", "hugo", "2025-05-05", "12000.00"), ("D2", "hugo", "2025-05-06", "3000.00"))),
 ("after a LINKED report the count starts again: D3 and D4 make a second report without D1 and D2",
  ["R3", "R6"], run(T, 7, ("D1", "iris", "2025-05-05", "6000.00"), ("D2", "iris", "2025-05-06", "5000.00"),
                    ("D3", "iris", "2025-05-07", "6000.00"), ("D4", "iris", "2025-05-08", "4000.00"))),
 ("different customers are never added together",
  ["R7"], run(T, 7, ("D1", "jan", "2025-05-05", "6000.00"), ("D2", "kai", "2025-05-05", "6000.00"),
              ("D3", "jan", "2025-05-06", "3000.00"), ("D4", "kai", "2025-05-06", "4000.00"))),
 ("30-day window over February 2024: 02-01 to 03-01 is inside (30 days with the 29th), 02-01 to 03-02 is not",
  ["R4", "R8"], run(T, 30, ("D1", "lena", "2024-02-01", "5000.00"), ("D2", "lena", "2024-03-01", "5000.00"),
                    ("D3", "mats", "2024-02-01", "5000.00"), ("D4", "mats", "2024-03-02", "5000.00"))),
 ("same-day deposits: the report is dated that day and lists them in the order given",
  ["R3", "R9"], run(T, 7, ("D7", "nora", "2025-08-15", "2500.00"), ("D3", "nora", "2025-08-15", "7500.00"))),
 ("a large deposit between two small ones: SINGLE for D2 first, then LINKED for D1 and D3 dated on D3",
  ["R1", "R3", "R6", "R10"], run(T, 7, ("D1", "otto", "2025-09-01", "5000.00"), ("D2", "otto", "2025-09-02", "20000.00"),
                                 ("D3", "otto", "2025-09-03", "5000.00"))),
 ("three deposits of 3,333.33 make 9,999.99 and are not reported; one cent more reaches the threshold",
  ["R2", "R3"], run(T, 7, ("D1", "pia", "2025-10-01", "3333.33"), ("D2", "pia", "2025-10-02", "3333.33"),
                    ("D3", "pia", "2025-10-03", "3333.33"), ("D4", "pia", "2025-10-04", "0.01"))),
 ("a 1-day window links only same-day deposits",
  ["R4"], run(T, 1, ("D1", "rui", "2025-11-03", "6000.00"), ("D2", "rui", "2025-11-04", "6000.00"),
              ("D3", "rui", "2025-11-04", "4000.00"))),
 ("no deposit and no combination reaches the threshold: no reports",
  ["R2"], run("15000.00", 7, ("D1", "sam", "2025-12-29", "7000.00"), ("D2", "tom", "2025-12-30", "14999.99"),
              ("D3", "sam", "2026-01-05", "7999.99"))),
 ("a busy month for two customers, threshold 15,000.00 and a 5-day window",
  ["R1", "R3", "R4", "R5", "R6", "R7", "R10"], run("15000.00", 5,
     ("D1", "uma", "2025-07-28", "6000.00"), ("D2", "vic", "2025-07-29", "9000.00"), ("D3", "uma", "2025-07-30", "5000.00"),
     ("D4", "uma", "2025-08-01", "4500.00"), ("D5", "vic", "2025-08-02", "15000.00"), ("D6", "vic", "2025-08-02", "6000.00"),
     ("D7", "uma", "2025-08-02", "4000.00"), ("D8", "vic", "2025-08-05", "9000.00"), ("D9", "uma", "2025-08-06", "6000.00"))),
]
