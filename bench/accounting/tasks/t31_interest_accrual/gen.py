"""Input rows of t31 (the first two are the public examples) and how the reference is called.
A movement is [value_date, amount]; a rate is [valid_from, rate_pct]."""
from decimal import Decimal


def call(m, inp):
    try:
        v = m.period_interest(Decimal(inp["opening"]), inp["start"], inp["end"],
                              [m.Movement(d, Decimal(a)) for d, a in inp["movements"]],
                              [m.RateChange(d, Decimal(p)) for d, p in inp["rates"]], inp["convention"])
    except ValueError:
        return "ERROR"
    return [str(v.interest_days), str(v.interest), str(v.closing_balance)]


def acct(convention, start, end, opening, rates, *movements):
    return {"convention": convention, "start": start, "end": end, "opening": opening,
            "rates": [list(r) for r in rates], "movements": [list(x) for x in movements]}


ROWS = [
 ("public example 1", [],
  acct("ACT/365", "2025-01-01", "2025-03-31", "10000.00", [("2024-07-01", "2.00")], ("2025-02-15", "2000.00"))),
 ("public example 2", [],
  acct("30E/360", "2025-04-01", "2025-06-30", "8000.00", [("2024-01-01", "1.50"), ("2025-06-01", "1.75")],
       ("2025-05-10", "-3000.00"))),
 ("ACT/365 in a leap year: the first quarter of 2024 has 91 days and the year still counts as 365 (366 gives 62.16)",
  ["R2", "R4", "R10"],
  acct("ACT/365", "2024-01-01", "2024-03-31", "10000.00", [("2023-01-01", "2.50")])),
 ("a deposit valued on the last day of the period earns exactly one day (0.16); a count that stops at the last day gives it nothing",
  ["R1", "R2"],
  acct("ACT/365", "2025-01-01", "2025-03-31", "0.00", [("2024-01-01", "2.00")], ("2025-03-31", "3000.00"))),
 ("a withdrawal valued on day 11: the old balance earns 10 days and the new one 80 (counting the value date for the old balance gives 38.49)",
  ["R1", "R2"],
  acct("ACT/365", "2025-01-01", "2025-03-31", "20000.00", [("2024-01-01", "1.00")], ("2025-01-11", "-5000.00"))),
 ("a deposit valued on the first day of the period earns for the whole period",
  ["R1", "R9"],
  acct("ACT/360", "2025-07-01", "2025-09-30", "1500.00", [("2025-01-01", "2.40")], ("2025-07-01", "4500.00"))),
 ("the rate changes on 1 March: 59 days at the old rate and 31 at the new one",
  ["R3", "R2"],
  acct("ACT/365", "2025-01-01", "2025-03-31", "25000.00", [("2024-06-01", "2.00"), ("2025-03-01", "2.75")])),
 ("the rate table has three older rates and one for next quarter: the one in force on the first day is the latest older one (1.25%), not the first of the table",
  ["R3"],
  acct("ACT/360", "2025-04-01", "2025-06-30", "18500.00",
       [("2022-01-01", "0.10"), ("2023-08-01", "2.00"), ("2024-11-15", "1.25"), ("2025-07-01", "1.00")])),
 ("a rate valid from the first day of the period replaces the old one at once, and a rate valid from the day after the period is not used",
  ["R3"],
  acct("ACT/365", "2025-10-01", "2025-12-31", "40000.00",
       [("2025-01-01", "3.00"), ("2025-10-01", "2.00"), ("2026-01-01", "1.00")])),
 ("30E/360: a deposit valued on 31 January counts as the 30th: 29 days before it and 61 after (the US 30/360 rule gives 30 and 61)",
  ["R5", "R1", "R10"],
  acct("30E/360", "2025-01-01", "2025-03-31", "6000.00", [("2024-01-01", "2.40")], ("2025-01-31", "6000.00"))),
 ("30E/360: February counts as 30 days, so a deposit valued on 1 March has 60 days before it and 30 after (actual days give 59 and 31)",
  ["R5", "R10"],
  acct("30E/360", "2025-01-01", "2025-03-31", "9000.00", [("2024-01-01", "3.00")], ("2025-03-01", "9000.00"))),
 ("30E/360 in the third quarter (92 actual days): 90 days, with a rate change on 31 August that counts as the 30th",
  ["R5", "R3", "R10"],
  acct("30E/360", "2025-07-01", "2025-09-30", "50000.00", [("2025-01-01", "2.00"), ("2025-08-31", "2.50")])),
 ("the interest is rounded once: three stretches of 1.644, 2.630 and 3.563 make 7.84 (rounding each stretch gives 1.64 + 2.63 + 3.56 = 7.83)",
  ["R6", "R1"],
  acct("ACT/365", "2025-04-01", "2025-06-30", "2000.00", [("2024-01-01", "1.50")],
       ("2025-04-21", "1200.00"), ("2025-05-11", "-1500.00"))),
 ("the interest is exactly 12.345 (30 days on 4,000.00 and 60 days on 5,407.00 at 1%) and rounds up to 12.35 (banker's rounding gives 12.34); boundary on commercial rounding",
  ["R6"],
  acct("ACT/360", "2025-01-01", "2025-03-31", "4000.00", [("2024-01-01", "1.00")], ("2025-01-31", "1407.00"))),
 ("movements in booking order with value dates out of order, two of them on the same day",
  ["R7", "R1", "R9"],
  acct("ACT/365", "2025-01-01", "2025-03-31", "5000.00", [("2024-01-01", "2.00")],
       ("2025-02-20", "-1000.00"), ("2025-01-15", "2500.00"), ("2025-02-20", "400.00"), ("2025-01-03", "-700.00"))),
 ("a day-count convention we do not use (ACT/ACT) is rejected",
  ["R8"],
  acct("ACT/ACT", "2025-01-01", "2025-03-31", "10000.00", [("2024-01-01", "2.00")])),
 ("a rate change and a deposit on the same day, and a second rate change later",
  ["R1", "R3", "R6"],
  acct("ACT/365", "2025-07-01", "2025-09-30", "7300.00", [("2025-01-01", "1.90"), ("2025-08-01", "2.10"), ("2025-09-16", "1.60")],
       ("2025-08-01", "3650.00"))),
 ("a whole year on 30E/360 with eight movements and two rate changes, one of them on a 31st",
  ["R1", "R3", "R5", "R6", "R7", "R9", "R10"],
  acct("30E/360", "2024-01-01", "2024-12-31", "14250.80", [("2023-03-01", "2.20"), ("2024-05-31", "1.95"), ("2024-10-15", "1.70")],
       ("2024-01-31", "1200.00"), ("2024-02-20", "-350.25"), ("2024-03-15", "810.40"), ("2024-07-31", "-4000.00"),
       ("2024-07-30", "2500.00"), ("2024-08-01", "99.99"), ("2024-11-30", "-1250.00"), ("2024-12-31", "600.00"))),
]
