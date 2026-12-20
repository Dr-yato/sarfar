"""Input rows of t38 (the first two are the public examples) and how the reference is called."""
from decimal import Decimal


def call(m, inp):
    try:
        q = m.payoff_quote(m.PayoffRequest(Decimal(inp["balance"]), Decimal(inp["rate"]), inp["last"], inp["pay"],
                                           inp["end"], Decimal(inp["free"])))
    except ValueError:
        return "ERROR"
    return [str(q.interest), str(q.compensation), str(q.total)]


def req(balance, rate, last, pay, end, free="0.00"):
    return {"balance": balance, "rate": rate, "last": last, "pay": pay, "end": end, "free": free}


ROWS = [
 ("public example 1", [], req("20000.00", "4.5", "2025-03-15", "2025-05-20", "2028-03-15")),
 ("public example 2", [], req("8000.00", "3.9", "2025-06-01", "2025-06-11", "2026-02-01", "2000.00")),
 ("2025-01-31 to 2025-03-01 is 31 days in 30E/360 (actual days give 29): interest 62.00",
  ["R2", "R3"], req("15000.00", "4.8", "2025-01-31", "2025-03-01", "2029-01-31")),
 ("2025-02-28 to 2025-03-31 is 32 days in 30E/360 (actual 31, 30/360 US 33): interest 40.00",
  ["R2", "R3"], req("9000.00", "5", "2025-02-28", "2025-03-31", "2027-02-28")),
 ("2025-07-30 to 2025-08-31 is 30 days (the 31st counts as the 30th; actual days give 32); end of term 11 months later, so 0.5%",
  ["R3", "R5"], req("12000.00", "6", "2025-07-30", "2025-08-31", "2026-07-30")),
 ("interest is exactly 12.345 and rounds to 12.35 (half-even gives 12.34); boundary on commercial rounding",
  ["R2", "R9"], req("12345.00", "3.6", "2025-04-05", "2025-04-15", "2030-04-05")),
 ("exactly one calendar year left, over a leap day (366 days): one year or less, so 0.5% (counting 365 days gives 1%); boundary on 'more than one year'",
  ["R5"], req("10000.00", "4.0", "2023-02-15", "2023-03-01", "2024-03-01")),
 ("one year and one day left: 1%; repayment on the day of the last instalment is allowed and has no interest",
  ["R2", "R5", "R8"], req("7500.00", "3", "2025-04-10", "2025-04-10", "2026-04-11")),
 ("40 days left at 3.6%: the interest the customer would still have paid (100.00) is less than 0.5% (125.00), so 100.00",
  ["R6"], req("25000.00", "3.6", "2025-09-01", "2025-09-15", "2025-10-25")),
 ("free amount 5,000.00 left: the cap is the interest on 20,000.00 (80.00), while the interest for the quote is still on 25,000.00 (35.00)",
  ["R4", "R6", "R2"], req("25000.00", "3.6", "2025-09-01", "2025-09-15", "2025-10-25", "5000.00")),
 ("the cap counts 30E/360 days too: 2025-01-31 to 2025-03-01 is 31 days, 25.83 (actual days give 24.17)",
  ["R6", "R3"], req("10000.00", "3", "2025-01-15", "2025-01-31", "2025-03-01")),
 ("the free amount left (5,000.00) is more than the balance: no compensation, and not a negative one",
  ["R4"], req("3000.00", "4.2", "2025-05-01", "2025-05-21", "2027-05-01", "5000.00")),
 ("1% of 1,234.50 is exactly 12.345 and rounds to 12.35 (half-even gives 12.34)",
  ["R4", "R9"], req("4234.50", "4.0", "2025-10-01", "2025-10-10", "2028-10-01", "3000.00")),
 ("repayment day one day before the last instalment: rejected",
  ["R7"], req("5000.00", "4.0", "2025-05-10", "2025-05-09", "2027-05-10")),
 ("repayment day on the end of the term: not early, rejected",
  ["R7"], req("5000.00", "4.0", "2025-11-10", "2025-12-01", "2025-12-01")),
 ("repayment the day before the end of the term: compensation is one day's interest, 0.33",
  ["R6", "R7"], req("2000.00", "6", "2025-11-01", "2025-11-30", "2025-12-01")),
 ("odd balance, over the year end and February: 58 days in 30E/360 (actual 59)",
  ["R2", "R3", "R5", "R9"], req("31415.92", "4.35", "2024-12-31", "2025-02-28", "2032-12-31")),
]
