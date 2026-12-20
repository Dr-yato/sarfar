"""Input rows of t32 (the first two are the public examples) and how the reference is called.
A balance row is [date, closing balance]; terms is [limit, rate_within_pct, rate_over_pct, fee_per_day, fee_cap_month]."""
from decimal import Decimal


def call(m, inp):
    v = m.overdraft_charges(Decimal(inp["opening"]), inp["start"], inp["end"],
                            [m.DayBalance(d, Decimal(b)) for d, b in inp["balances"]],
                            m.Terms(*[Decimal(x) for x in inp["terms"]]))
    return [f"{v.days_overdrawn} {v.days_over_limit}", str(v.interest_within), str(v.interest_over), str(v.fees), str(v.total)]


STD = ["5000.00", "9.50", "14.50", "7.50", "50.00"]   # the terms of the two public examples
Q = {"2024Q1": ("2024-01-01", "2024-03-31"), "2025Q1": ("2025-01-01", "2025-03-31"), "2025Q2": ("2025-04-01", "2025-06-30"),
     "2025Q3": ("2025-07-01", "2025-09-30"), "2025Q4": ("2025-10-01", "2025-12-31")}


def acct(quarter, opening, *balances, terms=STD):
    start, end = Q[quarter]
    return {"start": start, "end": end, "opening": opening, "balances": [list(b) for b in balances], "terms": list(terms)}


ROWS = [
 ("public example 1", [],
  acct("2025Q1", "2300.00", ("2025-01-20", "-1800.00"), ("2025-02-03", "650.00"), ("2025-03-10", "-4200.00"), ("2025-03-17", "1100.00"))),
 ("public example 2", [],
  acct("2025Q2", "-1200.00", ("2025-04-07", "800.00"), ("2025-05-12", "-6400.00"), ("2025-05-14", "-5350.00"),
       ("2025-05-16", "-3900.00"), ("2025-05-19", "2000.00"))),
 ("overdrawn by exactly the limit for 10 days: that is not over the limit, so no fee and no day over the limit",
  ["R4", "R3"],
  acct("2025Q1", "0.00", ("2025-01-13", "-5000.00"), ("2025-01-23", "250.00"))),
 ("one cent over the limit for 3 days: the fee is due on each of them, though the interest on the excess rounds to 0.00",
  ["R4", "R3", "R7"],
  acct("2025Q1", "0.00", ("2025-01-13", "-5000.01"), ("2025-01-16", "300.00"))),
 ("over the limit from a Friday to the Monday: Saturday and Sunday count too, 3 days of interest and 3 fees (counting only days with a booking gives 1)",
  ["R1", "R7"],
  acct("2025Q1", "1000.00", ("2025-02-07", "-5640.00"), ("2025-02-10", "1000.00"))),
 ("the account comes into the quarter overdrawn: the opening balance counts from the first day until the first booking (14 days)",
  ["R1", "R2"],
  acct("2025Q3", "-2750.00", ("2025-07-15", "400.00"))),
 ("the last booking leaves the account overdrawn: it stays so up to and including the last day of the quarter (9 days, not 8)",
  ["R1", "R2"],
  acct("2025Q3", "640.00", ("2025-09-22", "-3100.00"))),
 ("9 days over the limit in February and 3 in March: February is capped at 50.00 and March adds 22.50 (one cap for the quarter gives 50.00; 6 whole fees in February give 67.50)",
  ["R7", "R8"],
  acct("2025Q1", "0.00", ("2025-02-10", "-5800.00"), ("2025-02-19", "-2000.00"), ("2025-03-11", "-6100.00"), ("2025-03-14", "100.00"))),
 ("one stretch over the limit from 27 January to 9 February: 5 fees in January (37.50) and 9 in February (capped at 50.00)",
  ["R7", "R8", "R1"],
  acct("2025Q1", "0.00", ("2025-01-27", "-5450.00"), ("2025-02-10", "0.00"))),
 ("each interest amount is rounded once for the quarter: 25.38 and 0.33 (rounding day by day gives 25.34 and 0.36)",
  ["R6", "R5"],
  acct("2025Q2", "-137.00", ("2025-04-07", "-5046.00"), ("2025-04-25", "-80.00"))),
 ("5 days at 2,500.00 and 9%: the interest is exactly 3.125 and rounds up to 3.13 (banker's rounding gives 3.12); boundary on commercial rounding",
  ["R6"],
  acct("2025Q3", "0.00", ("2025-08-04", "-2500.00"), ("2025-08-09", "10.00"), terms=["5000.00", "9.00", "14.00", "7.50", "50.00"])),
 ("leap year: overdrawn for the whole first quarter of 2024, 91 days over 360 (90 days give 23.75, a 365-day year 23.68)",
  ["R5", "R1", "R2"],
  acct("2024Q1", "-1000.00")),
 ("an account with no agreed limit (0.00): every overdrawn euro is excess at the higher rate, and every overdrawn day has a fee",
  ["R3", "R4", "R7"],
  acct("2025Q2", "500.00", ("2025-04-10", "-320.00"), ("2025-04-14", "50.00"), terms=["0.00", "9.50", "14.50", "7.50", "50.00"])),
 ("never overdrawn, with one day closing at exactly 0.00: nothing to charge and no overdrawn day",
  ["R2", "R10"],
  acct("2025Q4", "8200.00", ("2025-10-17", "0.00"), ("2025-10-20", "150.00"), ("2025-12-01", "93000.00"))),
 ("12,000.00 overdrawn for 14 days: 5,000.00 at the agreed rate and only the 7,000.00 above the limit at the higher rate (the whole balance at the higher rate gives 67.67)",
  ["R3", "R8"],
  acct("2025Q4", "0.00", ("2025-10-06", "-12000.00"), ("2025-10-20", "3000.00"))),
 ("a booking on the first day of the quarter replaces the overdrawn opening balance at once, and a booking on the last day counts for that one day",
  ["R1", "R2", "R3"],
  acct("2025Q2", "-900.00", ("2025-04-01", "250.00"), ("2025-06-30", "-5400.00"))),
 ("a large credit balance for most of the quarter does not reduce the interest on the 6 overdrawn days",
  ["R10", "R1"],
  acct("2025Q3", "250000.00", ("2025-08-28", "-1600.00"), ("2025-09-03", "310000.00"))),
 ("a busy fourth quarter on other terms (limit 20,000.00, 7.25% and 12.75%, fee 15.00, cap 100.00): the cap is reached in October and December but not in November",
  ["R1", "R2", "R3", "R5", "R6", "R7", "R8", "R9"],
  acct("2025Q4", "-18400.50", ("2025-10-02", "-21250.75"), ("2025-10-10", "-19999.99"), ("2025-10-13", "-26010.40"),
       ("2025-10-21", "4300.00"), ("2025-11-05", "-20000.00"), ("2025-11-07", "-20000.01"), ("2025-11-10", "-7300.20"),
       ("2025-11-28", "-23100.00"), ("2025-12-09", "1250.60"), ("2025-12-19", "-31500.00"), ("2025-12-29", "-12000.00"),
       terms=["20000.00", "7.25", "12.75", "15.00", "100.00"])),
]
