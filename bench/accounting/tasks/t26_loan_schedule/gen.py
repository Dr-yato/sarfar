"""Input rows of t26 (the first two are the public examples) and how the reference is called."""
from decimal import Decimal


def call(m, inp):
    try:
        v = m.loan_schedule(Decimal(inp["principal"]), Decimal(inp["rate"]), Decimal(inp["instalment"]),
                            [m.ExtraRepayment(mm, Decimal(a)) for mm, a in inp["extras"]])
    except ValueError:
        return "ERROR"
    return [f"{l.month} {l.paid} {l.interest} {l.repayment} {l.balance}" for l in v.lines] + [str(v.total_interest)]


def loan(principal, rate, instalment, *extras):
    return {"principal": principal, "rate": rate, "instalment": instalment, "extras": [list(e) for e in extras]}


ROWS = [
 ("public example 1", [], loan("6000.00", "4.8", "1520.00")),
 ("public example 2", [], loan("9000.00", "5.4", "1850.00", (2, "2000.00"))),
 ("first month's interest is exactly 35.985 and rounds up to 35.99 (half-even gives 35.98); boundary on commercial rounding",
  ["R1", "R2"], loan("7197.00", "6", "2450.00")),
 ("24,301.50 x 4% / 12 is exactly 81.005, so 81.01; a monthly rate worked out first (0.3333...%) gives 81.00; boundary on commercial rounding",
  ["R1"], loan("24301.50", "4", "6150.00")),
 ("month 2: 1,005.00 is owed, less than the instalment of 1,010.00, but with 7.54 interest it is more, so a regular instalment is paid and 2.54 is left for a third month",
  ["R3"], loan("2000.00", "9", "1010.00")),
 ("in month 3 what is owed plus interest is exactly the instalment of 841.68: three equal payments and no fourth line",
  ["R3", "R9"], loan("2500.00", "6", "841.68")),
 ("the instalment equals the first month's interest (50.00): the loan would never be repaid, rejected",
  ["R6"], loan("12000.00", "5", "50.00")),
 ("the instalment is larger than the loan plus one month's interest: one payment of 805.00",
  ["R3", "R9"], loan("800.00", "7.5", "1000.00")),
 ("interest-free loan: no interest, and the last instalment is the 100.00 that is left",
  ["R1", "R3", "R7"], loan("1000.00", "0", "300.00")),
 ("an extra repayment in month 1: that month's interest is still on the full 10,000.00 (50.00, not 35.00), and month 2 pays interest on 4,950.00",
  ["R4"], loan("10000.00", "6", "2100.00", (1, "3000.00"))),
 ("the extra repayment is exactly what is owed after the instalment (3,036.08): the loan ends in month 2 with 0.00",
  ["R4", "R8"], loan("5000.00", "4.8", "1000.00", (2, "3036.08"))),
 ("the extra repayment is one cent more than what is owed after the instalment: rejected",
  ["R5"], loan("5000.00", "4.8", "1000.00", (2, "3036.09"))),
 ("an extra repayment planned for month 6 of a loan that is paid off in month 4: rejected",
  ["R5"], loan("3000.00", "6", "1004.00", (6, "50.00"))),
 ("an extra repayment in the month of the last instalment: nothing is owed after that instalment, rejected",
  ["R5"], loan("3000.00", "6", "1004.00", (4, "10.00"))),
 ("two extra repayments, listed out of order (month 4 before month 2)",
  ["R4", "R7"], loan("30000.00", "5.4", "3500.00", (4, "2500.00"), (2, "4000.00"))),
 ("a two-year loan: the interest is rounded every month, and the total is the sum of the 24 rounded figures",
  ["R1", "R2", "R3", "R7"], loan("48000.00", "3.9", "2083.00")),
 ("a one-year loan with odd cents and an extra repayment in month 5",
  ["R1", "R2", "R3", "R4", "R7"], loan("18450.75", "7.25", "1600.00", (5, "1234.56"))),
]
